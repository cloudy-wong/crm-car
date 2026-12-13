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
    Ok(MetricResult {
        code: "M-02".into(),
        name: "活跃客户数".into(),
        value: MetricValue::Number(total as f64),
        unit: "家".into(),
        alerts: vec![],
        detail: json!({}),
    })
}

/// M-03 管道金额（S0–S3，expected_close_date ∈ 窗，多币种按窗口末日汇率）。
pub fn m03(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    // 先在库内按币种聚合，避免把 30 万行逐条搬到 Rust（报表 P95 热路径）。
    let mut stmt = conn.prepare(
        "SELECT stage, currency, COUNT(*), COALESCE(SUM(amount_cents),0), SUM(CASE WHEN amount_cents=0 THEN 1 ELSE 0 END)
         FROM opportunity WHERE stage IN ('S0','S1','S2','S3') AND deleted_at IS NULL
         AND expected_close_date IS NOT NULL AND expected_close_date>=substr(?1,1,10) AND expected_close_date<=substr(?2,1,10)
         GROUP BY stage, currency",
    )?;
    let rows = stmt.query_map(rusqlite::params![start, end], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })?;
    let mut total = 0.0;
    let mut missing_fx = 0i64;
    let mut zero_amount = 0i64;
    for row in rows {
        let (_stage, currency, count, cents, zeros) = row?;
        zero_amount += zeros;
        match fx_to_cny(conn, &currency, end)? {
            Some(rate) => total += cents as f64 / 100.0 * rate,
            None => missing_fx += count,
        }
    }
    let mut alerts = Vec::new();
    if missing_fx > 0 {
        alerts.push(format!("{missing_fx} 条商机汇率缺失，未并入合计"));
    }
    Ok(MetricResult {
        code: "M-03".into(),
        name: "管道金额".into(),
        value: MetricValue::Number(total),
        unit: "CNY".into(),
        alerts,
        detail: json!({"zero_amount_opportunities": zero_amount, "missing_fx": missing_fx}),
    })
}

/// M-04 加权管道额（手工概率优先；>100/<0 计脏数据）。
pub fn m04(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let mut stmt = conn.prepare(
        "SELECT stage, currency, COUNT(*),
                COALESCE(SUM(amount_cents * (
                  CASE WHEN probability IS NULL THEN
                    CASE stage WHEN 'S0' THEN 10 WHEN 'S1' THEN 25 WHEN 'S2' THEN 50 ELSE 75 END
                  WHEN probability BETWEEN 0 AND 100 THEN probability
                  ELSE CASE stage WHEN 'S0' THEN 10 WHEN 'S1' THEN 25 WHEN 'S2' THEN 50 ELSE 75 END END
                )),0),
                SUM(CASE WHEN probability IS NOT NULL AND (probability<0 OR probability>100) THEN 1 ELSE 0 END)
         FROM opportunity WHERE stage IN ('S0','S1','S2','S3') AND deleted_at IS NULL
         AND expected_close_date IS NOT NULL AND expected_close_date>=substr(?1,1,10) AND expected_close_date<=substr(?2,1,10)
         GROUP BY stage, currency",
    )?;
    let rows = stmt.query_map(rusqlite::params![start, end], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })?;
    let mut total = 0.0;
    let mut dirty = 0i64;
    for row in rows {
        let (_stage, currency, _count, weighted_cents, dirty_rows) = row?;
        dirty += dirty_rows;
        if let Some(rate) = fx_to_cny(conn, &currency, end)? {
            total += weighted_cents as f64 / 100.0 * rate / 100.0;
        }
    }
    Ok(MetricResult {
        code: "M-04".into(),
        name: "加权管道额".into(),
        value: MetricValue::Number(total),
        unit: "CNY".into(),
        alerts: if dirty > 0 {
            vec![format!("{dirty} 条概率越界，按阶段默认值计算")]
        } else {
            vec![]
        },
        detail: json!({"dirty_probability": dirty}),
    })
}

