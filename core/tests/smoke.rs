use crm_core::models::*;
use crm_core::store;
use crm_core::testkit::*;

#[test]
fn smoke_fixture_migrate_and_read() {
    let mut fx = fixture();
    assert_eq!(fx.db.user_version().unwrap(), 4);
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &rep, "冒烟客户", AccountStatus::Active).unwrap();
    let loaded = store::get_account(fx.db.conn(), &account.id).unwrap();
    assert_eq!(loaded.name, "冒烟客户");
    assert_eq!(loaded.owner_id, fx.rep.user_id);

    let audits: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM audit_log", [], |r| r.get(0))
        .unwrap();
    assert!(audits >= 1);
}
