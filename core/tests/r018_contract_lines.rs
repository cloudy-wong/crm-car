use crm_core::models::*;
use crm_core::store::{self, NewContract};
use crm_core::testkit::*;
use crm_core::Currency;

fn line(unit_price_cents: i64) -> ContractLineInput {
    ContractLineInput { product_id: None, item_name: "服务".into(), qty_milli: 1000, unit_price_cents, discount_bp: 0 }
}

fn contract(fx: &mut Fixture, actor: &Actor, account: &crm_core::Id, opp: Option<&crm_core::Id>, amount: i64) -> Contract {
    let now = fx.now.clone();
    store::create_contract(
        &mut fx.db,
        actor,
        &now,
        NewContract {
            contract_no: None,
            title: "明细校验合同".into(),
            account_id: account.clone(),
            opportunity_id: opp.cloned(),
            amount_cents: amount,
            currency: Currency::CNY,
            sign_date: "2026-06-01".into(),
            start_date: Some("2026-06-01".into()),
            end_date: Some("2027-06-01".into()),
            payment_terms: Some("一次性".into()),
            lines: vec![line(amount)],
        },
    )
    .unwrap()
}

#[test]
fn test_r018_contract_single_opportunity() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "合同单商机客户", AccountStatus::Active).unwrap();
    let opp1 = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S1).unwrap();
    let opp2 = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S2).unwrap();
    let c = contract(&mut fx, &admin, &account.id, Some(&opp1), 10000);
    let err = store::link_contract_opportunity(&mut fx.db, &admin, &now, &c.id, Some(&opp2)).unwrap_err();
    assert!(err.message.contains("第 2 个商机"), "{}", err.message);
}

#[test]
fn test_r018_multiple_contracts_per_opp() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "多补充协议客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S2).unwrap();
    let c1 = contract(&mut fx, &admin, &account.id, Some(&opp), 10000);
    let c2 = contract(&mut fx, &admin, &account.id, Some(&opp), 5000);
    assert_ne!(c1.id, c2.id);
    let count: i64 = fx.db.conn().query_row("SELECT COUNT(*) FROM contract WHERE opportunity_id=?1", [opp.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(count, 2, "一个商机可挂多份合同（补充协议）");
}

#[test]
fn test_r018_line_sum_mismatch_blocked() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "明细差额客户", AccountStatus::Active).unwrap();
    let c = contract(&mut fx, &admin, &account.id, None, 10000);
    let err = store::replace_contract_lines(&mut fx.db, &admin, &now, &c.id, vec![line(20000)]).unwrap_err();
    assert!(err.message.contains("0.01"), "{}", err.message);
    let lines = store::list_contract_lines(fx.db.conn(), &c.id).unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].amount_cents, 10000, "阻断时不得落库");
}

#[test]
fn test_r018_line_sum_within_tolerance() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "明细校准客户", AccountStatus::Active).unwrap();
    let c = contract(&mut fx, &admin, &account.id, None, 10000);
    let calibrated = store::replace_contract_lines(&mut fx.db, &admin, &now, &c.id, vec![line(10001)]).unwrap();
    assert_eq!(calibrated.amount_cents, 10001, "差额 ≤0.01 允许并按明细合计校准");
}