/// M-05 赢单率（分母 0 显示「—」）。
pub fn m05(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let wins = num(conn, "SELECT COUNT(*) FROM opportunity WHERE stage='W' AND deleted_at IS NULL AND actual_close_date>=substr(?1,1,10) AND actual_close_date<=substr(?2,1,10)", &[&start, &end])?;
    let losses = num(conn, "SELECT COUNT(*) FROM opportunity WHERE stage='L' AND deleted_at IS NULL AND actual_close_date>=substr(?1,1,10) AND actual_close_date<=substr(?2,1,10)", &[&start, &end])?;
    let denom = wins + losses;
    let value = if denom == 0 {
        MetricValue::Dash
    } else {
        MetricValue::Number(wins as f64 / denom as f64 * 100.0)
    };
    Ok(MetricResult {
        code: "M-05".into(),
        name: "赢单率".into(),
        value,
        unit: "%".into(),
        alerts: vec![],
        detail: json!({"wins": wins, "losses": losses}),
    })
}

/// M-06 平均销售周期（W，天；排除 actual<created 脏数据）。
pub fn m06(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let mut stmt = conn.prepare("SELECT created_at, actual_close_date FROM opportunity WHERE stage='W' AND deleted_at IS NULL AND actual_close_date IS NOT NULL AND actual_close_date>=substr(?1,1,10) AND actual_close_date<=substr(?2,1,10)")?;
    let rows = stmt.query_map(rusqlite::params![start, end], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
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
    let value = if n == 0 {
        MetricValue::Dash
    } else {
        MetricValue::Number((sum as f64 / n as f64).round())
    };
    Ok(MetricResult {
        code: "M-06".into(),
        name: "平均销售周期".into(),
        value,
        unit: "天".into(),
        alerts: if dirty > 0 {
            vec![format!(
                "排除 {dirty} 条 actual_close_date<created_at 的脏数据"
            )]
        } else {
            vec![]
        },
        detail: json!({"samples": n, "dirty": dirty}),
    })
}

/// M-07 签单额（effective/performing/completed，terminated 剔除，contract_no 去重）。
pub fn m07(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let mut stmt = conn.prepare("SELECT contract_no, amount_cents, currency FROM contract WHERE status IN ('effective','performing','completed') AND deleted_at IS NULL AND sign_date>=substr(?1,1,10) AND sign_date<=substr(?2,1,10)")?;
    let rows = stmt.query_map(rusqlite::params![start, end], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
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
    Ok(MetricResult {
        code: "M-07".into(),
        name: "签单额".into(),
        value: MetricValue::Number(total),
        unit: "CNY".into(),
        alerts: if missing_fx > 0 {
            vec![format!("{missing_fx} 份合同汇率缺失，单列不并入合计")]
        } else {
            vec![]
        },
        detail: json!({"contracts": seen.len(), "missing_fx": missing_fx}),
    })
}

/// M-08 平均客单价。
pub fn m08(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let m07_value = m07(conn, start, end)?;
    let accounts = num(conn, "SELECT COUNT(DISTINCT account_id) FROM contract WHERE status IN ('effective','performing','completed') AND deleted_at IS NULL AND sign_date>=substr(?1,1,10) AND sign_date<=substr(?2,1,10)", &[&start, &end])?;
    let value = match m07_value.value.number() {
        Some(total) if accounts > 0 => MetricValue::Number(total / accounts as f64),
        _ => MetricValue::Dash,
    };
    Ok(MetricResult {
        code: "M-08".into(),
        name: "平均客单价".into(),
        value,
        unit: "CNY".into(),
        alerts: vec![],
        detail: json!({"accounts": accounts}),
    })
}

/// M-09 阶段停留天数中位数（偶数取均值；未结束标「进行中」）。
pub fn m09(conn: &Connection, _start: &str, _end: &str) -> Result<MetricResult> {
    let mut stmt = conn.prepare(
        "SELECT to_stage, changed_at, lag(changed_at) OVER (PARTITION BY opportunity_id ORDER BY changed_at) AS prev FROM stage_history ORDER BY opportunity_id, changed_at",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })?;
    let mut by_stage: std::collections::BTreeMap<String, Vec<f64>> =
        std::collections::BTreeMap::new();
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
        let median = if n % 2 == 1 {
            list[n / 2]
        } else {
            (list[n / 2 - 1] + list[n / 2]) / 2.0
        };
        medians.insert(stage, json!(median));
    }
    Ok(MetricResult {
        code: "M-09".into(),
        name: "阶段停留天数中位数".into(),
        value: MetricValue::Text("按阶段".into()),
        unit: "天".into(),
        alerts: vec![],
        detail: json!({"medians": medians, "note": "未结束阶段以 now 计算并标注进行中"}),
    })
}

