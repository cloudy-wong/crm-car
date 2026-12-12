use crm_core::foundation::Id;
use crm_core::models::*;
use crm_core::store;
use crm_core::sync;
use crm_core::testkit::*;
use serde_json::{json, Map, Value};

fn fields(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

fn push_change(entity: &str, entity_id: &Id, base_version: i64, base_fields: Map<String, Value>, new_fields: Map<String, Value>) -> PushChange {
    PushChange {
        change_id: Id::new(),
        entity: entity.into(),
        entity_id: entity_id.clone(),
        op: ChangeOp::Upsert,
        base_row_version: Some(base_version),
        fields: new_fields,
        base_fields,
        deleted_at: None,
    }
}

#[test]
fn test_sync_push_pull_idempotent_and_merge() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let account = match store::create_account(&mut fx.db, &rep, &now, NewAccount { name: "同步客户".into(), phone: Some("13800000001".into()), ..Default::default() }).unwrap() {
        store::CreateAccountOutcome::Created(a) => a,
        _ => panic!(),
    };

    let base = fields(&[("name", json!("同步客户")), ("phone", json!("13800000001"))]);
    let change = push_change("account", &account.id, account.row_version, base.clone(), fields(&[("name", json!("同步客户-改名"))]));
    let results = sync::push(&mut fx.db, &rep, &now, &[change.clone()]).unwrap();
    assert_eq!(results[0].status, PushStatus::Applied);
    assert_eq!(results[0].row_version, account.row_version + 1);

    let again = sync::push(&mut fx.db, &rep, &now, &[change]).unwrap();
    assert_eq!(again[0].status, PushStatus::Applied, "重复 change_id 返回上次结果");
    assert_eq!(again[0].row_version, results[0].row_version, "幂等，不重复递增");
    let rv: i64 = fx.db.conn().query_row("SELECT row_version FROM account WHERE id=?1", [account.id.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(rv, account.row_version + 1);

    // 另一台设备做不相交字段更新：base 仍是旧版本 → merged
    let mut other = fx.rep_b.clone();
    other.scope = Scope::All;
    let merge = push_change("account", &account.id, account.row_version, base, fields(&[("phone", json!("13900000002"))]));
    let merged = sync::push(&mut fx.db, &admin, &now, &[merge]).unwrap();
    assert_eq!(merged[0].status, PushStatus::Merged, "{merged:?}");
    let (name, phone): (String, String) = fx.db.conn().query_row("SELECT name, phone FROM account WHERE id=?1", [account.id.as_str()], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(name, "同步客户-改名");
    assert_eq!(phone, "13900000002");

    let page = sync::pull(&fx.db, &admin, 0, 500).unwrap();
    assert!(page.changes.iter().any(|c| c.entity == "account" && c.entity_id == account.id.as_str()));
    assert!(page.next_since >= 1);
}

#[test]
fn test_sync_field_conflict_and_resolution() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let account = match store::create_account(&mut fx.db, &rep, &now, NewAccount { name: "冲突客户".into(), ..Default::default() }).unwrap() {
        store::CreateAccountOutcome::Created(a) => a,
        _ => panic!(),
    };
    let base = fields(&[("name", json!("冲突客户"))]);
    let a = push_change("account", &account.id, account.row_version, base.clone(), fields(&[("name", json!("A 改名"))]));
    sync::push(&mut fx.db, &rep, &now, &[a]).unwrap();
    let b = push_change("account", &account.id, account.row_version, base, fields(&[("name", json!("B 改名"))]));
    let results = sync::push(&mut fx.db, &admin, &now, &[b]).unwrap();
    assert_eq!(results[0].status, PushStatus::Conflict);
    assert_eq!(results[0].conflict_fields, vec!["name".to_string()]);
    let name: String = fx.db.conn().query_row("SELECT name FROM account WHERE id=?1", [account.id.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(name, "A 改名", "冲突未裁决前不改库");

    let conflicts = sync::open_conflicts(&fx.db, &admin).unwrap();
    assert_eq!(conflicts.len(), 1);
    let conflict_id = Id::from_str_checked(conflicts[0]["id"].as_str().unwrap()).unwrap();
    sync::resolve_conflict(&mut fx.db, &admin, &now, &conflict_id, "client", None).unwrap();
    let name: String = fx.db.conn().query_row("SELECT name FROM account WHERE id=?1", [account.id.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(name, "B 改名");
    let open: i64 = fx.db.conn().query_row("SELECT COUNT(*) FROM conflict WHERE status='open'", [], |r| r.get(0)).unwrap();
    assert_eq!(open, 0);
}

#[test]
fn test_sync_tombstone_and_masking() {
    let mut fx = fixture();
    let mut rep = fx.rep.clone();
    let director = fx.director.clone();
    let now = fx.now.clone();
    let mut rep_pull = rep.clone();
    rep_pull.device_id = "dev-rep-pull".into();
    rep.device_id = "dev-rep-create".into();
    let account = match store::create_account(&mut fx.db, &rep, &now, NewAccount { name: "墓碑客户".into(), tax_no: Some("91310000123456789X".into()), internal_note: Some("内部备注".into()), ..Default::default() }).unwrap() {
        store::CreateAccountOutcome::Created(a) => a,
        _ => panic!(),
    };
    let rep_page = sync::pull(&fx.db, &rep_pull, 0, 500).unwrap();
    let change = rep_page.changes.iter().find(|c| c.entity_id == account.id.as_str()).unwrap();
    assert_eq!(change.fields["tax_no"], "********789X");
    assert!(change.fields.get("internal_note").is_none(), "rep 的下发包不含内部备注");

    let admin_page = sync::pull(&fx.db, &director, 0, 500).unwrap();
    let admin_change = admin_page.changes.iter().find(|c| c.entity_id == account.id.as_str()).unwrap();
    assert_eq!(admin_change.fields["internal_note"], "内部备注");

    let delete = PushChange {
        change_id: Id::new(),
        entity: "account".into(),
        entity_id: account.id.clone(),
        op: ChangeOp::Delete,
        base_row_version: Some(account.row_version),
        fields: Map::new(),
        base_fields: Map::new(),
        deleted_at: Some(now.clone()),
    };
    sync::push(&mut fx.db, &director, &now, &[delete]).unwrap();
    let deleted_at: Option<String> = fx.db.conn().query_row("SELECT deleted_at FROM account WHERE id=?1", [account.id.as_str()], |r| r.get(0)).unwrap();
    assert!(deleted_at.is_some(), "墓碑删除只置 deleted_at");
    let rows: i64 = fx.db.conn().query_row("SELECT COUNT(*) FROM account WHERE id=?1", [account.id.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(rows, 1);
    let tomb: i64 = fx.db.conn().query_row("SELECT COUNT(*) FROM change_log WHERE op='delete' AND entity_id=?1", [account.id.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(tomb, 1);
}
