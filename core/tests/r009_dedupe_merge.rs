use crm_core::import;
use crm_core::models::*;
use crm_core::store::{self, CreateAccountOutcome};
use crm_core::testkit::*;
use rusqlite::params;
use serde_json::json;

#[test]
fn test_r009_dedupe_candidates_max10() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    for i in 0..12 {
        let account = insert_account(
            &mut fx,
            &admin,
            &format!("测试客户AA{i}"),
            AccountStatus::Active,
        )
        .unwrap();
        fx.db
            .conn()
            .execute(
                "UPDATE account SET phone='13800000000' WHERE id=?1",
                [account.id.as_str()],
            )
            .unwrap();
    }
    let out = store::create_account(
        &mut fx.db,
        &admin,
        &now,
        NewAccount {
            name: "测试客户AA".into(),
            phone: Some("13800000000".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let CreateAccountOutcome::Duplicates(candidates) = out else {
        panic!("应进入疑似重复队列")
    };
    assert_eq!(candidates.len(), 10, "候选最多 10 条");
    let mut sorted = candidates.clone();
    sorted.sort_by(|a, b| b.score.cmp(&a.score));
    assert_eq!(candidates, sorted, "候选按命中键数降序");
    assert!(
        candidates.iter().all(|c| c.gate().contains("phone"))
            || candidates.iter().all(|c| !c.hit_keys.is_empty())
    );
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

    let outcome = store::merge_accounts(
        &mut fx.db,
        &admin,
        &now,
        &target.id,
        &[source.id.clone()],
        None,
    )
    .unwrap();
    let (status, merged_into): (String, Option<String>) = fx
        .db
        .conn()
        .query_row(
            "SELECT status, merged_into_id FROM account WHERE id=?1",
            [source.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(status, "merged");
    assert_eq!(merged_into.as_deref(), Some(target.id.as_str()));
    let contact_owner: String = fx
        .db
        .conn()
        .query_row(
            "SELECT account_id FROM contact WHERE id=?1",
            [contact.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(contact_owner, target.id.as_str(), "引用重指向目标");
    let merge_rows: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM merge_log WHERE id=?1",
            [outcome.merge_id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(merge_rows, 1);

    let later = crm_core::foundation::iso(
        crm_core::foundation::parse_iso(&fx.now).unwrap() + chrono::Duration::days(1),
    );
    store::undo_merge(&mut fx.db, &admin, &later, &outcome.merge_id).unwrap();
    let status_after: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM account WHERE id=?1",
            [source.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status_after, "active");
    let contact_back: String = fx
        .db
        .conn()
        .query_row(
            "SELECT account_id FROM contact WHERE id=?1",
            [contact.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(contact_back, source.id.as_str(), "撤销合并后引用回指");

    // 超期撤销被拒
    let target2 = insert_account(&mut fx, &admin, "合并目标二", AccountStatus::Active).unwrap();
    let source2 = insert_account(&mut fx, &admin, "合并源二", AccountStatus::Active).unwrap();
    let outcome2 = store::merge_accounts(
        &mut fx.db,
        &admin,
        &now,
        &target2.id,
        &[source2.id.clone()],
        None,
    )
    .unwrap();
    let too_late = crm_core::foundation::iso(
        crm_core::foundation::parse_iso(&fx.now).unwrap() + chrono::Duration::days(8),
    );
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
        NewAccount {
            name: "Acme 科技".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let CreateAccountOutcome::Duplicates(candidates) = dup else {
        panic!("应命中重复")
    };
    assert!(!candidates.is_empty());
    assert!(candidates[0].hit_keys.contains(&"norm_name".to_string()));

    let err = store::create_account(
        &mut fx.db,
        &rep,
        &now,
        NewAccount {
            name: "Acme 科技".into(),
            override_reason: Some("强行新建".into()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(
        err.code,
        crm_core::ErrorCode::Denied,
        "仅 admin 可 override"
    );

    let created = store::create_account(
        &mut fx.db,
        &admin,
        &now,
        NewAccount {
            name: "Acme 科技".into(),
            override_reason: Some("历史遗留，确认新建".into()),
            ..Default::default()
        },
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
    fx.db
        .conn()
        .execute(
            "UPDATE account SET phone='13800000001' WHERE id=?1",
            [existing.id.as_str()],
        )
        .unwrap();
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
    let before: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM account WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();

    let result =
        import::commit_import(&mut fx.db, &admin, &now, &preview.batch_id, csv.as_bytes()).unwrap();
    assert_eq!(result["updated"], 1);
    let after: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM account WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(before, after, "update 模式不得新建");
    let phone: String = fx
        .db
        .conn()
        .query_row(
            "SELECT phone FROM account WHERE id=?1",
            [existing.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(phone, "13900000002");
    let status: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM account WHERE id=?1",
            [existing.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "active", "update 不覆盖 status/owner");
}

fn count_accounts(fx: &Fixture) -> i64 {
    fx.db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM account WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

fn dedupe_for(
    fx: &mut Fixture,
    name: &str,
    domain: Option<&str>,
    tax_no: Option<&str>,
    phone: Option<&str>,
) -> Vec<DuplicateCandidate> {
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let out = store::create_account(
        &mut fx.db,
        &admin,
        &now,
        NewAccount {
            name: name.into(),
            domain: domain.map(|s| s.to_string()),
            tax_no: tax_no.map(|s| s.to_string()),
            phone: phone.map(|s| s.to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    match out {
        CreateAccountOutcome::Duplicates(c) => c,
        CreateAccountOutcome::Created(_) => panic!("应命中疑似重复：{name}"),
    }
}

#[test]
fn test_br01_four_keys_and_empty_values() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let a = insert_account(&mut fx, &admin, "Acme 科技有限公司", AccountStatus::Active).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET domain='acme.com', tax_no='91310000MA1K123456', phone='13800001111' WHERE id=?1",
            [a.id.as_str()],
        )
        .unwrap();
    let b = insert_account(&mut fx, &admin, "Beta 公司", AccountStatus::Active).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET domain='beta.cn', tax_no='91310000MA1K654321', phone='13800002222' WHERE id=?1",
            [b.id.as_str()],
        )
        .unwrap();
    // 1) norm_name：大小写/空格归一后相等
    let by_name = dedupe_for(&mut fx, "ACME科技有限公司", None, None, None);
    assert_eq!(by_name[0].hit_keys, vec!["norm_name"], "norm_name 命中");

    // 2) domain 非空且相等
    let by_domain = dedupe_for(&mut fx, "Gamma 公司", Some("acme.com"), None, None);
    assert_eq!(by_domain[0].hit_keys, vec!["domain"], "domain 命中");

    // 3) tax_no 非空且相等
    let by_tax = dedupe_for(
        &mut fx,
        "Delta 公司",
        None,
        Some("91310000MA1K654321"),
        None,
    );
    assert_eq!(by_tax[0].hit_keys, vec!["tax_no"], "tax_no 命中");

    // 4) phone 相等且 name 相似度 ≥0.85（长度 10，仅 1 字符差异 → 0.9）
    let phone_holder =
        insert_account(&mut fx, &admin, "Acme科技甲", AccountStatus::Active).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET phone='13800003333' WHERE id=?1",
            [phone_holder.id.as_str()],
        )
        .unwrap();
    let before = count_accounts(&fx);
    // norm_name 不同（甲 vs 乙），仅靠 phone+相似度 6/7≈0.857 命中
    let by_phone = dedupe_for(&mut fx, "Acme科技乙", None, None, Some("13800003333"));
    assert_eq!(
        by_phone[0].hit_keys,
        vec!["phone+similarity"],
        "phone+相似度命中"
    );

    assert_eq!(count_accounts(&fx), before, "命中重复不得落库");

    // 反例：空 domain/tax_no/phone 不参与命中
    let now = fx.now.clone();
    let admin2 = fx.admin.clone();
    let created = store::create_account(
        &mut fx.db,
        &admin2,
        &now,
        NewAccount {
            name: "Zeta 公司".into(),
            domain: Some("".into()),
            tax_no: Some("".into()),
            phone: Some("".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        matches!(created, CreateAccountOutcome::Created(_)),
        "空值不应命中重复"
    );
    assert_eq!(count_accounts(&fx), before + 1);
}

#[test]
fn test_br01_candidates_ranked_by_hit_count() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let x = insert_account(&mut fx, &admin, "Rank 客户甲", AccountStatus::Active).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET domain='rank.com', tax_no='91310000MA1KRANK01' WHERE id=?1",
            [x.id.as_str()],
        )
        .unwrap();
    // y 与输入名称相似度 6/7≈0.857 且 phone 相同：只命中 phone+相似度 1 个键。
    let y = insert_account(&mut fx, &admin, "Rank 客户乙", AccountStatus::Active).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET phone='13800005555' WHERE id=?1",
            [y.id.as_str()],
        )
        .unwrap();
    let before = count_accounts(&fx);

    let candidates = dedupe_for(
        &mut fx,
        "Rank 客户甲",
        Some("rank.com"),
        Some("91310000MA1KRANK01"),
        Some("13800005555"),
    );
    assert_eq!(candidates.len(), 2);
    assert_eq!(candidates[0].account_id, x.id, "命中键多的排前面");
    assert_eq!(candidates[0].score, 3, "norm_name+domain+tax_no 三键命中");
    assert_eq!(candidates[0].hit_keys.len(), 3);
    assert_eq!(candidates[0].name, "Rank 客户甲", "候选携带名称供差异展示");
    assert_eq!(
        candidates[0].owner_id, admin.user_id,
        "候选携带 owner 供归属展示"
    );
    assert_eq!(candidates[1].account_id, y.id);
    assert_eq!(candidates[1].score, 1, "单键（phone+相似度）命中排后");
    assert_eq!(count_accounts(&fx), before, "疑似重复不落库");
}

#[test]
fn test_br02_field_decision_fill_and_override() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let target = insert_account(&mut fx, &admin, "合并目标字段", AccountStatus::Active).unwrap();
    let source = insert_account(&mut fx, &admin, "合并源字段", AccountStatus::Active).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET email='target@example.com' WHERE id=?1",
            [target.id.as_str()],
        )
        .unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET phone='13800009999', email='source@example.com' WHERE id=?1",
            [source.id.as_str()],
        )
        .unwrap();

    // 默认：保留目标非空 email；目标 phone 为空 → 用源补齐。
    store::merge_accounts(
        &mut fx.db,
        &admin,
        &now,
        &target.id,
        &[source.id.clone()],
        None,
    )
    .unwrap();
    let (phone, email): (Option<String>, Option<String>) = fx
        .db
        .conn()
        .query_row(
            "SELECT phone, email FROM account WHERE id=?1",
            [target.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        phone.as_deref(),
        Some("13800009999"),
        "目标为空字段由源补齐"
    );
    assert_eq!(
        email.as_deref(),
        Some("target@example.com"),
        "默认保留目标非空值"
    );

    // 显式点选源字段：email 覆盖目标值。
    let target2 = insert_account(&mut fx, &admin, "合并目标点选", AccountStatus::Active).unwrap();
    let source2 = insert_account(&mut fx, &admin, "合并源点选", AccountStatus::Active).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET email='t2@example.com' WHERE id=?1",
            [target2.id.as_str()],
        )
        .unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET email='s2@example.com' WHERE id=?1",
            [source2.id.as_str()],
        )
        .unwrap();
    let decision = json!({"fields": {"email": source2.id.as_str()}});
    store::merge_accounts(
        &mut fx.db,
        &admin,
        &now,
        &target2.id,
        &[source2.id.clone()],
        Some(decision),
    )
    .unwrap();
    let email2: String = fx
        .db
        .conn()
        .query_row(
            "SELECT email FROM account WHERE id=?1",
            [target2.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(email2, "s2@example.com", "逐字段裁决点选源值");
}

#[test]
fn test_br02_open_opportunity_owner_kept_and_task_only_for_source() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let rep = fx.rep.clone();
    let rep_b = fx.rep_b.clone();
    let target = insert_account(&mut fx, &admin, "归属目标", AccountStatus::Active).unwrap();
    let source = insert_account(&mut fx, &admin, "归属源", AccountStatus::Active).unwrap();
    let target_opp = add_open_opportunity(&mut fx, &rep, &target.id, OppStage::S1).unwrap();
    let source_opp = add_open_opportunity(&mut fx, &rep_b, &source.id, OppStage::S2).unwrap();

    store::merge_accounts(
        &mut fx.db,
        &admin,
        &now,
        &target.id,
        &[source.id.clone()],
        None,
    )
    .unwrap();

    let owner: String = fx
        .db
        .conn()
        .query_row(
            "SELECT owner_id FROM opportunity WHERE id=?1",
            [source_opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(owner, rep_b.user_id.as_str(), "源商机 owner 保持原 owner");
    let account_id: String = fx
        .db
        .conn()
        .query_row(
            "SELECT account_id FROM opportunity WHERE id=?1",
            [source_opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(account_id, target.id.as_str(), "商机引用重指向目标");

    let tasks: Vec<(String, String, String)> = {
        let mut stmt = fx
            .db
            .conn()
            .prepare("SELECT title, related_id, owner_id FROM task WHERE rule_key LIKE 'merge-owner:%' ORDER BY title")
            .unwrap();
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap();
        rows.collect::<std::result::Result<Vec<_>, _>>().unwrap()
    };
    assert_eq!(tasks.len(), 1, "只为来自源的未终结商机生成归属确认任务");
    assert_eq!(tasks[0].1, source_opp.as_str());
    assert_eq!(tasks[0].2, rep_b.user_id.as_str(), "任务发给原 owner");
    assert!(tasks[0].0.contains("归属确认"));
    assert_ne!(tasks[0].1, target_opp.as_str(), "目标原有商机不生成任务");
}

#[test]
fn test_br02_repoints_all_seven_reference_tables_and_undo() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let target = insert_account(&mut fx, &admin, "引用目标", AccountStatus::Active).unwrap();
    let source = insert_account(&mut fx, &admin, "引用源", AccountStatus::Customer).unwrap();
    let contact = add_contact(&mut fx, &source.id, "引用联系人", false).unwrap();
    let opp = add_open_opportunity(&mut fx, &admin, &source.id, OppStage::W).unwrap();
    let contract = add_contract(&mut fx, &admin, &source.id, ContractStatus::Effective).unwrap();
    let activity = crm_core::Id::new();
    fx.db
        .conn()
        .execute(
            "INSERT INTO activity (id,type,subject,account_id,occurred_at,content,result,source,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
             VALUES (?1,'电话','引用活动',?2,?3,'内容','有效','手工',?3,'admin',?3,'admin',1,'dev-admin')",
            params![activity.as_str(), source.id.as_str(), now],
        )
        .unwrap();
    let attachment = crm_core::Id::new();
    fx.db
        .conn()
        .execute(
            "INSERT INTO attachment (id,entity_type,entity_id,file_name,mime,size_bytes,content_hash,storage_key,storage_kind,is_internal,ref_count,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
             VALUES (?1,'account',?2,'a.txt','text/plain',1,'hash-a','hash-a','local_blob',0,1,?3,'admin',?3,'admin',1,'dev-admin')",
            params![attachment.as_str(), source.id.as_str(), now],
        )
        .unwrap();
    let field = crm_core::Id::new();
    fx.db
        .conn()
        .execute(
            "INSERT INTO custom_field_def (id,entity_type,field_key,label,data_type,visible_roles,editable_roles,indexed,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
             VALUES (?1,'account','ref_field','引用字段','text','[\"admin\"]','[\"admin\"]',0,?2,'admin',?2,'admin',1,'dev-admin')",
            params![field.as_str(), now],
        )
        .unwrap();
    let cfv = crm_core::Id::new();
    fx.db
        .conn()
        .execute(
            "INSERT INTO custom_field_value (id,field_def_id,entity_type,entity_id,value_text,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
             VALUES (?1,?2,'account',?3,'v',?4,'admin',?4,'admin',1,'dev-admin')",
            params![cfv.as_str(), field.as_str(), source.id.as_str(), now],
        )
        .unwrap();
    let tag = crm_core::Id::new();
    fx.db
        .conn()
        .execute(
            "INSERT INTO tag (id,name,scope,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
             VALUES (?1,'引用标签','account',?2,'admin',?2,'admin',1,'dev-admin')",
            params![tag.as_str(), now],
        )
        .unwrap();
    let link = crm_core::Id::new();
    fx.db
        .conn()
        .execute(
            "INSERT INTO tag_link (id,tag_id,entity_type,entity_id,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
             VALUES (?1,?2,'account',?3,?4,'admin',?4,'admin',1,'dev-admin')",
            params![link.as_str(), tag.as_str(), source.id.as_str(), now],
        )
        .unwrap();

    let outcome = store::merge_accounts(
        &mut fx.db,
        &admin,
        &now,
        &target.id,
        &[source.id.clone()],
        None,
    )
    .unwrap();
    for (table, col, id) in [
        ("contact", "account_id", contact.as_str()),
        ("opportunity", "account_id", opp.as_str()),
        ("contract", "account_id", contract.as_str()),
        ("activity", "account_id", activity.as_str()),
        ("attachment", "entity_id", attachment.as_str()),
        ("custom_field_value", "entity_id", cfv.as_str()),
        ("tag_link", "entity_id", link.as_str()),
    ] {
        let owner: String = fx
            .db
            .conn()
            .query_row(
                &format!("SELECT {col} FROM {table} WHERE id=?1"),
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(owner, target.id.as_str(), "{table} 引用应重指向目标");
    }

    store::undo_merge(&mut fx.db, &admin, &now, &outcome.merge_id).unwrap();
    for (table, col, id) in [
        ("contact", "account_id", contact.as_str()),
        ("opportunity", "account_id", opp.as_str()),
        ("contract", "account_id", contract.as_str()),
        ("activity", "account_id", activity.as_str()),
        ("attachment", "entity_id", attachment.as_str()),
        ("custom_field_value", "entity_id", cfv.as_str()),
        ("tag_link", "entity_id", link.as_str()),
    ] {
        let owner: String = fx
            .db
            .conn()
            .query_row(
                &format!("SELECT {col} FROM {table} WHERE id=?1"),
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(owner, source.id.as_str(), "撤销后 {table} 引用回指");
    }
    let status: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM account WHERE id=?1",
            [source.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "customer", "撤销合并恢复源客户原状态");
}

#[test]
fn test_br02_merged_source_readonly_and_remerge_rejected() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let target = insert_account(&mut fx, &admin, "只读目标", AccountStatus::Active).unwrap();
    let source = insert_account(&mut fx, &admin, "只读源", AccountStatus::Customer).unwrap();
    store::merge_accounts(
        &mut fx.db,
        &admin,
        &now,
        &target.id,
        &[source.id.clone()],
        None,
    )
    .unwrap();

    let err = store::update_account(
        &mut fx.db,
        &admin,
        &now,
        &source.id,
        AccountPatch {
            name: Some("改名".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap_err();
    assert!(
        err.message.contains("只读"),
        "merged 源只读：{}",
        err.message
    );

    let del = store::delete_account(&mut fx.db, &admin, &now, &source.id).unwrap_err();
    assert!(
        del.message.contains("只读"),
        "merged 源不可删：{}",
        del.message
    );

    let again = store::merge_accounts(
        &mut fx.db,
        &admin,
        &now,
        &target.id,
        &[source.id.clone()],
        None,
    )
    .unwrap_err();
    assert!(
        again.message.contains("已合并"),
        "已合并记录不可再作源：{}",
        again.message
    );

    let self_merge = store::merge_accounts(
        &mut fx.db,
        &admin,
        &now,
        &target.id,
        &[target.id.clone()],
        None,
    )
    .unwrap_err();
    assert!(
        self_merge.message.contains("自身"),
        "不得自合并：{}",
        self_merge.message
    );
}

#[test]
fn test_br02_undo_restores_fields_and_status() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    let target = insert_account(&mut fx, &admin, "撤销目标", AccountStatus::Active).unwrap();
    let source = insert_account(&mut fx, &admin, "撤销源", AccountStatus::Churned).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET phone='13800007777' WHERE id=?1",
            [source.id.as_str()],
        )
        .unwrap();
    let outcome = store::merge_accounts(
        &mut fx.db,
        &admin,
        &now,
        &target.id,
        &[source.id.clone()],
        None,
    )
    .unwrap();
    let filled: Option<String> = fx
        .db
        .conn()
        .query_row(
            "SELECT phone FROM account WHERE id=?1",
            [target.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(filled.as_deref(), Some("13800007777"));

    store::undo_merge(&mut fx.db, &admin, &now, &outcome.merge_id).unwrap();
    let after: Option<String> = fx
        .db
        .conn()
        .query_row(
            "SELECT phone FROM account WHERE id=?1",
            [target.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(after.is_none(), "撤销后目标被补齐字段恢复为空");
    let status: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM account WHERE id=?1",
            [source.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "churned", "撤销后恢复源原状态");
}
