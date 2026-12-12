use crm_core::import;
use crm_core::models::*;
use crm_core::store::{self, CreateAccountOutcome};
use crm_core::testkit::*;
use serde_json::json;

#[test]
fn test_r009_dedupe_candidates_max10() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    for i in 0..12 {
        let account = insert_account(&mut fx, &admin, &format!("测试客户AA{i}"), AccountStatus::Active).unwrap();
        fx.db
            .conn()
            .execute("UPDATE account SET phone='13800000000' WHERE id=?1", [account.id.as_str()])
            .unwrap();
    }
    let out = store::create_account(
        &mut fx.db,
        &admin,
        &now,
        NewAccount { name: "测试客户AA".into(), phone: Some("13800000000".into()), ..Default::default() },
    )
    .unwrap();
    let CreateAccountOutcome::Duplicates(candidates) = out else { panic!("应进入疑似重复队列") };
    assert_eq!(candidates.len(), 10, "候选最多 10 条");
    let mut sorted = candidates.clone();
    sorted.sort_by(|a, b| b.score.cmp(&a.score));
    assert_eq!(candidates, sorted, "候选按命中键数降序");
    assert!(candidates.iter().all(|c| c.gate().contains("phone")) || candidates.iter().all(|c| !c.hit_keys.is_empty()));
}

trait Gate {
    fn gate(&self) -> String;
}
impl Gate for DuplicateCandidate {
    fn gate(&self) -> String {
        self.hit_keys.join(",")
    }
}

#[test]
fn test_r009_merge_and_undo() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let target = insert_account(&mut fx, &admin, "合并目标客户", AccountStatus::Active).unwrap();
    let source = insert_account(&mut fx, &admin, "合并源客户", AccountStatus::Active).unwrap();
    let contact = add_contact(&mut fx, &source.id, "源联系人", false).unwrap();

    let outcome = store::merge_accounts(&mut fx.db, &admin, &now, &target.id, &[source.id.clone()], None).unwrap();
    let (status, merged_into): (String, Option<String>) =
        fx.db.conn().query_row("SELECT status, merged_into_id FROM account WHERE id=?1", [source.id.as_str()], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(status, "merged");
    assert_eq!(merged_into.as_deref(), Some(target.id.as_str()));
    let contact_owner: String = fx.db.conn().query_row("SELECT account_id FROM contact WHERE id=?1", [contact.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(contact_owner, target.id.as_str(), "引用重指向目标");
    let merge_rows: i64 = fx.db.conn().query_row("SELECT COUNT(*) FROM merge_log WHERE id=?1", [outcome.merge_id.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(merge_rows, 1);

    let later = crm_core::foundation::iso(crm_core::foundation::parse_iso(&fx.now).unwrap() + chrono::Duration::days(1));
    store::undo_merge(&mut fx.db, &admin, &later, &outcome.merge_id).unwrap();
    let status_after: String = fx.db.conn().query_row("SELECT status FROM account WHERE id=?1", [source.id.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(status_after, "active");
    let contact_back: String = fx.db.conn().query_row("SELECT account_id FROM contact WHERE id=?1", [contact.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(contact_back, source.id.as_str(), "撤销合并后引用回指");

    // 超期撤销被拒
    let target2 = insert_account(&mut fx, &admin, "合并目标二", AccountStatus::Active).unwrap();
    let source2 = insert_account(&mut fx, &admin, "合并源二", AccountStatus::Active).unwrap();
    let outcome2 = store::merge_accounts(&mut fx.db, &admin, &now, &target2.id, &[source2.id.clone()], None).unwrap();
    let too_late = crm_core::foundation::iso(crm_core::foundation::parse_iso(&fx.now).unwrap() + chrono::Duration::days(8));
    let err = store::undo_merge(&mut fx.db, &admin, &too_late, &outcome2.merge_id).unwrap_err();
    assert!(err.message.contains("7 天"), "{}", err.message);
}

#[test]
fn test_r009_override_requires_reason() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let rep = fx.rep.clone();
    insert_account(&mut fx, &admin, "Acme 科技", AccountStatus::Active).unwrap();
    let dup = store::create_account(
        &mut fx.db,
        &rep,
        &now,
        NewAccount { name: "Acme 科技".into(), ..Default::default() },
    )
    .unwrap();
    let CreateAccountOutcome::Duplicates(candidates) = dup else { panic!("应命中重复") };
    assert!(!candidates.is_empty());
    assert!(candidates[0].hit_keys.contains(&"norm_name".to_string()));

    let err = store::create_account(
        &mut fx.db,
        &rep,
        &now,
        NewAccount { name: "Acme 科技".into(), override_reason: Some("强行新建".into()), ..Default::default() },
    )
    .unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied, "仅 admin 可 override");

    let created = store::create_account(
        &mut fx.db,
        &admin,
        &now,
        NewAccount { name: "Acme 科技".into(), override_reason: Some("历史遗留，确认新建".into()), ..Default::default() },
    )
    .unwrap();
    assert!(matches!(created, CreateAccountOutcome::Created(_)));
}

#[test]
fn test_r009_import_update_mode() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let existing = insert_account(&mut fx, &admin, "导入更新客户", AccountStatus::Active).unwrap();
    fx.db.conn().execute("UPDATE account SET phone='13800000001' WHERE id=?1", [existing.id.as_str()]).unwrap();
    let csv = "name,phone\n导入更新客户,13900000002\n";
    let mapping = json!({"columns": {"name": "name", "phone": "phone"}});
    let preview = import::preview_import(
        &mut fx.db,
        &admin,
        &now,
        "accounts.csv",
        &import::import_file_hash(csv.as_bytes()),
        "account",
        csv.as_bytes(),
        &mapping,
        DupStrategy::Update,
    )
    .unwrap();
    assert_eq!(preview.total_rows, 1);
    assert_eq!(preview.ok_rows, 1);
    assert_eq!(preview.error_rows, 0);
    let before: i64 = fx.db.conn().query_row("SELECT COUNT(*) FROM account WHERE deleted_at IS NULL", [], |r| r.get(0)).unwrap();

    let result = import::commit_import(&mut fx.db, &admin, &now, &preview.batch_id, csv.as_bytes()).unwrap();
    assert_eq!(result["updated"], 1);
    let after: i64 = fx.db.conn().query_row("SELECT COUNT(*) FROM account WHERE deleted_at IS NULL", [], |r| r.get(0)).unwrap();
    assert_eq!(before, after, "update 模式不得新建");
    let phone: String = fx.db.conn().query_row("SELECT phone FROM account WHERE id=?1", [existing.id.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(phone, "13900000002");
    let status: String = fx.db.conn().query_row("SELECT status FROM account WHERE id=?1", [existing.id.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(status, "active", "update 不覆盖 status/owner");
}