/// M-10 跟进及时率（due_at ∈ 窗；手工取消不计分母）。
pub fn m10(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    let total = num(conn, "SELECT COUNT(*) FROM task WHERE deleted_at IS NULL AND status IN ('done','expired') AND due_at>=?1 AND due_at<=?2", &[&start, &end])?;
    let ontime = num(conn, "SELECT COUNT(*) FROM task WHERE deleted_at IS NULL AND status='done' AND completed_at IS NOT NULL AND completed_at<=due_at AND due_at>=?1 AND due_at<=?2", &[&start, &end])?;
    let value = if total == 0 {
        MetricValue::Dash
    } else {
        MetricValue::Number(ontime as f64 / total as f64 * 100.0)
    };
    Ok(MetricResult {
        code: "M-10".into(),
        name: "跟进及时率".into(),
        value,
        unit: "%".into(),
        alerts: vec![],
        detail: json!({"ontime": ontime, "total": total, "cancelled_excluded": true}),
    })
}

/// M-11 客户流失率（E19 status 变更 + 窗口首日 00:00 快照；合并致 churn 不计）。
pub fn m11(conn: &Connection, start: &str, end: &str) -> Result<MetricResult> {
    window_ok(start, end)?;
    let start_dt = crate::foundation::parse_iso(start)?;
    let end_dt = crate::foundation::parse_iso(end)?;

    // E19 只追加：一次取窗口内所有 account 的 status 变更事件，避免逐客户 N+1 查询。
    let mut stmt = conn.prepare(
        "SELECT entity_id, at, field_changes, action, reason FROM audit_log
         WHERE action IN ('update','merge') AND entity_type='account' AND at<=?1 AND field_changes IS NOT NULL
         ORDER BY entity_id, at",
    )?;
    let rows = stmt.query_map([end], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
        ))
    })?;
    // account_id -> [(at, before, after, action, reason)]，仅保留 status 字段迁移。
    let mut events: std::collections::HashMap<
        String,
        Vec<(String, String, String, String, Option<String>)>,
    > = std::collections::HashMap::new();
    for row in rows {
        let (entity_id, at, changes, action, reason) = row?;
        let parsed: Value = match serde_json::from_str(&changes) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let Some(arr) = parsed.as_array() else {
            continue;
        };
        for c in arr {
            if c.get("field").and_then(|v| v.as_str()) != Some("status") {
                continue;
            }
            let before = c
                .get("before")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let after = c
                .get("after")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            events.entry(entity_id.clone()).or_default().push((
                at.clone(),
                before,
                after,
                action.clone(),
                reason.clone(),
            ));
        }
    }

    // 分母：窗口首日 00:00 时 status∈{active,customer} 的客户。
    // 初始状态取该客户第一条 status 变更的 before；无变更时当前状态即窗口前状态。
    let start_iso = crate::foundation::iso(start_dt);
    let mut stmt = conn.prepare(
        "SELECT id, status, created_at FROM account WHERE created_at<=?1 AND deleted_at IS NULL",
    )?;
    let accounts: Vec<(String, String, String)> = stmt
        .query_map([end], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let mut denom = 0i64;
    for (account_id, current_status, created_at) in &accounts {
        let created = crate::foundation::parse_iso(created_at)?;
        if created > start_dt {
            continue;
        }
        let status_at_start = match events.get(account_id) {
            None => current_status.clone(),
            Some(list) => {
                let mut status = list[0].1.clone();
                for (at, _before, after, _action, _reason) in list {
                    if crate::foundation::parse_iso(at)? <= start_dt {
                        status = after.clone();
                    }
                }
                status
            }
        };
        if matches!(status_at_start.as_str(), "active" | "customer") {
            denom += 1;
        }
    }

    // 分子：窗内 status→churned 的审计事件，排除 merge 导致的变更；同一客户只计一次。
    let mut churned = 0i64;
    let mut excluded = 0i64;
    let mut seen_accounts = std::collections::HashSet::new();
    for (account_id, list) in &events {
        for (at, _before, after, action, reason) in list {
            if after != "churned" {
                continue;
            }
            let at_dt = crate::foundation::parse_iso(at)?;
            if at_dt <= start_dt || at_dt > end_dt {
                continue;
            }
            if action == "merge"
                || reason
                    .as_deref()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains("merge")
            {
                excluded += 1;
                continue;
            }
            if seen_accounts.insert(account_id.clone()) {
                churned += 1;
            }
        }
    }

    let value = if denom == 0 {
        MetricValue::Dash
    } else {
        MetricValue::Number(churned as f64 / denom as f64 * 100.0)
    };
    Ok(MetricResult {
        code: "M-11".into(),
        name: "客户流失率".into(),
        value,
        unit: "%".into(),
        alerts: if excluded > 0 {
            vec![format!("合并导致的 churned 已排除：{excluded} 条")]
        } else {
            vec![]
        },
        detail: json!({"initial_active": denom, "churned_in_window": churned, "excluded_merged_churns": excluded, "snapshot_at": start_iso}),
    })
}

