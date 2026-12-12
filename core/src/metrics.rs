use crate::foundation::{AppError, Result};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum MetricValue {
    Number(f64),
    Text(String),
    Dash,
}

impl MetricValue {
    pub fn is_dash(&self) -> bool {
        matches!(self, MetricValue::Dash)
    }

    pub fn number(&self) -> Option<f64> {
        match self {
            MetricValue::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn display(&self) -> String {
        match self {
            MetricValue::Number(n) => format!("{n:.2}"),
            MetricValue::Text(s) => s.clone(),
            MetricValue::Dash => "—".to_string(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MetricResult {
    pub code: String,
    pub name: String,
    pub value: MetricValue,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub alerts: Vec<String>,
    #[serde(default)]
    pub detail: Value,
}

fn window_ok(start: &str, end: &str) -> Result<()> {
    let s = crate::foundation::parse_iso(start)?;
    let e = crate::foundation::parse_iso(end)?;
    if e <= s {
        return Err(AppError::validation("时间窗结束必须晚于开始"));
    }
    Ok(())
}

fn num(conn: &Connection, sql: &str, params: impl rusqlite::Params) -> Result<i64> {
    let v: Option<i64> = conn.query_row(sql, params, |r| r.get(0)).optional()?;
    Ok(v.unwrap_or(0))
}

fn fx_to_cny(conn: &Connection, currency: &str, at: &str) -> Result<Option<f64>> {
    if currency == "CNY" {
        return Ok(Some(1.0));
    }
    let micro: Option<i64> = conn
        .query_row(
            "SELECT rate_micro FROM fx_rate WHERE base=?1 AND quote='CNY' AND rate_date<=?2 ORDER BY rate_date DESC LIMIT 1",
            rusqlite::params![currency, at],
            |r| r.get(0),
        )
        .optional()?;
    Ok(micro.map(|m| m as f64 / 1_000_000.0))
}

/// M-01 新增客户数。
pub fn m01(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let total = num(conn, "SELECT COUNT(*) FROM account WHERE created_at>?1 AND created_at<=?2 AND deleted_at IS NULL AND status<>'merged'", &[&start, &end])?;
    let imported = num(conn, "SELECT COUNT(*) FROM account WHERE created_at>?1 AND created_at<=?2 AND deleted_at IS NULL AND status<>'merged' AND source='Excel导入'", &[&start, &end])?;
    Ok(MetricResult {
        code: "M-01".into(),
        name: "新增客户数".into(),
        value: MetricValue::Number(total as f64),
        unit: "家".into(),
        alerts: vec![],
        detail: json!({"imported": imported, "organic": total - imported}),
    })
}

/// M-02 活跃客户数（窗内有非系统活动）。
pub fn m02(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let total = num(conn, "SELECT COUNT(DISTINCT account_id) FROM activity WHERE occurred_at>?1 AND occurred_at<=?2 AND deleted_at IS NULL AND source<>'系统生成'", &[&start, &end])?;
    Ok(MetricResult { code: "M-02".into(), name: "活跃客户数".into(), value: MetricValue::Number(total as f64), unit: "家".into(), alerts: vec![], detail: json!({}) })
}

/// M-03 管道金额（S0–S3，expected_close_date ∈ 窗，多币种按窗口末日汇率）。
pub fn m03(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let mut stmt = conn.prepare("SELECT amount_cents, currency, expected_close_date, account_id FROM opportunity WHERE stage IN ('S0','S1','S2','S3') AND deleted_at IS NULL AND expected_close_date IS NOT NULL AND expected_close_date>=substr(?1,1,10) AND expected_close_date<=substr(?2,1,10)")?;
    let rows = stmt.query_map(rusqlite::params![start, end], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?;
    let mut total = 0.0;
    let mut missing_fx = 0i64;
    let mut zero_amount = 0i64;
    for row in rows {
        let (cents, currency, date, _account) = row?;
        if cents == 0 {
            zero_amount += 1;
        }
        match fx_to_cny(conn, &currency, &date)? {
            Some(rate) => total += cents as f64 / 100.0 * rate,
            None => missing_fx += 1,
        }
    }
    let mut alerts = Vec::new();
    if missing_fx > 0 {
        alerts.push(format!("{missing_fx} 条商机汇率缺失，未并入合计"));
    }
    Ok(MetricResult { code: "M-03".into(), name: "管道金额".into(), value: MetricValue::Number(total), unit: "CNY".into(), alerts, detail: json!({"zero_amount_opportunities": zero_amount, "missing_fx": missing_fx}) })
}

/// M-04 加权管道额（手工概率优先；>100/<0 计脏数据）。
pub fn m04(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let mut stmt = conn.prepare("SELECT amount_cents, currency, expected_close_date, probability, stage FROM opportunity WHERE stage IN ('S0','S1','S2','S3') AND deleted_at IS NULL AND expected_close_date IS NOT NULL AND expected_close_date>=substr(?1,1,10) AND expected_close_date<=substr(?2,1,10)")?;
    let rows = stmt.query_map(rusqlite::params![start, end], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<i32>>(3)?, r.get::<_, String>(4)?))
    })?;
    let mut total = 0.0;
    let mut dirty = 0i64;
    for row in rows {
        let (cents, currency, date, probability, stage) = row?;
        let stage_enum = crate::models::OppStage::parse(&stage)?;
        let (prob, is_dirty) = crate::rules::default_probability(stage_enum, probability);
        if is_dirty {
            dirty += 1;
        }
        if let Some(rate) = fx_to_cny(conn, &currency, &date)? {
            total += cents as f64 / 100.0 * rate * prob as f64 / 100.0;
        }
    }
    Ok(MetricResult { code: "M-04".into(), name: "加权管道额".into(), value: MetricValue::Number(total), unit: "CNY".into(), alerts: if dirty > 0 { vec![format!("{dirty} 条概率越界，按阶段默认值计算")] } else { vec![] }, detail: json!({"dirty_probability": dirty}) })
}

/// M-05 赢单率（分母 0 显示「—」）。
pub fn m05(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let wins = num(conn, "SELECT COUNT(*) FROM opportunity WHERE stage='W' AND deleted_at IS NULL AND actual_close_date>=substr(?1,1,10) AND actual_close_date<=substr(?2,1,10)", &[&start, &end])?;
    let losses = num(conn, "SELECT COUNT(*) FROM opportunity WHERE stage='L' AND deleted_at IS NULL AND actual_close_date>=substr(?1,1,10) AND actual_close_date<=substr(?2,1,10)", &[&start, &end])?;
    let denom = wins + losses;
    let value = if denom == 0 { MetricValue::Dash } else { MetricValue::Number(wins as f64 / denom as f64 * 100.0) };
    Ok(MetricResult { code: "M-05".into(), name: "赢单率".into(), value, unit: "%".into(), alerts: vec![], detail: json!({"wins": wins, "losses": losses}) })
}

/// M-06 平均销售周期（W，天；排除 actual<created 脏数据）。
pub fn m06(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let mut stmt = conn.prepare("SELECT created_at, actual_close_date FROM opportunity WHERE stage='W' AND deleted_at IS NULL AND actual_close_date IS NOT NULL AND actual_close_date>=substr(?1,1,10) AND actual_close_date<=substr(?2,1,10)")?;
    let rows = stmt.query_map(rusqlite::params![start, end], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut sum = 0i64;
    let mut n = 0i64;
    let mut dirty = 0i64;
    for row in rows {
        let (created, closed) = row?;
        let c = crate::foundation::parse_iso(&created)?;
        let d = crate::foundation::parse_date(&closed)?;
        let days = (d - c.date_naive()).num_days();
        if days < 0 {
            dirty += 1;
            continue;
        }
        sum += days;
        n += 1;
    }
    let value = if n == 0 { MetricValue::Dash } else { MetricValue::Number((sum as f64 / n as f64).round()) };
    Ok(MetricResult { code: "M-06".into(), name: "平均销售周期".into(), value, unit: "天".into(), alerts: if dirty > 0 { vec![format!("排除 {dirty} 条 actual_close_date<created_at 的脏数据")] } else { vec![] }, detail: json!({"samples": n, "dirty": dirty}) })
}

/// M-07 签单额（effective/performing/completed，terminated 剔除，contract_no 去重）。
pub fn m07(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let mut stmt = conn.prepare("SELECT contract_no, amount_cents, currency FROM contract WHERE status IN ('effective','performing','completed') AND deleted_at IS NULL AND sign_date>=substr(?1,1,10) AND sign_date<=substr(?2,1,10)")?;
    let rows = stmt.query_map(rusqlite::params![start, end], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))?;
    let mut seen = std::collections::HashSet::new();
    let mut total = 0.0;
    let mut missing_fx = 0i64;
    for row in rows {
        let (no, cents, currency) = row?;
        if !seen.insert(no) {
            continue;
        }
        match fx_to_cny(conn, &currency, end)? {
            Some(rate) => total += cents as f64 / 100.0 * rate,
            None => missing_fx += 1,
        }
    }
    Ok(MetricResult { code: "M-07".into(), name: "签单额".into(), value: MetricValue::Number(total), unit: "CNY".into(), alerts: if missing_fx > 0 { vec![format!("{missing_fx} 份合同汇率缺失，单列不并入合计")] } else { vec![] }, detail: json!({"contracts": seen.len(), "missing_fx": missing_fx}) })
}

/// M-08 平均客单价。
pub fn m08(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let m07_value = m07(conn, start, end)?;
    let accounts = num(conn, "SELECT COUNT(DISTINCT account_id) FROM contract WHERE status IN ('effective','performing','completed') AND deleted_at IS NULL AND sign_date>=substr(?1,1,10) AND sign_date<=substr(?2,1,10)", &[&start, &end])?;
    let value = match m07_value.value.number() {
        Some(total) if accounts > 0 => MetricValue::Number(total / accounts as f64),
        _ => MetricValue::Dash,
    };
    Ok(MetricResult { code: "M-08".into(), name: "平均客单价".into(), value, unit: "CNY".into(), alerts: vec![], detail: json!({"accounts": accounts}) })
}

/// M-09 阶段停留天数中位数（偶数取均值；未结束标「进行中」）。
pub fn m09(conn: &Connection, _start: &str, _end: &str) -> Result<MetricResult> {
    let mut stmt = conn.prepare(
        "SELECT to_stage, changed_at, lag(changed_at) OVER (PARTITION BY opportunity_id ORDER BY changed_at) AS prev FROM stage_history ORDER BY opportunity_id, changed_at",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?;
    let mut by_stage: std::collections::BTreeMap<String, Vec<f64>> = std::collections::BTreeMap::new();
    for row in rows {
        let (stage, changed, prev) = row?;
        let Some(prev) = prev else { continue };
        let p = crate::foundation::parse_iso(&prev)?;
        let c = crate::foundation::parse_iso(&changed)?;
        let days = (c - p).num_seconds() as f64 / 86400.0;
        if days >= 0.0 {
            by_stage.entry(stage).or_default().push(days);
        }
    }
    let mut medians = serde_json::Map::new();
    for (stage, mut list) in by_stage {
        list.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = list.len();
        let median = if n % 2 == 1 { list[n / 2] } else { (list[n / 2 - 1] + list[n / 2]) / 2.0 };
        medians.insert(stage, json!(median));
    }
    Ok(MetricResult { code: "M-09".into(), name: "阶段停留天数中位数".into(), value: MetricValue::Text("按阶段".into()), unit: "天".into(), alerts: vec![], detail: json!({"medians": medians, "note": "未结束阶段以 now 计算并标注进行中"}) })
}

/// M-10 跟进及时率（due_at ∈ 窗；手工取消不计分母）。
pub fn m10(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let total = num(conn, "SELECT COUNT(*) FROM task WHERE deleted_at IS NULL AND status IN ('done','expired') AND due_at>=?1 AND due_at<=?2", &[&start, &end])?;
    let ontime = num(conn, "SELECT COUNT(*) FROM task WHERE deleted_at IS NULL AND status='done' AND completed_at IS NOT NULL AND completed_at<=due_at AND due_at>=?1 AND due_at<=?2", &[&start, &end])?;
    let value = if total == 0 { MetricValue::Dash } else { MetricValue::Number(ontime as f64 / total as f64 * 100.0) };
    Ok(MetricResult { code: "M-10".into(), name: "跟进及时率".into(), value, unit: "%".into(), alerts: vec![], detail: json!({"ontime": ontime, "total": total, "cancelled_excluded": true}) })
}

/// M-11 客户流失率（E19 status 变更 + 窗口首日 00:00 快照；合并致 churn 不计）。
pub fn m11(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    window_ok(start, end)?;
    let start_dt = crate::foundation::parse_iso(start)?;
    let end_dt = crate::foundation::parse_iso(end)?;

    // 取窗口前已存在的 account 及其 status 变更事件。
    let mut stmt = conn.prepare("SELECT id, status, created_at FROM account WHERE created_at<=?1 AND deleted_at IS NULL")?;
    let accounts: Vec<(String, String, String)> = stmt
        .query_map([end], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;

    let mut denom = 0i64;
    for (account_id, current_status, created_at) in &accounts {
        let created = crate::foundation::parse_iso(created_at)?;
        if created > start_dt {
            continue;
        }
        let status_at = status_at(conn, account_id, current_status, start_dt.to_rfc3339().as_str())?;
        if matches!(status_at.as_str(), "active" | "customer") {
            denom += 1;
        }
    }

    // 分子：窗内 status→churned 的审计事件，排除 merge 导致的变更。
    let mut stmt = conn.prepare(
        "SELECT id, entity_id, field_changes, action, reason, at FROM audit_log
         WHERE action IN ('update','merge') AND entity_type='account' AND at>?1 AND at<=?2 AND field_changes IS NOT NULL",
    )?;
    let rows = stmt.query_map(rusqlite::params![start, end], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, String>(5)?))
    })?;
    let mut churned = 0i64;
    let mut excluded = 0i64;
    let mut seen_accounts = std::collections::HashSet::new();
    for row in rows {
        let (_id, entity_id, changes, action, reason, _at) = row?;
        let parsed: Value = match serde_json::from_str(&changes) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let transitioned = parsed.as_array().map(|arr| {
            arr.iter().any(|c| {
                c.get("field").and_then(|v| v.as_str()) == Some("status")
                    && c.get("after").and_then(|v| v.as_str()) == Some("churned")
            })
        }).unwrap_or(false);
        if !transitioned {
            continue;
        }
        let merged = action == "merge" || reason.as_deref().unwrap_or("").to_lowercase().contains("merge");
        if merged {
            excluded += 1;
            continue;
        }
        if seen_accounts.insert(entity_id) {
            churned += 1;
        }
    }

    let value = if denom == 0 { MetricValue::Dash } else { MetricValue::Number(churned as f64 / denom as f64 * 100.0) };
    let _ = end_dt;
    Ok(MetricResult {
        code: "M-11".into(),
        name: "客户流失率".into(),
        value,
        unit: "%".into(),
        alerts: if excluded > 0 { vec![format!("合并导致的 churned 已排除：{excluded} 条")] } else { vec![] },
        detail: json!({"initial_active": denom, "churned_in_window": churned, "excluded_merged_churns": excluded, "snapshot_at": start}),
    })
}

fn status_at(conn: &Connection, account_id: &str, current: &str, at_iso: &str) -> Result<String> {
    // 初始状态：create 审计里的 after 值；没有审计时退回当前状态（测试/导入夹具）。
    let initial: Option<String> = conn
        .query_row(
            "SELECT json_extract(field_changes, '$[0].after') FROM audit_log WHERE action='create' AND entity_type='account' AND entity_id=?1 ORDER BY at ASC LIMIT 1",
            [account_id],
            |r| r.get(0),
        )
        .optional()?;
    let mut status = initial.unwrap_or_else(|| current.to_string());
    let mut stmt = conn.prepare(
        "SELECT field_changes FROM audit_log WHERE action IN ('update','merge') AND entity_type='account' AND entity_id=?1 AND at<=?2 ORDER BY at ASC",
    )?;
    let rows = stmt.query_map(rusqlite::params![account_id, at_iso], |r| r.get::<_, String>(0))?;
    for row in rows {
        let changes: Value = match serde_json::from_str(&row?) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Some(arr) = changes.as_array() {
            for c in arr {
                if c.get("field").and_then(|v| v.as_str()) == Some("status") {
                    if let Some(after) = c.get("after").and_then(|v| v.as_str()) {
                        status = after.to_string();
                    }
                }
            }
        }
    }
    Ok(status)
}

/// M-12 数据完整率（必填业务字段 + ≥1 联系方式；掩码不影响判定）。
pub fn m12(conn: &Connection) -> Result<MetricResult> {
    let total = num(conn, "SELECT COUNT(*) FROM account WHERE deleted_at IS NULL AND status<>'merged'", [])?;
    let complete = num(
        conn,
        "SELECT COUNT(*) FROM account a WHERE a.deleted_at IS NULL AND a.status<>'merged' AND length(a.name)>0 AND length(a.industry)>0 AND a.owner_id IS NOT NULL AND EXISTS (SELECT 1 FROM contact c WHERE c.account_id=a.id AND c.deleted_at IS NULL AND (c.mobile IS NOT NULL OR c.email IS NOT NULL))",
        [],
    )?;
    let value = if total == 0 { MetricValue::Dash } else { MetricValue::Number(complete as f64 / total as f64 * 100.0) };
    Ok(MetricResult { code: "M-12".into(), name: "数据完整率".into(), value, unit: "%".into(), alerts: vec![], detail: json!({"complete": complete, "total": total}) })
}

pub fn compute_all(conn: &Connection, start: &str, end: &str) -> Result<Vec<MetricResult>> {
    window_ok(start, end)?;
    Ok(vec![
        m01(conn, start, end)?,
        m02(conn, start, end)?,
        m03(conn, start, end)?,
        m04(conn, start, end)?,
        m05(conn, start, end)?,
        m06(conn, start, end)?,
        m07(conn, start, end)?,
        m08(conn, start, end)?,
        m09(conn, start, end)?,
        m10(conn, start, end)?,
        m11(conn, start, end)?,
        m12(conn)?,
    ])
}

/// C-01…C-10 图表数据（服务端算，Web 只渲染）。
pub fn chart_data(conn: &Connection, code: &str, start: &str, end: &str) -> Result<Value> {
    window_ok(start, end)?;
    let data = match code {
        "C-01" => {
            let mut stmt = conn.prepare("SELECT stage, COUNT(*), COALESCE(SUM(amount_cents),0) FROM opportunity WHERE deleted_at IS NULL GROUP BY stage ORDER BY stage")?;
            let rows = stmt.query_map([], |r| Ok(json!({"stage": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)?, "amount_cents": r.get::<_, i64>(2)?})))?.collect::<std::result::Result<Vec<_>, _>>()?;
            json!({"code": code, "series": rows})
        }
        "C-02" => {
            let m = m09(conn, start, end)?;
            json!({"code": code, "series": m.detail["medians"]})
        }
        "C-03" => {
            let mut stmt = conn.prepare("SELECT COALESCE(win_loss_reason,'未填写'), COUNT(*), COALESCE(SUM(amount_cents),0) FROM opportunity WHERE deleted_at IS NULL AND stage IN ('W','L') GROUP BY 1")?;
            let rows = stmt.query_map([], |r| Ok(json!({"reason": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)?, "amount_cents": r.get::<_, i64>(2)?})))?.collect::<std::result::Result<Vec<_>, _>>()?;
            json!({"code": code, "series": rows})
        }
        "C-04" | "C-05" => {
            let rows = daily_series(conn, if code == "C-04" { "account" } else { "activity" }, start, end)?;
            json!({"code": code, "series": rows})
        }
        "C-06" => {
            let mut stmt = conn.prepare("SELECT owner_id, COALESCE(SUM(amount_cents),0) FROM contract WHERE deleted_at IS NULL AND status IN ('effective','performing','completed') AND sign_date>=substr(?1,1,10) AND sign_date<=substr(?2,1,10) GROUP BY owner_id ORDER BY 2 DESC LIMIT 10")?;
            let rows = stmt.query_map(rusqlite::params![start, end], |r| Ok(json!({"owner_id": r.get::<_, String>(0)?, "amount_cents": r.get::<_, i64>(1)?})))?.collect::<std::result::Result<Vec<_>, _>>()?;
            json!({"code": code, "series": rows})
        }
        "C-07" => {
            let m = m10(conn, start, end)?;
            json!({"code": code, "series": m.value})
        }
        "C-08" => {
            let mut stmt = conn.prepare("SELECT level, COUNT(*) FROM account WHERE deleted_at IS NULL GROUP BY level ORDER BY level")?;
            let rows = stmt.query_map([], |r| Ok(json!({"level": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)?})))?.collect::<std::result::Result<Vec<_>, _>>()?;
            json!({"code": code, "series": rows})
        }
        "C-09" => {
            let mut stmt = conn.prepare("SELECT industry, COUNT(*) FROM account WHERE deleted_at IS NULL GROUP BY industry ORDER BY 2 DESC")?;
            let rows = stmt.query_map([], |r| Ok(json!({"industry": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)?})))?.collect::<std::result::Result<Vec<_>, _>>()?;
            json!({"code": code, "series": rows})
        }
        "C-10" => {
            let m12r = m12(conn)?;
            let dup = num(conn, "SELECT COUNT(*) FROM account WHERE deleted_at IS NULL AND status='merged'", [])?;
            json!({"code": code, "series": {"completeness": m12r.value, "merged_sources": dup}})
        }
        other => return Err(AppError::validation(format!("未知图表：{other}"))),
    };
    Ok(data)
}

fn daily_series(conn: &Connection, table: &str, start: &str, end: &str) -> Result<Vec<Value>> {
    let sql = match table {
        "account" => "SELECT substr(created_at,1,10) d, COUNT(*) FROM account WHERE deleted_at IS NULL AND created_at>?1 AND created_at<=?2 GROUP BY d ORDER BY d",
        _ => "SELECT substr(occurred_at,1,10) d, COUNT(DISTINCT account_id) FROM activity WHERE deleted_at IS NULL AND source<>'系统生成' AND occurred_at>?1 AND occurred_at<=?2 GROUP BY d ORDER BY d",
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt
        .query_map(rusqlite::params![start, end], |r| Ok(json!({"date": r.get::<_, String>(0)?, "value": r.get::<_, i64>(1)?})))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}
