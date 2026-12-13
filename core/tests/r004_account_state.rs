use crm_core::models::*;
use crm_core::store;
use crm_core::testkit::*;
use rusqlite::params;

#[test]
fn test_r004_lead_to_customer_rejected() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let lead = insert_account(&mut fx, &admin, "线索直转客户", AccountStatus::Lead).unwrap();
    let err = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &lead.id,
        AccountStatus::Customer,
        None,
    )
    .unwrap_err();
    assert!(err.message.contains("线索"), "{}", err.message);
}

#[test]
fn test_r004_active_customer_needs_contract() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "无合同转客户", AccountStatus::Active).unwrap();
    let err = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &account.id,
        AccountStatus::Customer,
        None,
    )
    .unwrap_err();
    assert!(err.message.contains("effective"), "{}", err.message);
}

#[test]
fn test_r004_active_customer_with_contract() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "有合同转客户", AccountStatus::Active).unwrap();
    add_contract(&mut fx, &admin, &account.id, ContractStatus::Effective).unwrap();
    let updated = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &account.id,
        AccountStatus::Customer,
        None,
    )
    .unwrap();
    assert_eq!(updated.status, AccountStatus::Customer);
    let history: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM audit_log WHERE entity_type='account' AND entity_id=?1 AND action='update' AND field_changes LIKE '%\"status\"%'",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(history >= 1, "状态变更必须写审计（E19 状态历史）");
}

#[test]
fn test_r004_churn_reason_required() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let lead = insert_account(&mut fx, &admin, "线索流失", AccountStatus::Lead).unwrap();
    let err = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &lead.id,
        AccountStatus::Churned,
        None,
    )
    .unwrap_err();
    assert!(err.message.contains("loss_reason"), "{}", err.message);

    let customer = insert_account(&mut fx, &admin, "成交流失", AccountStatus::Customer).unwrap();
    let err = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &customer.id,
        AccountStatus::Churned,
        None,
    )
    .unwrap_err();
    assert!(err.message.contains("churn_reason"), "{}", err.message);
}

#[test]
fn test_r004_merged_immutable() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let merged = insert_account(&mut fx, &admin, "已合并客户", AccountStatus::Merged).unwrap();
    for to in [
        AccountStatus::Active,
        AccountStatus::Lead,
        AccountStatus::Churned,
    ] {
        let err = store::transition_account(
            &mut fx.db,
            &admin,
            &fx.now.clone(),
            &merged.id,
            to,
            Some("尝试迁移".into()),
        )
        .unwrap_err();
        assert!(err.message.contains("merged"), "{}", err.message);
    }
}

#[test]
fn test_r004_dormant_wake_and_archive() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let dormant = insert_account(&mut fx, &admin, "沉睡客户", AccountStatus::Dormant).unwrap();
    let err = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &dormant.id,
        AccountStatus::Active,
        None,
    )
    .unwrap_err();
    assert!(err.message.contains("reason"), "{}", err.message);
    let woken = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &dormant.id,
        AccountStatus::Active,
        Some("客户回访".into()),
    )
    .unwrap();
    assert_eq!(woken.status, AccountStatus::Active);

    let old = insert_account(&mut fx, &admin, "一年无活动", AccountStatus::Dormant).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET last_activity_at=?2 WHERE id=?1",
            params![old.id.as_str(), "2025-01-01T00:00:00Z"],
        )
        .unwrap();
    let archived = store::archive_stale_accounts(&mut fx.db, &admin, &fx.now.clone()).unwrap();
    assert!(archived >= 1);
    let archived_at: Option<String> = fx
        .db
        .conn()
        .query_row(
            "SELECT archived_at FROM account WHERE id=?1",
            [old.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(archived_at.is_some());
}

#[test]
fn test_r004_churned_revive_requires_task() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let churned = insert_account(&mut fx, &admin, "流失待复活", AccountStatus::Churned).unwrap();
    let err = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &churned.id,
        AccountStatus::Active,
        Some("客户回心转意".into()),
    )
    .unwrap_err();
    assert!(err.message.contains("复活确认"), "{}", err.message);

    store::create_task(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        "客户复活确认",
        "2026-06-05T18:00:00Z",
        None,
        &admin.user_id,
        RelatedType::Account,
        &churned.id,
        Some("revive-test"),
    )
    .unwrap();
    let revived = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &churned.id,
        AccountStatus::Active,
        Some("客户回心转意".into()),
    )
    .unwrap();
    assert_eq!(revived.status, AccountStatus::Active);
}
