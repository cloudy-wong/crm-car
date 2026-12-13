use crm_core::models::*;
use crm_core::store;
use crm_core::store::CreateAccountOutcome;
use crm_core::testkit::*;
use rusqlite::params;

fn create(
    fx: &mut Fixture,
    actor: &Actor,
    name: &str,
    parent: Option<&str>,
) -> crm_core::foundation::Id {
    let out = store::create_account(
        &mut fx.db,
        actor,
        &fx.now.clone(),
        NewAccount {
            name: name.to_string(),
            parent_id: parent.map(|p| crm_core::Id::from_str_checked(p).unwrap()),
            ..Default::default()
        },
    )
    .unwrap();
    match out {
        CreateAccountOutcome::Created(a) => a.id,
        CreateAccountOutcome::Duplicates(c) => panic!("意外重复：{c:?}"),
    }
}

#[test]
fn test_r003_hierarchy_depth_five() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let mut parent: Option<String> = None;
    for level in 1..=5 {
        let id = create(
            &mut fx,
            &admin,
            &format!("层级客户{level}"),
            parent.as_deref(),
        );
        parent = Some(id.as_str().to_string());
    }
    let err = store::create_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        NewAccount {
            name: "第六层客户".into(),
            parent_id: Some(crm_core::Id::from_str_checked(parent.as_deref().unwrap()).unwrap()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(
        err.message.contains("层级"),
        "应提示深度≤5：{}",
        err.message
    );
    assert!(err.message.contains("5"));
}

#[test]
fn test_r003_hierarchy_cycle_rejected() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let a = create(&mut fx, &admin, "环测A", None);
    let b = create(&mut fx, &admin, "环测B", Some(a.as_str()));
    let c = create(&mut fx, &admin, "环测C", Some(b.as_str()));
    let err = store::update_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &a,
        AccountPatch {
            parent_id: Some(c.clone()),
            ..Default::default()
        },
        None,
    )
    .unwrap_err();
    assert!(err.message.contains("环"), "应提示禁止环：{}", err.message);
}

#[test]
fn test_r003_delete_blocked_by_open_opportunity() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &rep, "有商机客户", AccountStatus::Active).unwrap();
    let _opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S1).unwrap();
    let admin = fx.admin.clone();
    let err = store::delete_account(&mut fx.db, &admin, &fx.now.clone(), &account.id).unwrap_err();
    assert!(err.message.contains("未终结商机"), "{}", err.message);
    let still: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM account WHERE id=?1 AND deleted_at IS NULL",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(still, 1);
}

#[test]
fn test_r003_soft_delete_tombstone() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &rep, "待删客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S1).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET stage='W', actual_close_date='2026-06-01' WHERE id=?1",
            [opp.as_str()],
        )
        .unwrap();
    let contact = add_contact(&mut fx, &account.id, "联系人甲", true).unwrap();
    let admin = fx.admin.clone();
    store::delete_account(&mut fx.db, &admin, &fx.now.clone(), &account.id).unwrap();

    let deleted: Option<String> = fx
        .db
        .conn()
        .query_row(
            "SELECT deleted_at FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(deleted.is_some(), "只写墓碑，不物理删除");
    let rows: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rows, 1);
    let tomb: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM change_log WHERE entity='account' AND entity_id=?1 AND op='delete'", [account.id.as_str()], |r| r.get(0))
        .unwrap();
    assert_eq!(tomb, 1);
    let contact_deleted: Option<String> = fx
        .db
        .conn()
        .query_row(
            "SELECT deleted_at FROM contact WHERE id=?1",
            [contact.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(contact_deleted.is_some(), "引用联系人一并软删");
    let opp_guard: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM opportunity WHERE id=?1",
            [opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(opp_guard, 1, "被引用商机仍保留（引用保护）");
    let _ = params![];
}
