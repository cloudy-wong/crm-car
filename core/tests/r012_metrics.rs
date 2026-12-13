use crm_core::metrics::{self, MetricValue};
use crm_core::models::*;
use crm_core::testkit::*;

fn base_fixture() -> Fixture {
    let mut fx = fixture_at("2025-12-01T00:00:00Z");
    let admin = fx.admin.clone();
    for i in 0..100 {
        insert_account(
            &mut fx,
            &admin,
            &format!("期初客户{i:03}"),
            AccountStatus::Active,
        )
        .unwrap();
    }
    fx
}

#[test]
fn test_r012_churn_rate_five_percent() {
    let mut fx = base_fixture();
    let admin = fx.admin.clone();
    let ids: Vec<crm_core::Id> = {
        let mut stmt = fx
            .db
            .conn()
            .prepare("SELECT id FROM account ORDER BY name LIMIT 5")
            .unwrap();
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .unwrap()
            .into_iter()
            .map(|id| crm_core::Id::from_str_checked(&id).unwrap())
            .collect()
    };
    for id in ids.iter() {
        audit_status_change(
            &mut fx,
            id,
            AccountStatus::Active,
            AccountStatus::Churned,
            "2026-02-01T10:00:00Z",
            "update",
            "客户流失",
        )
        .unwrap();
    }
    let result =
        metrics::m11(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-04-01T00:00:00Z").unwrap();
    assert_eq!(result.value, MetricValue::Number(5.0));
    assert_eq!(result.detail["initial_active"], 100);
    let _ = admin;
}

#[test]
fn test_r012_merged_churn_excluded() {
    let mut fx = base_fixture();
    let admin = fx.admin.clone();
    let id: String = fx
        .db
        .conn()
        .query_row("SELECT id FROM account ORDER BY name LIMIT 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    let id = crm_core::Id::from_str_checked(&id).unwrap();
    audit_status_change(
        &mut fx,
        &id,
        AccountStatus::Active,
        AccountStatus::Churned,
        "2026-02-01T10:00:00Z",
        "merge",
        "merge:merged into other",
    )
    .unwrap();
    let result =
        metrics::m11(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-04-01T00:00:00Z").unwrap();
    assert_eq!(result.detail["churned_in_window"], 0);
    assert_eq!(result.detail["excluded_merged_churns"], 1);
    let _ = admin;
}

#[test]
fn test_r012_window_start_snapshot() {
    let mut fx = base_fixture();
    let admin = fx.admin.clone();
    // 窗口开始后才创建：不计入分母
    let inside = insert_account(&mut fx, &admin, "窗内新建客户", AccountStatus::Active).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET created_at='2026-02-01T00:00:00Z' WHERE id=?1",
            [inside.id.as_str()],
        )
        .unwrap();
    // 期初为 lead，窗内变 active：不计入分母
    let lead = insert_account(&mut fx, &admin, "期初线索", AccountStatus::Lead).unwrap();
    audit_status_change(
        &mut fx,
        &lead.id,
        AccountStatus::Lead,
        AccountStatus::Active,
        "2026-01-15T00:00:00Z",
        "update",
        "窗内转 active",
    )
    .unwrap();
    let result =
        metrics::m11(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-04-01T00:00:00Z").unwrap();
    assert_eq!(
        result.detail["initial_active"], 100,
        "期初快照只算窗口首日 active/customer"
    );
}

#[test]
fn test_r012_zero_denominator_dash() {
    let fx = base_fixture();
    let result =
        metrics::m11(fx.db.conn(), "2024-01-01T00:00:00Z", "2024-02-01T00:00:00Z").unwrap();
    assert_eq!(result.value, MetricValue::Dash);
    assert_eq!(result.value.display(), "—");
}

#[test]
fn test_r012_reproducible() {
    let mut fx = base_fixture();
    let id: String = fx
        .db
        .conn()
        .query_row("SELECT id FROM account LIMIT 1", [], |r| r.get(0))
        .unwrap();
    let id = crm_core::Id::from_str_checked(&id).unwrap();
    audit_status_change(
        &mut fx,
        &id,
        AccountStatus::Active,
        AccountStatus::Churned,
        "2026-02-01T00:00:00Z",
        "update",
        "流失",
    )
    .unwrap();
    let a = metrics::m11(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-04-01T00:00:00Z").unwrap();
    let b = metrics::m11(fx.db.conn(), "2026-01-01T00:00:00Z", "2026-04-01T00:00:00Z").unwrap();
    assert_eq!(a.value, b.value);
    assert_eq!(a.detail, b.detail);
}
