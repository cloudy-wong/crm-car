use crm_core::models::*;
use crm_core::store::{self, OpportunityTransition};
use crm_core::testkit::*;
use rusqlite::params;

fn transition(
    fx: &mut Fixture,
    actor: &Actor,
    opp: &crm_core::Id,
    to: OppStage,
    reason: Option<&str>,
    wl: Option<&str>,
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
            win_loss_reason: wl.map(|s| s.to_string()),
            waiver_amount: false,
        },
    )
}

#[test]
fn test_r005_s2_win_requires_amount() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &rep, "S2金额客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S2).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET amount_cents=0 WHERE id=?1",
            [opp.as_str()],
        )
        .unwrap();
    let err = transition(&mut fx, &rep, &opp, OppStage::W, Some("推进"), None).unwrap_err();
    assert!(err.message.contains("amount"), "{}", err.message);
}

#[test]
fn test_r005_win_requires_expected_close() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &rep, "S3日期客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S3).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET expected_close_date=NULL WHERE id=?1",
            [opp.as_str()],
        )
        .unwrap();
    let err = transition(&mut fx, &rep, &opp, OppStage::W, Some("推进"), None).unwrap_err();
    assert!(
        err.message.contains("expected_close_date"),
        "{}",
        err.message
    );
}

#[test]
fn test_r005_lose_requires_reason() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &rep, "输单原因客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S1).unwrap();
    let err = transition(&mut fx, &rep, &opp, OppStage::L, Some("推进"), None).unwrap_err();
    assert!(err.message.contains("win_loss_reason"), "{}", err.message);
}

#[test]
fn test_r005_cross_level_back_requires_reason() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &rep, "跨级后退客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S3).unwrap();
    let err = transition(&mut fx, &rep, &opp, OppStage::S0, None, None).unwrap_err();
    assert!(err.message.contains("reason"), "{}", err.message);
    let ok = transition(
        &mut fx,
        &rep,
        &opp,
        OppStage::S0,
        Some("客户重新评估"),
        None,
    )
    .unwrap();
    assert_eq!(ok.stage, OppStage::S0);
}

#[test]
fn test_r005_win_undo_admin_24h() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &rep, "赢单撤销客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S2).unwrap();
    transition(&mut fx, &rep, &opp, OppStage::W, Some("赢单"), None).unwrap();

    let rep_err =
        store::undo_win(&mut fx.db, &rep, &fx.now.clone(), &opp, Some("撤销".into())).unwrap_err();
    assert_eq!(rep_err.code, crm_core::ErrorCode::Denied);

    let later = crm_core::foundation::iso(
        crm_core::foundation::parse_iso(&fx.now).unwrap() + chrono::Duration::hours(25),
    );
    let late_err =
        store::undo_win(&mut fx.db, &admin, &later, &opp, Some("撤销".into())).unwrap_err();
    assert!(late_err.message.contains("24"), "{}", late_err.message);

    let earlier = crm_core::foundation::iso(
        crm_core::foundation::parse_iso(&fx.now).unwrap() + chrono::Duration::hours(2),
    );
    let undone = store::undo_win(
        &mut fx.db,
        &admin,
        &earlier,
        &opp,
        Some("客户要求重新谈判".into()),
    )
    .unwrap();
    assert_eq!(undone.stage, OppStage::S3);
    let audit: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND action='update' AND reason LIKE '%重新谈判%'", [opp.as_str()], |r| r.get(0))
        .unwrap();
    assert_eq!(audit, 1);
}

#[test]
fn test_r005_stage_history_and_back_reset() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &rep, "阶段历史客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S2).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET actual_close_date='2026-06-01' WHERE id=?1",
            [opp.as_str()],
        )
        .unwrap();
    let before: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM stage_history WHERE opportunity_id=?1",
            [opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();

    let err = transition(&mut fx, &rep, &opp, OppStage::S1, None, None).unwrap_err();
    assert!(err.message.contains("reason"), "{}", err.message);

    let err2 = transition(&mut fx, &rep, &opp, OppStage::S1, Some("客户推迟"), None).unwrap_err();
    assert!(
        err2.message.contains("actual_close_date"),
        "{}",
        err2.message
    );
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET actual_close_date=NULL WHERE id=?1",
            [opp.as_str()],
        )
        .unwrap();

    let back = transition(&mut fx, &rep, &opp, OppStage::S1, Some("客户推迟"), None).unwrap();
    assert!(
        back.actual_close_date.is_none(),
        "后退必须清空 actual_close_date"
    );
    let after: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM stage_history WHERE opportunity_id=?1",
            [opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(after, before + 1, "每次迁移写 E04");

    let from_stage: Option<String> = fx.db.conn().query_row("SELECT from_stage FROM stage_history WHERE opportunity_id=?1 ORDER BY changed_at DESC LIMIT 1", [opp.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(from_stage.as_deref(), Some("S2"));
    let _ = params![];
}
