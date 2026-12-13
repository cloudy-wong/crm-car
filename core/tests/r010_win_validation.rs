use crm_core::models::*;
use crm_core::store::{self, OpportunityTransition};
use crm_core::testkit::*;

fn go(
    fx: &mut Fixture,
    actor: &Actor,
    opp: &crm_core::Id,
    to: OppStage,
    reason: Option<&str>,
    waiver: bool,
) -> crm_core::foundation::Result<Opportunity> {
    let now = fx.now.clone();
    store::transition_opportunity(
        &mut fx.db,
        actor,
        &now,
        opp,
        OpportunityTransition {
            to,
            reason: reason.map(|s| s.to_string()),
            win_loss_reason: None,
            waiver_amount: waiver,
        },
    )
}

#[test]
fn test_r010_win_amount_zero_blocked() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "赢单金额客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S2).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET amount_cents=0 WHERE id=?1",
            [opp.as_str()],
        )
        .unwrap();
    let err = go(&mut fx, &admin, &opp, OppStage::W, Some("赢单"), false).unwrap_err();
    assert!(err.message.contains("amount>0"), "{}", err.message);
}

#[test]
fn test_r010_win_expected_close_required() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "赢单日期客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S3).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET expected_close_date=NULL WHERE id=?1",
            [opp.as_str()],
        )
        .unwrap();
    let err = go(&mut fx, &admin, &opp, OppStage::W, Some("赢单"), false).unwrap_err();
    assert!(
        err.message.contains("expected_close_date"),
        "{}",
        err.message
    );
}

#[test]
fn test_r010_win_success_effects() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &rep, "赢单成功客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S2).unwrap();
    let epoch_before = store::cache_epoch(fx.db.conn(), "metrics").unwrap();
    let won = go(&mut fx, &rep, &opp, OppStage::W, Some("客户签约"), false).unwrap();
    assert_eq!(won.stage, OppStage::W);
    assert_eq!(won.actual_close_date.as_deref(), Some("2026-06-01"));
    let history: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM stage_history WHERE opportunity_id=?1 AND to_stage='W'",
            [opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(history, 1);
    let epoch_after = store::cache_epoch(fx.db.conn(), "metrics").unwrap();
    assert!(epoch_after > epoch_before, "M11/M-xx 缓存应失效重算");
}

#[test]
fn test_r010_admin_waiver() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &admin, "豁免赢单客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S2).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET amount_cents=0 WHERE id=?1",
            [opp.as_str()],
        )
        .unwrap();

    let no_reason = go(&mut fx, &admin, &opp, OppStage::W, None, true).unwrap_err();
    assert!(
        no_reason.message.contains("reason"),
        "{}",
        no_reason.message
    );

    let rep_err = go(&mut fx, &rep, &opp, OppStage::W, Some("我豁免"), true).unwrap_err();
    assert_eq!(rep_err.code, crm_core::ErrorCode::Denied);

    let won = go(
        &mut fx,
        &admin,
        &opp,
        OppStage::W,
        Some("战略客户，金额待补"),
        true,
    )
    .unwrap();
    assert_eq!(won.stage, OppStage::W);
    let reason: String = fx
        .db
        .conn()
        .query_row("SELECT reason FROM audit_log WHERE entity_id=?1 AND action='update' ORDER BY at DESC LIMIT 1", [opp.as_str()], |r| r.get(0))
        .unwrap();
    assert!(reason.contains("战略客户"));
}

#[test]
fn test_r010_missing_reason_default() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &rep, "原因缺失客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S2).unwrap();
    let won = go(&mut fx, &rep, &opp, OppStage::W, None, false).unwrap();
    assert_eq!(
        won.win_loss_reason.as_deref(),
        Some("未填写"),
        "原因未填不阻断，置「未填写」"
    );
}