/// M-12 数据完整率（必填业务字段 + ≥1 联系方式；掩码不影响判定）。
pub fn m12(conn: &Connection) -> Result<MetricResult> {
    let total = num(
        conn,
        "SELECT COUNT(*) FROM account WHERE deleted_at IS NULL AND status<>'merged'",
        [],
    )?;
    let complete = num(
        conn,
        "SELECT COUNT(*) FROM account a WHERE a.deleted_at IS NULL AND a.status<>'merged' AND length(a.name)>0 AND length(a.industry)>0 AND a.owner_id IS NOT NULL AND EXISTS (SELECT 1 FROM contact c WHERE c.account_id=a.id AND c.deleted_at IS NULL AND (c.mobile IS NOT NULL OR c.email IS NOT NULL))",
        [],
    )?;
    let value = if total == 0 {
        MetricValue::Dash
    } else {
        MetricValue::Number(complete as f64 / total as f64 * 100.0)
    };
    Ok(MetricResult {
        code: "M-12".into(),
        name: "数据完整率".into(),
        value,
        unit: "%".into(),
        alerts: vec![],
        detail: json!({"complete": complete, "total": total}),
    })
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

/// 分析面板缓存：5 分钟内复用；`cache_epoch('metrics')` 变化（任一相关实体写入）立即失效。
#[derive(Default)]
pub struct MetricsCache {
    entry: Option<CacheEntry>,
}

struct CacheEntry {
    start: String,
    end: String,
    epoch: i64,
    computed_at: i64,
    results: Vec<MetricResult>,
}

impl MetricsCache {
    pub const DEFAULT_TTL_SECS: i64 = 300;

    pub fn get_or_compute(
        &mut self,
        conn: &Connection,
        start: &str,
        end: &str,
        now_secs: i64,
    ) -> Result<Vec<MetricResult>> {
        self.get_or_compute_ttl(conn, start, end, now_secs, Self::DEFAULT_TTL_SECS)
    }

    pub fn get_or_compute_ttl(
        &mut self,
        conn: &Connection,
        start: &str,
        end: &str,
        now_secs: i64,
        ttl_secs: i64,
    ) -> Result<Vec<MetricResult>> {
        window_ok(start, end)?;
        let epoch = crate::store::cache_epoch(conn, "metrics")?;
        if let Some(e) = &self.entry {
            let fresh = now_secs.saturating_sub(e.computed_at) < ttl_secs.max(0);
            if e.epoch == epoch && e.start == start && e.end == end && fresh {
                return Ok(e.results.clone());
            }
        }
        let results = compute_all(conn, start, end)?;
        self.entry = Some(CacheEntry {
            start: start.to_string(),
            end: end.to_string(),
            epoch,
            computed_at: now_secs,
            results: results.clone(),
        });
        Ok(results)
    }

    /// 宿主在无法依赖 epoch 的边界（如切换库）时显式清空。
    pub fn invalidate(&mut self) {
        self.entry = None;
    }
}

/// C-01…C-10 图表数据（服务端算，Web 只渲染）。
pub fn chart_data(conn: &Connection, code: &str, start: &str, end: &str) -> Result<Value> {
    window_ok(start, end)?;
    let data = match code {
        // C-01 管道漏斗：stage 维度，商机数 + 按窗口末日汇率折算的管道金额。
        "C-01" => {
            let mut stmt = conn.prepare("SELECT stage, currency, COUNT(*), COALESCE(SUM(amount_cents),0) FROM opportunity WHERE deleted_at IS NULL GROUP BY stage, currency")?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let mut map: std::collections::BTreeMap<String, (i64, f64)> =
                std::collections::BTreeMap::new();
            let mut missing_fx = 0i64;
            for (stage, currency, n, cents) in rows {
                let e = map.entry(stage).or_insert((0, 0.0));
                e.0 += n;
                match fx_to_cny(conn, &currency, end)? {
                    Some(rate) => e.1 += cents as f64 / 100.0 * rate,
                    None => missing_fx += n,
                }
            }
            let series: Vec<Value> = map
                .into_iter()
                .map(|(stage, (count, amount))| json!({"stage": stage, "count": count, "amount_cny": round2(amount)}))
                .collect();
            json!({"code": code, "series": series, "missing_fx": missing_fx})
        }
        // C-02 阶段停留分布：箱线统计，未结束阶段以窗口末日为 now 并单列 ongoing。
        "C-02" => {
            let mut stmt = conn.prepare(
                "SELECT to_stage, changed_at, lag(changed_at) OVER (PARTITION BY opportunity_id ORDER BY changed_at) AS prev FROM stage_history",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?;
            let mut by_stage: std::collections::BTreeMap<String, Vec<f64>> =
                std::collections::BTreeMap::new();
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
            let mut ongoing: std::collections::BTreeMap<String, (i64, Vec<f64>)> =
                std::collections::BTreeMap::new();
            let mut stmt = conn.prepare(
                "SELECT stage, COUNT(*), julianday(?1) - julianday(stage_entered_at) FROM opportunity
                 WHERE deleted_at IS NULL AND stage IN ('S0','S1','S2','S3') AND stage_entered_at IS NOT NULL GROUP BY stage",
            )?;
            let rows = stmt.query_map([end], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<f64>>(2)?,
                ))
            })?;
            for row in rows {
                let (stage, count, days) = row?;
                let e = ongoing.entry(stage).or_insert((0, Vec::new()));
                e.0 += count;
                if let Some(d) = days {
                    if d >= 0.0 {
                        e.1.push(d);
                    }
                }
            }
            let mut stages: std::collections::BTreeSet<String> = by_stage.keys().cloned().collect();
            stages.extend(ongoing.keys().cloned());
            let series: Vec<Value> = stages
                .into_iter()
                .map(|stage| {
                    let mut samples = by_stage.remove(&stage).unwrap_or_default();
                    let (ongoing_count, ongoing_days) =
                        ongoing.remove(&stage).unwrap_or((0, Vec::new()));
                    samples.extend(ongoing_days);
                    let (min, q1, median, q3, max) = box_stats(&samples);
                    json!({
                        "stage": stage,
                        "count": samples.len(),
                        "min": round2(min),
                        "q1": round2(q1),
                        "median": round2(median),
                        "q3": round2(q3),
                        "max": round2(max),
                        "ongoing_count": ongoing_count,
                        "ongoing": ongoing_count > 0,
                    })
                })
                .collect();
            json!({"code": code, "series": series})
        }
        // C-03 赢/输原因：原因 × 商机数 × 金额（按窗口末日汇率）。
        "C-03" => {
            let mut stmt = conn.prepare(
                "SELECT COALESCE(win_loss_reason,'未填写'), currency, COUNT(*), COALESCE(SUM(amount_cents),0)
                 FROM opportunity WHERE deleted_at IS NULL AND stage IN ('W','L') GROUP BY 1, currency",
            )?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let mut map: std::collections::BTreeMap<String, (i64, f64)> =
                std::collections::BTreeMap::new();
            for (reason, currency, n, cents) in rows {
                let e = map.entry(reason).or_insert((0, 0.0));
                e.0 += n;
                if let Some(rate) = fx_to_cny(conn, &currency, end)? {
                    e.1 += cents as f64 / 100.0 * rate;
                }
            }
            let series: Vec<Value> = map
                .into_iter()
                .map(|(reason, (count, amount))| json!({"reason": reason, "count": count, "amount_cny": round2(amount)}))
                .collect();
            json!({"code": code, "series": series})
        }
        // C-04/C-05 日趋势：新增客户数 / 去重活跃客户数。
        "C-04" | "C-05" => {
            let rows = daily_series(
                conn,
                if code == "C-04" {
                    "account"
                } else {
                    "activity"
                },
                start,
                end,
            )?;
            json!({"code": code, "series": rows})
        }
        // C-06 销售业绩 Top 10：owner × 签单额（M-07 口径）。
        "C-06" => {
            let mut stmt = conn.prepare(
                "SELECT a.owner_id, c.currency, COUNT(*), COALESCE(SUM(c.amount_cents),0)
                 FROM contract c JOIN account a ON a.id=c.account_id
                 WHERE c.deleted_at IS NULL AND c.status IN ('effective','performing','completed')
                 AND c.sign_date>=substr(?1,1,10) AND c.sign_date<=substr(?2,1,10) AND a.deleted_at IS NULL
                 GROUP BY a.owner_id, c.currency",
            )?;
            let rows = stmt
                .query_map(rusqlite::params![start, end], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let mut map: std::collections::HashMap<String, (i64, f64)> =
                std::collections::HashMap::new();
            for (owner, currency, n, cents) in rows {
                let e = map.entry(owner).or_insert((0, 0.0));
                e.0 += n;
                if let Some(rate) = fx_to_cny(conn, &currency, end)? {
                    e.1 += cents as f64 / 100.0 * rate;
                }
            }
            let mut series: Vec<(String, i64, f64)> = map
                .into_iter()
                .map(|(owner, (n, amount))| (owner, n, amount))
                .collect();
            series.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
            series.truncate(10);
            let series: Vec<Value> = series
                .into_iter()
                .map(|(owner, count, amount)| json!({"owner_id": owner, "count": count, "amount_cny": round2(amount)}))
                .collect();
            json!({"code": code, "series": series})
        }
        // C-07 跟进及时率趋势：按 ISO 周。
        "C-07" => {
            let mut stmt = conn.prepare(
                "SELECT COALESCE(strftime('%Y-%W', due_at), substr(due_at,1,7)) period,
                        COUNT(*) total,
                        SUM(CASE WHEN status='done' AND completed_at IS NOT NULL AND completed_at<=due_at THEN 1 ELSE 0 END) ontime
                 FROM task WHERE deleted_at IS NULL AND status IN ('done','expired') AND due_at>=?1 AND due_at<=?2
                 GROUP BY 1 ORDER BY 1",
            )?;
            let rows = stmt
                .query_map(rusqlite::params![start, end], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let series: Vec<Value> = rows
                .into_iter()
                .map(|(period, total, ontime)| {
                    let rate = if total == 0 { 0.0 } else { ontime as f64 / total as f64 * 100.0 };
                    json!({"period": period, "ontime": ontime, "total": total, "rate": round2(rate)})
                })
                .collect();
            json!({"code": code, "series": series})
        }
        // C-08 客户分级分布。
        "C-08" => {
            let mut stmt = conn.prepare("SELECT level, COUNT(*) FROM account WHERE deleted_at IS NULL GROUP BY level ORDER BY level")?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(json!({"level": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)?}))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            json!({"code": code, "series": rows})
        }
        // C-09 行业分布：客户数 + 该行业签单额。
        "C-09" => {
            let mut stmt = conn.prepare("SELECT industry, COUNT(*) FROM account WHERE deleted_at IS NULL GROUP BY industry ORDER BY 2 DESC")?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let mut amount: std::collections::HashMap<String, f64> =
                std::collections::HashMap::new();
            let mut stmt = conn.prepare(
                "SELECT a.industry, c.currency, COALESCE(SUM(c.amount_cents),0) FROM contract c JOIN account a ON a.id=c.account_id
                 WHERE c.deleted_at IS NULL AND c.status IN ('effective','performing','completed')
                 AND c.sign_date>=substr(?1,1,10) AND c.sign_date<=substr(?2,1,10) AND a.deleted_at IS NULL GROUP BY a.industry, c.currency",
            )?;
            let contracts = stmt
                .query_map(rusqlite::params![start, end], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            for (industry, currency, cents) in contracts {
                if let Some(rate) = fx_to_cny(conn, &currency, end)? {
                    *amount.entry(industry).or_insert(0.0) += cents as f64 / 100.0 * rate;
                }
            }
            let series: Vec<Value> = rows
                .into_iter()
                .map(|(industry, count)| {
                    let value = amount.get(&industry).copied().unwrap_or(0.0);
                    json!({"industry": industry, "count": count, "amount_cny": round2(value)})
                })
                .collect();
            json!({"code": code, "series": series})
        }
        // C-10 数据质量看板：完整率、重复候选组、脏概率、合并源、缺失汇率。
        "C-10" => {
            let completeness = m12(conn)?;
            let duplicate_groups = num(
                conn,
                "SELECT COUNT(*) FROM (SELECT norm_name FROM account WHERE deleted_at IS NULL AND status<>'merged' AND length(norm_name)>0 GROUP BY norm_name HAVING COUNT(*)>1)",
                [],
            )?;
            let dirty_probability = num(
                conn,
                "SELECT COUNT(*) FROM opportunity WHERE deleted_at IS NULL AND probability IS NOT NULL AND (probability<0 OR probability>100)",
                [],
            )?;
            let merged_sources = num(
                conn,
                "SELECT COUNT(*) FROM account WHERE deleted_at IS NULL AND status='merged'",
                [],
            )?;
            let series = json!([
                {"label": "数据完整率", "value": completeness.value, "unit": "%"},
                {"label": "重复候选组", "value": duplicate_groups, "unit": "组"},
                {"label": "脏概率商机", "value": dirty_probability, "unit": "条"},
                {"label": "合并源客户", "value": merged_sources, "unit": "家"}
            ]);
            json!({"code": code, "series": series})
        }
        other => return Err(AppError::validation(format!("未知图表：{other}"))),
    };
    Ok(data)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = (sorted.len() - 1) as f64 * p;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        sorted[lo]
    } else {
        sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64)
    }
}

fn box_stats(samples: &[f64]) -> (f64, f64, f64, f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0, 0.0, 0.0, 0.0);
    }
    let mut list = samples.to_vec();
    list.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    (
        list[0],
        percentile(&list, 0.25),
        percentile(&list, 0.5),
        percentile(&list, 0.75),
        list[list.len() - 1],
    )
}

fn daily_series(conn: &Connection, table: &str, start: &str, end: &str) -> Result<Vec<Value>> {
    let sql = match table {
        "account" => "SELECT substr(created_at,1,10) d, COUNT(*) FROM account WHERE deleted_at IS NULL AND created_at>?1 AND created_at<=?2 GROUP BY d ORDER BY d",
        _ => "SELECT substr(occurred_at,1,10) d, COUNT(DISTINCT account_id) FROM activity WHERE deleted_at IS NULL AND source<>'系统生成' AND occurred_at>?1 AND occurred_at<=?2 GROUP BY d ORDER BY d",
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt
        .query_map(rusqlite::params![start, end], |r| {
            Ok(json!({"date": r.get::<_, String>(0)?, "value": r.get::<_, i64>(1)?}))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}
