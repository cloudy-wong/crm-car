use crm_core::models::*;
use crm_core::store::{self, NewCustomField};
use crm_core::testkit::*;
use crm_core::Currency;
use rusqlite::params;

#[test]
fn test_r015_owner_must_be_active() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let disabled = fx.rep.clone();
    fx.db
        .conn()
        .execute(
            "UPDATE user SET status='disabled' WHERE id=?1",
            [disabled.user_id.as_str()],
        )
        .unwrap();
    let err = store::create_account(
        &mut fx.db,
        &admin,
        &now,
        NewAccount {
            name: "停用负责人客户".into(),
            owner_id: Some(disabled.user_id.clone()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(err.message.contains("active"), "{}", err.message);
}

#[test]
fn test_r015_single_primary_contact() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "主联系人客户", AccountStatus::Active).unwrap();
    add_contact(&mut fx, &account.id, "主联系人甲", true).unwrap();
    let err = add_contact(&mut fx, &account.id, "主联系人乙", true).unwrap_err();
    assert!(
        err.to_string().contains("UNIQUE") || err.to_string().contains("constraint"),
        "{}",
        err
    );
    add_contact(&mut fx, &account.id, "普通联系人", false).unwrap();
}

#[test]
fn test_r015_activity_account_consistency() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let a = insert_account(&mut fx, &admin, "活动客户A", AccountStatus::Active).unwrap();
    let b = insert_account(&mut fx, &admin, "活动客户B", AccountStatus::Active).unwrap();
    let contact_a = add_contact(&mut fx, &a.id, "A联系人", false).unwrap();

    let err = store::create_activity(
        &mut fx.db,
        &admin,
        &now,
        ActivityType::Phone,
        "打错客户",
        &b.id,
        Some(&contact_a),
        None,
        None,
        &now,
        "内容",
        ActivityResult::Valid,
    )
    .unwrap_err();
    assert!(err.message.contains("同一客户"), "{}", err.message);

    let missing = crm_core::Id::new();
    let err = store::create_activity(
        &mut fx.db,
        &admin,
        &now,
        ActivityType::Phone,
        "客户不存在",
        &missing,
        None,
        None,
        None,
        &now,
        "内容",
        ActivityResult::Valid,
    )
    .unwrap_err();
    assert!(err.message.contains("不存在"), "{}", err.message);
}

#[test]
fn test_r015_opportunity_amount_rules() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &rep, "金额规则客户", AccountStatus::Active).unwrap();
    let err = store::create_opportunity(
        &mut fx.db,
        &rep,
        &now,
        NewOpportunity {
            name: "负金额商机".into(),
            account_id: account.id.clone(),
            amount_cents: -1,
            currency: Currency::CNY,
            probability: None,
            expected_close_date: Some("2026-07-01".into()),
            owner_id: None,
            competitor: None,
            source: None,
        },
    )
    .unwrap_err();
    assert!(err.message.contains("不得为负"), "{}", err.message);
}

#[test]
fn test_r015_sign_date_limit() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "签约日期客户", AccountStatus::Active).unwrap();
    let err = store::create_contract(
        &mut fx.db,
        &admin,
        &now,
        store::NewContract {
            contract_no: None,
            title: "超期合同".into(),
            account_id: account.id,
            opportunity_id: None,
            amount_cents: 10000,
            currency: Currency::CNY,
            sign_date: "2028-01-01".into(),
            start_date: Some("2028-01-01".into()),
            end_date: Some("2029-01-01".into()),
            payment_terms: Some("一次性".into()),
            lines: vec![ContractLineInput {
                product_id: None,
                item_name: "服务".into(),
                qty_milli: 1000,
                unit_price_cents: 10000,
                discount_bp: 0,
            }],
        },
    )
    .unwrap_err();
    assert!(err.message.contains("sign_date"), "{}", err.message);
}

#[test]
fn test_r015_custom_value_column() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let text_def = store::define_custom_field(
        &mut fx.db,
        &admin,
        &now,
        NewCustomField {
            entity_type: "account".into(),
            field_key: "note_text".into(),
            label: "文本".into(),
            data_type: CustomDataType::Text,
            enum_options: None,
            required: false,
            max_len: Some(100),
            visible_roles: None,
            editable_roles: None,
            indexed: false,
        },
    )
    .unwrap();
    let account = insert_account(&mut fx, &admin, "自定义值客户", AccountStatus::Active).unwrap();
    store::set_custom_value(
        &mut fx.db,
        &admin,
        &now,
        &text_def.id,
        &account.id,
        serde_json::json!("hello"),
    )
    .unwrap();
    let (t, n, d, b): (Option<String>, Option<i64>, Option<String>, Option<i64>) = fx
        .db
        .conn()
        .query_row("SELECT value_text, value_num, value_date, value_bool FROM custom_field_value WHERE field_def_id=?1 AND entity_id=?2", params![text_def.id.as_str(), account.id.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap();
    assert_eq!(t.as_deref(), Some("hello"));
    assert!(
        n.is_none() && d.is_none() && b.is_none(),
        "只能写对应的 value_* 列"
    );

    let err = fx
        .db
        .conn()
        .execute(
            "INSERT INTO custom_field_value (id, field_def_id, entity_type, entity_id, value_text, value_num, created_at, created_by, updated_at, updated_by, row_version, origin_device_id) VALUES (?1,?2,'account',?3,'x',1,'2026-06-01','system','2026-06-01','system',1,'system')",
            params![crm_core::Id::new().as_str(), text_def.id.as_str(), account.id.as_str()],
        )
        .unwrap_err();
    assert!(
        err.to_string().contains("custom_field_value"),
        "DB 触发器应拒绝多列写入：{err}"
    );
}
