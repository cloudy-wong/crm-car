use crm_core::models::*;
use crm_core::store::{self, NewContract};
use crm_core::testkit::*;
use crm_core::Currency;

fn new_contract(fx: &mut Fixture, actor: &Actor, account: &crm_core::Id, amount: i64) -> Contract {
    let now = fx.now.clone();
    store::create_contract(
        &mut fx.db,
        actor,
        &now,
        NewContract {
            contract_no: None,
            title: "测试合同".into(),
            account_id: account.clone(),
            opportunity_id: None,
            amount_cents: amount,
            currency: Currency::CNY,
            sign_date: "2026-06-01".into(),
            start_date: Some("2026-06-01".into()),
            end_date: Some("2027-06-01".into()),
            payment_terms: Some("一次性".into()),
            lines: vec![ContractLineInput {
                product_id: None,
                item_name: "服务".into(),
                qty_milli: 1000,
                unit_price_cents: amount,
                discount_bp: 0,
            }],
        },
    )
    .unwrap()
}

#[test]
fn test_r006_skip_transition_rejected() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "合同跳级客户", AccountStatus::Active).unwrap();
    let contract = new_contract(&mut fx, &admin, &account.id, 10000);
    let err = store::transition_contract(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &contract.id,
        ContractStatus::Performing,
        None,
    )
    .unwrap_err();
    assert!(err.message.contains("非法"), "{}", err.message);

    store::transition_contract(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &contract.id,
        ContractStatus::PendingApproval,
        None,
    )
    .unwrap();
    let err = store::transition_contract(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &contract.id,
        ContractStatus::Performing,
        None,
    )
    .unwrap_err();
    assert!(err.message.contains("非法"), "{}", err.message);
}

#[test]
fn test_r006_contract_lifecycle() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let account =
        insert_account(&mut fx, &admin, "合同生命周期客户", AccountStatus::Active).unwrap();
    let contract = new_contract(&mut fx, &admin, &account.id, 10000);
    for to in [
        ContractStatus::PendingApproval,
        ContractStatus::Effective,
        ContractStatus::Performing,
    ] {
        let c =
            store::transition_contract(&mut fx.db, &admin, &fx.now.clone(), &contract.id, to, None)
                .unwrap();
        assert_eq!(c.status, to);
    }
    let account_after = store::get_account(fx.db.conn(), &account.id).unwrap();
    assert_eq!(
        account_after.status,
        AccountStatus::Customer,
        "BR-05 effective 后自动转客户"
    );
}

#[test]
fn test_r006_terminal_immutable() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "合同终态客户", AccountStatus::Active).unwrap();
    let contract = new_contract(&mut fx, &admin, &account.id, 10000);
    for to in [
        ContractStatus::PendingApproval,
        ContractStatus::Effective,
        ContractStatus::Performing,
        ContractStatus::Completed,
    ] {
        store::transition_contract(&mut fx.db, &admin, &fx.now.clone(), &contract.id, to, None)
            .unwrap();
    }
    for to in [
        ContractStatus::Draft,
        ContractStatus::Effective,
        ContractStatus::Terminated,
    ] {
        let err = store::transition_contract(
            &mut fx.db,
            &admin,
            &fx.now.clone(),
            &contract.id,
            to,
            Some("尝试".into()),
        )
        .unwrap_err();
        assert!(err.message.contains("非法"), "{}", err.message);
    }

    let contract2 = new_contract(&mut fx, &admin, &account.id, 20000);
    store::transition_contract(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &contract2.id,
        ContractStatus::PendingApproval,
        None,
    )
    .unwrap();
    store::transition_contract(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &contract2.id,
        ContractStatus::Effective,
        None,
    )
    .unwrap();
    store::transition_contract(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &contract2.id,
        ContractStatus::Terminated,
        Some("客户解约".into()),
    )
    .unwrap();
    let err = store::transition_contract(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &contract2.id,
        ContractStatus::Effective,
        None,
    )
    .unwrap_err();
    assert!(err.message.contains("非法"), "{}", err.message);
}

#[test]
fn test_r006_terminate_reason_and_origin() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "合同终止客户", AccountStatus::Active).unwrap();
    let contract = new_contract(&mut fx, &admin, &account.id, 10000);
    store::transition_contract(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &contract.id,
        ContractStatus::PendingApproval,
        None,
    )
    .unwrap();
    store::transition_contract(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &contract.id,
        ContractStatus::Effective,
        None,
    )
    .unwrap();
    let no_reason = store::transition_contract(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &contract.id,
        ContractStatus::Terminated,
        None,
    )
    .unwrap_err();
    assert!(
        no_reason.message.contains("terminate_reason"),
        "{}",
        no_reason.message
    );
    let ok = store::transition_contract(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &contract.id,
        ContractStatus::Terminated,
        Some("项目取消".into()),
    )
    .unwrap();
    assert_eq!(ok.status, ContractStatus::Terminated);
}
