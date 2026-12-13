//! S8 分析层门禁用例：M-01…M-12 + C-01…C-10、缓存 epoch/TTL、M-11 的 E19 口径。
use crm_core::foundation::{ErrorCode, Id};
use crm_core::metrics::{self, MetricValue, MetricsCache};
use crm_core::models::*;
use crm_core::store;
use crm_core::testkit::*;

fn seed_activity(fx: &mut Fixture, account: &Id, at: &str, source: &str) {
    fx.db
        .conn()
        .execute(
            "INSERT INTO activity (id,type,subject,account_id,occurred_at,content,result,source,is_backfill,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
             VALUES (?1,'电话','指标活动',?2,?3,'内容','待跟进',?4,0,?3,?5,?3,?5,1,?6)",
            rusqlite::params![Id::new().as_str(), account.as_str(), at, source, fx.admin.user_id.as_str(), fx.admin.device_id],
        )
        .unwrap();
}

fn seed_task(
    fx: &mut Fixture,
    account: &Id,
    due: &str,
    status: TaskStatus,
    completed: Option<&str>,
) {
    fx.db
        .conn()
        .execute(
            "INSERT INTO task (id,title,type,due_at,status,owner_id,related_type,related_id,completed_at,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
             VALUES (?1,'指标任务','回访',?2,?3,?4,'account',?5,?6,?7,?4,?7,?4,1,?8)",
            rusqlite::params![
                Id::new().as_str(), due, status.as_str(), fx.admin.user_id.as_str(), account.as_str(), completed,
                fx.now, fx.admin.device_id
            ],
        )
        .unwrap();
}

fn seed_stage(fx: &mut Fixture, opp: &Id, from: &str, to: &str, at: &str) {
    fx.db
        .conn()
        .execute(
            "INSERT INTO stage_history (id,opportunity_id,from_stage,to_stage,changed_by,changed_at)
             VALUES (?1,?2,?3,?4,?5,?6)",
            rusqlite::params![Id::new().as_str(), opp.as_str(), from, to, fx.admin.user_id.as_str(), at],
        )
        .unwrap();
}

fn set_opp(
    conn: &rusqlite::Connection,
    opp: &Id,
    amount_cents: i64,
    currency: &str,
    probability: Option<i32>,
    expected: &str,
    actual: Option<&str>,
    reason: Option<&str>,
    stage: &str,
) {
    conn.execute(
        "UPDATE opportunity SET amount_cents=?2,currency=?3,probability=?4,expected_close_date=?5,actual_close_date=?6,win_loss_reason=?7,stage=?8,stage_entered_at=?9 WHERE id=?1",
        rusqlite::params![opp.as_str(), amount_cents, currency, probability, expected, actual, reason, stage, "2026-01-01T00:00:00Z"],
    )
    .unwrap();
}

