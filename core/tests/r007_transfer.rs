use crm_core::models::*;
use crm_core::store;
use crm_core::testkit::*;

#[test]
fn test_r007_same_team_transfer() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let rep = fx.rep.clone();
    let manager = fx.manager.clone();
    let account = insert_account(&mut fx, &rep, "同团队转交客户", AccountStatus::Active).unwrap();
    let transferred =
        store::transfer_account(&mut fx.db, &rep, &now, &account.id, &manager.user_id, false)
            .unwrap();
    assert_eq!(transferred.owner_id, manager.user_id);
    assert_eq!(transferred.team_id, manager.team_id);
}

#[test]
fn test_r007_cross_team_rep_rejected() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let rep = fx.rep.clone();
    let rep_b = fx.rep_b.clone();
    let account = insert_account(&mut fx, &rep, "跨团队转交客户", AccountStatus::Active).unwrap();
    let err = store::transfer_account(&mut fx.db, &rep, &now, &account.id, &rep_b.user_id, false)
        .unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);
    assert!(err.message.contains("跨团队"), "{}", err.message);
}

#[test]
fn test_r007_manager_team_tree_transfer() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let rep = fx.rep.clone();
    let rep_b = fx.rep_b.clone();
    let mut manager = fx.manager.clone();
    manager.team_id = fx.team_root.clone();
    manager.team_path = "/root/".into();
    let account = insert_account(&mut fx, &rep, "树内转交客户", AccountStatus::Active).unwrap();
    let transferred = store::transfer_account(
        &mut fx.db,
        &manager,
        &now,
        &account.id,
        &rep_b.user_id,
        false,
    )
    .unwrap();
    assert_eq!(transferred.owner_id, rep_b.user_id);
    assert_eq!(transferred.team_id, fx.team_b);
}

#[test]
fn test_r007_cross_team_director_allowed() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let rep = fx.rep.clone();
    let rep_b = fx.rep_b.clone();
    let director = fx.director.clone();
    let account = insert_account(&mut fx, &rep, "总监转交客户", AccountStatus::Active).unwrap();
    let transferred = store::transfer_account(
        &mut fx.db,
        &director,
        &now,
        &account.id,
        &rep_b.user_id,
        false,
    )
    .unwrap();
    assert_eq!(transferred.owner_id, rep_b.user_id);
}

#[test]
fn test_r007_transfer_updates_owner_team_audit() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let rep = fx.rep.clone();
    let manager = fx.manager.clone();
    let account = insert_account(&mut fx, &rep, "转交审计客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S1).unwrap();
    store::transfer_account(&mut fx.db, &rep, &now, &account.id, &manager.user_id, true).unwrap();

    let (owner, team): (String, String) = fx
        .db
        .conn()
        .query_row(
            "SELECT owner_id, team_id FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(owner, manager.user_id.as_str());
    assert_eq!(team, manager.team_id.as_str());
    let opp_owner: String = fx
        .db
        .conn()
        .query_row(
            "SELECT owner_id FROM opportunity WHERE id=?1",
            [opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(opp_owner, manager.user_id.as_str(), "连带转交商机");

    let audit: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND action='update' AND field_changes LIKE '%owner_id%'", [account.id.as_str()], |r| r.get(0))
        .unwrap();
    assert!(audit >= 1);
}