#[test]
fn test_s8_all_twelve_metrics_compute_with_expected_values() {
    let mut fx = fixture_at("2025-12-01T00:00:00Z");
    let admin = fx.admin.clone();
    let mut accounts = Vec::new();
    for i in 0..100 {
        let a = insert_account(
            &mut fx,
            &admin,
            &format!("期初客户{i:03}"),
            AccountStatus::Active,
        )
        .unwrap();
        add_contact(&mut fx, &a.id, &format!("联系人{i:03}"), true).unwrap();
        accounts.push(a);
    }
    // 窗口内新增 3 家（created_at 落在 2026 年）。
    for i in 0..3 {
        let a = insert_account(
            &mut fx,
            &admin,
            &format!("窗内客户{i}"),
            AccountStatus::Active,
        )
        .unwrap();
        add_contact(&mut fx, &a.id, &format!("窗内联系人{i}"), true).unwrap();
        fx.db
            .conn()
            .execute(
                "UPDATE account SET created_at=?2 WHERE id=?1",
                rusqlite::params![a.id.as_str(), format!("2026-02-0{}T00:00:00Z", i + 1)],
            )
            .unwrap();
    }
    // 活跃客户：2 家客户各有 1 条手工活动；系统生成的不计。
    seed_activity(&mut fx, &accounts[0].id, "2026-02-01T00:00:00Z", "手工");
    seed_activity(&mut fx, &accounts[1].id, "2026-02-02T00:00:00Z", "手工");
    seed_activity(&mut fx, &accounts[2].id, "2026-02-03T00:00:00Z", "系统生成");

    // 管道：S0–S3 各 100.00，CNY，概率 50（M-04 使用手工覆盖值）。
    for (i, stage) in [OppStage::S0, OppStage::S1, OppStage::S2, OppStage::S3]
        .iter()
        .enumerate()
    {
        let opp = add_open_opportunity(&mut fx, &admin, &accounts[i].id, *stage).unwrap();
        set_opp(
            fx.db.conn(),
            &opp,
            10_000,
            "CNY",
            Some(50),
            "2026-07-01",
            None,
            None,
            stage.as_str(),
        );
    }
    // 赢单 1 / 输单 1；W 的 created_at=2025-12-01、actual_close_date=2026-03-01（90 天）。
    let won = add_open_opportunity(&mut fx, &admin, &accounts[4].id, OppStage::S3).unwrap();
    set_opp(
        fx.db.conn(),
        &won,
        10_000,
        "CNY",
        Some(100),
        "2026-03-01",
        Some("2026-03-01"),
        Some("价格"),
        "W",
    );
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET created_at='2025-12-01T00:00:00Z' WHERE id=?1",
            [won.as_str()],
        )
        .unwrap();
    let lost = add_open_opportunity(&mut fx, &admin, &accounts[5].id, OppStage::S3).unwrap();
    set_opp(
        fx.db.conn(),
        &lost,
        10_000,
        "CNY",
        Some(100),
        "2026-03-01",
        Some("2026-03-01"),
        Some("功能"),
        "L",
    );
    // 签单额：1 份 effective 合同 1000.00。
    add_contract(&mut fx, &admin, &accounts[6].id, ContractStatus::Effective).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE contract SET amount_cents=100000, sign_date='2026-02-01' WHERE account_id=?1",
            [accounts[6].id.as_str()],
        )
        .unwrap();
    // 阶段停留：S1 两条样本 2 天与 4 天 → 中位数 3。
    let o1 = add_open_opportunity(&mut fx, &admin, &accounts[7].id, OppStage::S1).unwrap();
    set_opp(
        fx.db.conn(),
        &o1,
        10_000,
        "CNY",
        Some(50),
        "2027-01-01",
        None,
        None,
        "S1",
    );
    seed_stage(&mut fx, &o1, "S0", "S1", "2026-01-03T00:00:00Z");
    fx.db.conn().execute("INSERT INTO stage_history (id,opportunity_id,from_stage,to_stage,changed_by,changed_at) VALUES (?1,?2,'S0','S1',?3,'2026-01-01T00:00:00Z')", rusqlite::params![Id::new().as_str(), o1.as_str(), admin.user_id.as_str()]).unwrap();
    let o2 = add_open_opportunity(&mut fx, &admin, &accounts[8].id, OppStage::S1).unwrap();
    set_opp(
        fx.db.conn(),
        &o2,
        10_000,
        "CNY",
        Some(50),
        "2027-01-01",
        None,
        None,
        "S1",
    );
    seed_stage(&mut fx, &o2, "S0", "S1", "2026-01-05T00:00:00Z");
    fx.db.conn().execute("INSERT INTO stage_history (id,opportunity_id,from_stage,to_stage,changed_by,changed_at) VALUES (?1,?2,'S0','S1',?3,'2026-01-01T00:00:00Z')", rusqlite::params![Id::new().as_str(), o2.as_str(), admin.user_id.as_str()]).unwrap();
    // 跟进及时率：1 及时 done + 1 逾期 expired = 50%；cancelled 不计分母。
    seed_task(
        &mut fx,
        &accounts[9].id,
        "2026-02-01T00:00:00Z",
        TaskStatus::Done,
        Some("2026-02-01T00:00:00Z"),
    );
    seed_task(
        &mut fx,
        &accounts[9].id,
        "2026-02-02T00:00:00Z",
        TaskStatus::Expired,
        None,
    );
    seed_task(
        &mut fx,
        &accounts[9].id,
        "2026-02-03T00:00:00Z",
        TaskStatus::Cancelled,
        None,
    );
    // M-11：期初 100 家 active，窗内 5 家 churned。
    for a in accounts.iter().take(5) {
        audit_status_change(
            &mut fx,
            &a.id,
            AccountStatus::Active,
            AccountStatus::Churned,
            "2026-02-10T00:00:00Z",
            "update",
            "流失",
        )
        .unwrap();
    }

    let all =
        metrics::compute_all(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z").unwrap();
    let codes: Vec<&str> = all.iter().map(|m| m.code.as_str()).collect();
    assert_eq!(
        codes,
        vec![
            "M-01", "M-02", "M-03", "M-04", "M-05", "M-06", "M-07", "M-08", "M-09", "M-10", "M-11",
            "M-12"
        ]
    );
    let get = |code: &str| all.iter().find(|m| m.code == code).unwrap();
    assert_eq!(get("M-01").value, MetricValue::Number(3.0), "窗内新增 3 家");
    assert_eq!(
        get("M-02").value,
        MetricValue::Number(2.0),
        "系统生成活动不计"
    );
    assert_eq!(
        get("M-03").value,
        MetricValue::Number(400.0),
        "S0–S3 各 100.00"
    );
    assert_eq!(
        get("M-04").value,
        MetricValue::Number(200.0),
        "手工概率 50% 优先"
    );
    assert_eq!(get("M-05").value, MetricValue::Number(50.0));
    assert_eq!(get("M-06").value, MetricValue::Number(90.0));
    assert_eq!(get("M-07").value, MetricValue::Number(1000.0));
    assert_eq!(get("M-08").value, MetricValue::Number(1000.0));
    assert_eq!(get("M-09").detail["medians"]["S1"], 3.0);
    assert_eq!(get("M-10").value, MetricValue::Number(50.0));
    assert_eq!(get("M-11").value, MetricValue::Number(5.0));
    assert_eq!(
        get("M-12").value,
        MetricValue::Number(100.0),
        "100 家期初客户都有联系人"
    );
}

#[test]
fn test_s8_m03_m04_m07_currency_missing_fx_and_dirty_probability() {
    let mut fx = fixture_at("2026-01-01T00:00:00Z");
    let admin = fx.admin.clone();
    let a = insert_account(&mut fx, &admin, "汇率客户", AccountStatus::Active).unwrap();
    // 1 USD = 7.2 CNY。
    fx.db
        .conn()
        .execute(
            "INSERT INTO fx_rate (id,base,quote,rate_date,rate_micro,created_at) VALUES (?1,'USD','CNY','2026-01-01',7200000,'2026-01-01T00:00:00Z')",
            [Id::new().as_str()],
        )
        .unwrap();
    let usd = add_open_opportunity(&mut fx, &admin, &a.id, OppStage::S0).unwrap();
    // 历史/同步数据可能绕过应用的 0–100 校验；用 PRAGMA 模拟脏数据，验证指标层告警。
    fx.db
        .conn()
        .execute_batch("PRAGMA ignore_check_constraints=ON;")
        .unwrap();
    set_opp(
        fx.db.conn(),
        &usd,
        10_000,
        "USD",
        Some(150),
        "2026-07-01",
        None,
        None,
        "S0",
    );
    fx.db
        .conn()
        .execute_batch("PRAGMA ignore_check_constraints=OFF;")
        .unwrap();
    let eur = add_open_opportunity(&mut fx, &admin, &a.id, OppStage::S0).unwrap();
    set_opp(
        fx.db.conn(),
        &eur,
        10_000,
        "EUR",
        Some(50),
        "2026-08-01",
        None,
        None,
        "S0",
    );

    let m3 = metrics::m03(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z").unwrap();
    assert_eq!(m3.value, MetricValue::Number(720.0), "EUR 缺汇率不并入合计");
    assert_eq!(m3.detail["missing_fx"], 1);
    assert!(m3.alerts.iter().any(|a| a.contains("汇率缺失")));
    let m4 = metrics::m04(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z").unwrap();
    assert_eq!(
        m4.value,
        MetricValue::Number(72.0),
        "USD 100 × 7.2 × S0 默认 10%"
    );
    assert_eq!(
        m4.detail["dirty_probability"], 1,
        "probability=150 计脏数据"
    );
    assert!(m4.alerts.iter().any(|a| a.contains("概率越界")));

    let contract = add_contract(&mut fx, &admin, &a.id, ContractStatus::Effective).unwrap();
    fx.db
        .conn()
        .execute("UPDATE contract SET amount_cents=20000, currency='USD', sign_date='2026-02-01' WHERE id=?1", [contract.as_str()])
        .unwrap();
    let terminated = add_contract(&mut fx, &admin, &a.id, ContractStatus::Terminated).unwrap();
    fx.db
        .conn()
        .execute("UPDATE contract SET amount_cents=99900, currency='USD', sign_date='2026-02-02' WHERE id=?1", [terminated.as_str()])
        .unwrap();
    let m7 = metrics::m07(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z").unwrap();
    assert_eq!(
        m7.value,
        MetricValue::Number(1440.0),
        "terminated 剔除，USD 200×7.2"
    );
    assert_eq!(m7.detail["contracts"], 1);
    let m8 = metrics::m08(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z").unwrap();
    assert_eq!(m8.value, MetricValue::Number(1440.0), "1 个客户 1 单");
}

#[test]
fn test_s8_m05_m06_m09_m10_m12_boundaries() {
    let mut fx = fixture_at("2026-01-01T00:00:00Z");
    let admin = fx.admin.clone();
    let a = insert_account(&mut fx, &admin, "边界客户", AccountStatus::Active).unwrap();
    // M-05 分母 0 → —。
    let m5 = metrics::m05(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z").unwrap();
    assert_eq!(m5.value, MetricValue::Dash);
    // M-06 脏数据：actual_close_date < created_at 排除并告警。
    let dirty = add_open_opportunity(&mut fx, &admin, &a.id, OppStage::W).unwrap();
    set_opp(
        fx.db.conn(),
        &dirty,
        10_000,
        "CNY",
        Some(100),
        "2026-03-01",
        Some("2026-02-01"),
        Some("价格"),
        "W",
    );
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET created_at='2026-03-01T00:00:00Z' WHERE id=?1",
            [dirty.as_str()],
        )
        .unwrap();
    let m6 = metrics::m06(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z").unwrap();
    assert_eq!(m6.value, MetricValue::Dash);
    assert_eq!(m6.detail["dirty"], 1);
    // M-09 偶数样本取均值：2 天 + 4 天 → 3 天。
    let o1 = add_open_opportunity(&mut fx, &admin, &a.id, OppStage::S1).unwrap();
    fx.db.conn().execute("INSERT INTO stage_history (id,opportunity_id,from_stage,to_stage,changed_by,changed_at) VALUES (?1,?2,'S0','S1',?3,'2026-01-01T00:00:00Z')", rusqlite::params![Id::new().as_str(), o1.as_str(), admin.user_id.as_str()]).unwrap();
    seed_stage(&mut fx, &o1, "S0", "S1", "2026-01-03T00:00:00Z");
    let o2 = add_open_opportunity(&mut fx, &admin, &a.id, OppStage::S1).unwrap();
    fx.db.conn().execute("INSERT INTO stage_history (id,opportunity_id,from_stage,to_stage,changed_by,changed_at) VALUES (?1,?2,'S0','S1',?3,'2026-01-01T00:00:00Z')", rusqlite::params![Id::new().as_str(), o2.as_str(), admin.user_id.as_str()]).unwrap();
    seed_stage(&mut fx, &o2, "S0", "S1", "2026-01-05T00:00:00Z");
    let m9 = metrics::m09(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z").unwrap();
    assert_eq!(m9.detail["medians"]["S1"], 3.0);
    // M-10 cancelled 不计分母；open 不计。
    seed_task(
        &mut fx,
        &a.id,
        "2026-02-01T00:00:00Z",
        TaskStatus::Done,
        Some("2026-02-01T00:00:00Z"),
    );
    seed_task(
        &mut fx,
        &a.id,
        "2026-02-02T00:00:00Z",
        TaskStatus::Expired,
        None,
    );
    seed_task(
        &mut fx,
        &a.id,
        "2026-02-03T00:00:00Z",
        TaskStatus::Cancelled,
        Some("2026-02-03T00:00:00Z"),
    );
    seed_task(
        &mut fx,
        &a.id,
        "2026-02-04T00:00:00Z",
        TaskStatus::Open,
        None,
    );
    let m10 = metrics::m10(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z").unwrap();
    assert_eq!(m10.value, MetricValue::Number(50.0));
    assert_eq!(m10.detail["total"], 2);
    // M-12：一个客户无联系人 → 50%。
    let b = insert_account(&mut fx, &admin, "缺联系人客户", AccountStatus::Active).unwrap();
    add_contact(&mut fx, &a.id, "有联系人", true).unwrap();
    let _ = b;
    let m12 = metrics::m12(fx.db.conn()).unwrap();
    assert_eq!(m12.value, MetricValue::Number(50.0));
    assert_eq!(m12.detail["total"], 2);
}

#[test]
fn test_s8_m11_reads_status_events_from_e19() {
    let mut fx = fixture_at("2025-12-01T00:00:00Z");
    let admin = fx.admin.clone();
    let a = insert_account(&mut fx, &admin, "审计客户", AccountStatus::Active).unwrap();
    // 只改当前 status、不写 E19：按 M-11 口径不得计入分子。
    fx.db
        .conn()
        .execute(
            "UPDATE account SET status='churned' WHERE id=?1",
            [a.id.as_str()],
        )
        .unwrap();
    let m11 = metrics::m11(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z").unwrap();
    assert_eq!(m11.detail["churned_in_window"], 0);
    assert_eq!(
        m11.detail["initial_active"], 0,
        "当前状态被当作无审计时的回退值"
    );
    // 补一条 E19 变更后，分子按审计记录计 1。
    fx.db
        .conn()
        .execute(
            "UPDATE account SET status='active' WHERE id=?1",
            [a.id.as_str()],
        )
        .unwrap();
    audit_status_change(
        &mut fx,
        &a.id,
        AccountStatus::Active,
        AccountStatus::Churned,
        "2026-02-01T00:00:00Z",
        "update",
        "流失",
    )
    .unwrap();
    let m11 = metrics::m11(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z").unwrap();
    assert_eq!(m11.detail["initial_active"], 1);
    assert_eq!(m11.detail["churned_in_window"], 1);
}

#[test]
fn test_s8_all_ten_charts_have_shapes_and_unknown_rejected() {
    let mut fx = fixture_at("2026-01-01T00:00:00Z");
    let admin = fx.admin.clone();
    let a = insert_account(&mut fx, &admin, "图表客户", AccountStatus::Active).unwrap();
    add_contact(&mut fx, &a.id, "图表联系人", true).unwrap();
    seed_activity(&mut fx, &a.id, "2026-02-01T00:00:00Z", "手工");
    let o = add_open_opportunity(&mut fx, &admin, &a.id, OppStage::S2).unwrap();
    set_opp(
        fx.db.conn(),
        &o,
        10_000,
        "CNY",
        Some(50),
        "2026-07-01",
        Some("2026-03-01"),
        Some("价格"),
        "W",
    );
    fx.db.conn().execute("INSERT INTO stage_history (id,opportunity_id,from_stage,to_stage,changed_by,changed_at) VALUES (?1,?2,'S1','S2',?3,'2026-01-05T00:00:00Z')", rusqlite::params![Id::new().as_str(), o.as_str(), admin.user_id.as_str()]).unwrap();
    add_contract(&mut fx, &admin, &a.id, ContractStatus::Effective).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE contract SET sign_date='2026-02-01' WHERE account_id=?1",
            [a.id.as_str()],
        )
        .unwrap();
    seed_task(
        &mut fx,
        &a.id,
        "2026-02-01T00:00:00Z",
        TaskStatus::Done,
        Some("2026-02-01T00:00:00Z"),
    );

    let codes = [
        "C-01", "C-02", "C-03", "C-04", "C-05", "C-06", "C-07", "C-08", "C-09", "C-10",
    ];
    for code in codes {
        let value = metrics::chart_data(
            fx.db.conn(),
            code,
            "2026-01-01T00:00:00Z",
            "2026-12-31T23:59:59Z",
        )
        .unwrap();
        assert_eq!(value["code"], code);
        assert!(value["series"].is_array(), "{code} series 应为数组");
    }
    let c1 = metrics::chart_data(
        fx.db.conn(),
        "C-01",
        "2026-01-01T00:00:00Z",
        "2026-12-31T23:59:59Z",
    )
    .unwrap();
    assert!(c1["series"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["stage"] == "W" && row["amount_cny"].as_f64().unwrap() > 0.0));
    let c2 = metrics::chart_data(
        fx.db.conn(),
        "C-02",
        "2026-01-01T00:00:00Z",
        "2026-12-31T23:59:59Z",
    )
    .unwrap();
    assert!(c2["series"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row.get("q1").is_some() && row.get("median").is_some()));
    let c7 = metrics::chart_data(
        fx.db.conn(),
        "C-07",
        "2026-01-01T00:00:00Z",
        "2026-12-31T23:59:59Z",
    )
    .unwrap();
    assert!(c7["series"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["rate"] == 100.0));
    let c10 = metrics::chart_data(
        fx.db.conn(),
        "C-10",
        "2026-01-01T00:00:00Z",
        "2026-12-31T23:59:59Z",
    )
    .unwrap();
    assert!(c10["series"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["label"] == "重复候选组"));
    let err = metrics::chart_data(
        fx.db.conn(),
        "C-99",
        "2026-01-01T00:00:00Z",
        "2026-12-31T23:59:59Z",
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Validation);
}

#[test]
fn test_s8_metrics_cache_ttl_and_epoch_invalidation() {
    let mut fx = fixture_at("2026-02-01T00:00:00Z");
    let admin = fx.admin.clone();
    insert_account(&mut fx, &admin, "缓存客户1", AccountStatus::Active).unwrap();
    let mut cache = MetricsCache::default();
    let start = "2026-01-01T00:00:00Z";
    let end = "2026-12-31T23:59:59Z";

    let first = cache
        .get_or_compute_ttl(fx.db.conn(), start, end, 1_000, 300)
        .unwrap();
    let m01 = first
        .iter()
        .find(|m| m.code == "M-01")
        .unwrap()
        .value
        .clone();
    assert_eq!(m01, MetricValue::Number(1.0));
    // 直接写库（不 bump epoch）后 TTL 内仍复用旧结果。
    insert_account(&mut fx, &admin, "缓存客户2", AccountStatus::Active).unwrap();
    let second = cache
        .get_or_compute_ttl(fx.db.conn(), start, end, 1_100, 300)
        .unwrap();
    assert_eq!(
        second.iter().find(|m| m.code == "M-01").unwrap().value,
        MetricValue::Number(1.0)
    );
    // 超过 5 分钟重算。
    let third = cache
        .get_or_compute_ttl(fx.db.conn(), start, end, 1_301, 300)
        .unwrap();
    assert_eq!(
        third.iter().find(|m| m.code == "M-01").unwrap().value,
        MetricValue::Number(2.0)
    );
    // 统一写入链 bump epoch：即使 TTL 内也立即失效。
    let a = insert_account(&mut fx, &admin, "缓存客户3", AccountStatus::Active).unwrap();
    store::update_account(
        &mut fx.db,
        &admin,
        "2026-01-02T00:00:00Z",
        &a.id,
        AccountPatch {
            phone: Some("13700000000".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let fourth = cache
        .get_or_compute_ttl(fx.db.conn(), start, end, 1_302, 300)
        .unwrap();
    assert_eq!(
        fourth.iter().find(|m| m.code == "M-01").unwrap().value,
        MetricValue::Number(3.0)
    );
    cache.invalidate();
}

#[test]
fn test_s8_window_and_dash_boundaries() {
    let fx = fixture();
    let err = metrics::compute_all(fx.db.conn(), "2026-12-31T00:00:00Z", "2026-01-01T00:00:00Z")
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Validation);
    let err = metrics::chart_data(
        fx.db.conn(),
        "C-01",
        "2026-01-01T00:00:00Z",
        "2026-01-01T00:00:00Z",
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Validation);
    let dash = MetricValue::Dash;
    assert_eq!(dash.display(), "—");
    assert!(dash.is_dash());
}

#[test]
fn test_s8_perf_indexes_present() {
    let fx = fixture();
    let mut stmt = fx
        .db
        .conn()
        .prepare("SELECT name FROM sqlite_master WHERE type='index' AND name NOT LIKE 'sqlite_%'")
        .unwrap();
    let names: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    for required in [
        "ix_account_phone",
        "ix_account_created",
        "ix_account_metrics",
        "ix_opportunity_stage_expected",
        "ix_opportunity_metrics",
        "ix_activity_occurred_account",
    ] {
        assert!(
            names.iter().any(|n| n == required),
            "缺少指标/导入热路径索引：{required}"
        );
    }
}
