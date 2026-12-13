//! S4 横切门禁用例：统一写入链回滚、不可见字段静默忽略、只追加触发器、掩码矩阵。
//! 全部走真实 SQLCipher 临时库（`testkit::fixture`），不依赖 Web 层。

use crm_core::foundation::Id;
use crm_core::models::*;
use crm_core::rules;
use crm_core::store::{self, CreateAccountOutcome};
use crm_core::sync;
use crm_core::testkit::*;
use serde_json::{json, Map, Value};

fn count(conn: &rusqlite::Connection, sql: &str, params: impl rusqlite::Params) -> i64 {
    conn.query_row(sql, params, |r| r.get(0)).unwrap()
}

fn set_note(fx: &mut Fixture, id: &Id, note: &str) {
    fx.db
        .conn()
        .execute(
            "UPDATE account SET internal_note=?2 WHERE id=?1",
            rusqlite::params![id.as_str(), note],
        )
        .unwrap();
}

fn field_map(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

#[test]
fn test_s4_audit_failure_rolls_back_write() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let now = fx.now.clone();
    let account = match store::create_account(
        &mut fx.db,
        &rep,
        &now,
        NewAccount {
            name: "回滚客户".into(),
            ..Default::default()
        },
    )
    .unwrap()
    {
        CreateAccountOutcome::Created(a) => a,
        CreateAccountOutcome::Duplicates(_) => panic!("夹具不应命中重复"),
    };
    let before_name: String = fx
        .db
        .conn()
        .query_row(
            "SELECT name FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    let before_rv: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT row_version FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    let before_changes = count(fx.db.conn(), "SELECT COUNT(*) FROM change_log", []);
    let before_audits = count(fx.db.conn(), "SELECT COUNT(*) FROM audit_log", []);
    let before_epoch = store::cache_epoch(fx.db.conn(), "account").unwrap();

    // 注入审计写入失败：证明 M10 失败时 M7 之后、M11 之前的业务写入整体回滚。
    fx.db
        .conn()
        .execute_batch(
            "CREATE TRIGGER trg_test_fail_audit BEFORE INSERT ON audit_log
             WHEN NEW.entity_type='account'
             BEGIN SELECT RAISE(ABORT, 'audit failure injected'); END;",
        )
        .unwrap();

    let err = store::update_account(
        &mut fx.db,
        &rep,
        &now,
        &account.id,
        AccountPatch {
            name: Some("审计失败后不应落库".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap_err();
    assert!(
        err.message.contains("audit failure injected"),
        "失败必须来自注入的审计错误：{err:?}"
    );

    let name: String = fx
        .db
        .conn()
        .query_row(
            "SELECT name FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    let rv: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT row_version FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(name, before_name, "业务改名必须回滚");
    assert_eq!(rv, before_rv, "row_version 必须回滚");
    assert_eq!(
        count(fx.db.conn(), "SELECT COUNT(*) FROM change_log", []),
        before_changes,
        "change_log 必须回滚"
    );
    assert_eq!(
        count(fx.db.conn(), "SELECT COUNT(*) FROM audit_log", []),
        before_audits,
        "失败审计不得留下半行"
    );
    assert_eq!(
        store::cache_epoch(fx.db.conn(), "account").unwrap(),
        before_epoch,
        "M11 缓存 epoch 不得递增"
    );

    // 移除注入后同一写入成功，证明失败原因是审计触发器而非业务/权限。
    fx.db
        .conn()
        .execute_batch("DROP TRIGGER trg_test_fail_audit;")
        .unwrap();
    let updated = store::update_account(
        &mut fx.db,
        &rep,
        &now,
        &account.id,
        AccountPatch {
            name: Some("审计恢复后落库".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(updated.name, "审计恢复后落库");
    assert_eq!(updated.row_version, before_rv + 1);
    assert_eq!(
        count(fx.db.conn(), "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND result='success' AND action='update'", [account.id.as_str()]),
        1
    );
}

#[test]
fn test_s4_invisible_field_patch_silently_ignored() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let now = fx.now.clone();
    let account = insert_account(&mut fx, &rep, "静默忽略客户", AccountStatus::Active).unwrap();
    set_note(&mut fx, &account.id, "原内部备注");

    let out = store::update_account(
        &mut fx.db,
        &rep,
        &now,
        &account.id,
        AccountPatch {
            name: Some("可见字段改名".into()),
            internal_note: Some("rep 盲写内部备注".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(out.name, "可见字段改名", "可见字段正常写入");
    assert_eq!(
        out.internal_note.as_deref(),
        Some("原内部备注"),
        "不可见字段必须静默忽略"
    );
    let denied = count(
        fx.db.conn(),
        "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND action='update' AND result='denied' AND reason LIKE '%不可见字段%'",
        [account.id.as_str()],
    );
    assert_eq!(denied, 1, "不可见字段的忽略必须记 audit(result=denied)");
    let success = count(
        fx.db.conn(),
        "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND action='update' AND result='success'",
        [account.id.as_str()],
    );
    assert_eq!(success, 1, "可见字段写入仍要有一条 success 审计");

    // 只提不可见字段：不写业务列，但仍留 denied 审计。
    let out = store::update_account(
        &mut fx.db,
        &rep,
        &now,
        &account.id,
        AccountPatch {
            internal_note: Some("再次盲写".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(out.internal_note.as_deref(), Some("原内部备注"));
    assert_eq!(
        count(
            fx.db.conn(),
            "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND result='denied' AND reason LIKE '%不可见字段%'",
            [account.id.as_str()],
        ),
        2
    );
}

#[test]
fn test_s4_invisible_field_sync_push_ignored_and_audited() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let now = fx.now.clone();
    let account = insert_account(&mut fx, &rep, "同步盲写客户", AccountStatus::Active).unwrap();
    set_note(&mut fx, &account.id, "原内部备注");

    // rep 通过同步推 name + internal_note：name 生效，internal_note 静默忽略并记 denied。
    let change = PushChange {
        change_id: Id::new(),
        entity: "account".into(),
        entity_id: account.id.clone(),
        op: ChangeOp::Upsert,
        base_row_version: Some(account.row_version),
        fields: field_map(&[
            ("name", json!("同步可见改名")),
            ("internal_note", json!("rep 盲写同步")),
        ]),
        base_fields: field_map(&[
            ("name", json!("同步盲写客户")),
            ("internal_note", json!("原内部备注")),
        ]),
        deleted_at: None,
    };
    let results = sync::push(&mut fx.db, &rep, &now, &[change]).unwrap();
    assert_eq!(results[0].status, PushStatus::Applied, "{results:?}");
    assert_eq!(results[0].row_version, account.row_version + 1);
    let (name, note, rv): (String, String, i64) = fx
        .db
        .conn()
        .query_row(
            "SELECT name, internal_note, row_version FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(name, "同步可见改名");
    assert_eq!(note, "原内部备注", "同步路径也不得盲写不可见字段");
    assert_eq!(rv, account.row_version + 1);
    let denied = count(
        fx.db.conn(),
        "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND action='update' AND result='denied' AND reason LIKE '%不可见字段%'",
        [account.id.as_str()],
    );
    assert_eq!(denied, 1, "不可见字段忽略必须在同步写入链留 denied 审计");
    let payload: String = fx
        .db
        .conn()
        .query_row(
            "SELECT payload FROM change_log WHERE entity_id=?1 ORDER BY seq DESC LIMIT 1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        !payload.contains("rep 盲写同步"),
        "change_log 不应广播被忽略的盲写值"
    );

    // 只推不可见字段：返回 applied 但 row_version 不变，denied 再 +1。
    let only_hidden = PushChange {
        change_id: Id::new(),
        entity: "account".into(),
        entity_id: account.id.clone(),
        op: ChangeOp::Upsert,
        base_row_version: Some(rv),
        fields: field_map(&[("internal_note", json!("只推内部备注"))]),
        base_fields: field_map(&[("internal_note", json!("原内部备注"))]),
        deleted_at: None,
    };
    let results = sync::push(&mut fx.db, &rep, &now, &[only_hidden]).unwrap();
    assert_eq!(results[0].status, PushStatus::Applied, "{results:?}");
    assert_eq!(
        results[0].row_version, rv,
        "无可见字段变化时 row_version 不递增"
    );
    let note_after: String = fx
        .db
        .conn()
        .query_row(
            "SELECT internal_note FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(note_after, "原内部备注");
    assert_eq!(
        count(
            fx.db.conn(),
            "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND result='denied' AND reason LIKE '%不可见字段%'",
            [account.id.as_str()],
        ),
        2
    );
}

#[test]
fn test_s4_conflict_resolution_cannot_write_hidden_fields() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let account = match store::create_account(
        &mut fx.db,
        &rep,
        &now,
        NewAccount {
            name: "冲突掩码客户".into(),
            internal_note: Some("v1".into()),
            ..Default::default()
        },
    )
    .unwrap()
    {
        CreateAccountOutcome::Created(a) => a,
        CreateAccountOutcome::Duplicates(_) => panic!(),
    };
    // admin 改到 v2（admin 可见内部备注）。
    store::update_account(
        &mut fx.db,
        &admin,
        &now,
        &account.id,
        AccountPatch {
            internal_note: Some("v2".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    // rep 基于 v1 推送 internal_note=v3 → 同字段冲突，进入 conflict 表。
    let change = PushChange {
        change_id: Id::new(),
        entity: "account".into(),
        entity_id: account.id.clone(),
        op: ChangeOp::Upsert,
        base_row_version: Some(account.row_version),
        fields: field_map(&[("internal_note", json!("v3"))]),
        base_fields: field_map(&[("internal_note", json!("v1"))]),
        deleted_at: None,
    };
    let results = sync::push(&mut fx.db, &rep, &now, &[change]).unwrap();
    assert_eq!(results[0].status, PushStatus::Conflict, "{results:?}");
    let conflict_id: String = fx
        .db
        .conn()
        .query_row(
            "SELECT id FROM conflict WHERE entity_id=?1 AND status='open'",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();

    // rep 选「保留客户端」也不得把不可见的 internal_note 写进去。
    sync::resolve_conflict(
        &mut fx.db,
        &rep,
        &now,
        &Id::from_str_checked(&conflict_id).unwrap(),
        "client",
        None,
    )
    .unwrap();
    let note: String = fx
        .db
        .conn()
        .query_row(
            "SELECT internal_note FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(note, "v2", "裁决不得绕过字段级可见性");
    let status: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM conflict WHERE id=?1",
            [conflict_id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "resolved");
    assert!(
        count(
            fx.db.conn(),
            "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND result='denied' AND reason LIKE '%不可见%'",
            [account.id.as_str()],
        ) >= 1,
        "裁决忽略不可见字段也要留 denied 审计"
    );
}

#[test]
fn test_s4_append_only_triggers() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    // 先制造 change_log / audit_log 行，再插 stage_history / merge_log / saved_view。
    let account = match store::create_account(
        &mut fx.db,
        &admin,
        &now,
        NewAccount {
            name: "只追加客户".into(),
            ..Default::default()
        },
    )
    .unwrap()
    {
        CreateAccountOutcome::Created(a) => a,
        CreateAccountOutcome::Duplicates(_) => panic!(),
    };
    let conn = fx.db.conn();
    conn.execute(
        "INSERT INTO stage_history (id, opportunity_id, from_stage, to_stage, changed_by, changed_at)
         VALUES (?1, ?2, NULL, 'S1', ?3, ?4)",
        rusqlite::params![Id::new().as_str(), Id::new().as_str(), admin.user_id.as_str(), now],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO merge_log (id, entity_type, target_id, source_ids, field_decision, merged_by, merged_at, undo_deadline)
         VALUES (?1, 'account', ?2, '[]', '{}', ?3, ?4, ?4)",
        rusqlite::params![Id::new().as_str(), account.id.as_str(), admin.user_id.as_str(), now],
    )
    .unwrap();
    let view_id = Id::new();
    conn.execute(
        "INSERT INTO saved_view (id, name, entity_type, owner_id, scope, filter_json, sort_json, columns_json, is_invalid, created_at, updated_at, created_by, updated_by)
         VALUES (?1, '只追加视图', 'account', ?2, 'private', '{}', '{}', '[]', 0, ?3, ?3, ?2, ?2)",
        rusqlite::params![view_id.as_str(), admin.user_id.as_str(), now],
    )
    .unwrap();

    let expect_abort = |sql: &str, params: &[&dyn rusqlite::ToSql], label: &str| {
        let err = conn
            .execute(sql, params)
            .expect_err(&format!("{label} 必须失败"));
        let msg = err.to_string();
        assert!(
            msg.contains("append_only"),
            "{label} 应由 append_only 触发器拒绝，实际：{msg}"
        );
    };
    expect_abort(
        "UPDATE audit_log SET result='error'",
        &[],
        "audit_log UPDATE",
    );
    expect_abort("DELETE FROM audit_log", &[], "audit_log DELETE");
    expect_abort(
        "UPDATE stage_history SET to_stage='W'",
        &[],
        "stage_history UPDATE",
    );
    expect_abort("DELETE FROM stage_history", &[], "stage_history DELETE");
    expect_abort(
        "UPDATE change_log SET op='delete'",
        &[],
        "change_log UPDATE",
    );
    expect_abort("DELETE FROM change_log", &[], "change_log DELETE");
    expect_abort(
        "UPDATE merge_log SET undone_at=?1",
        &[&now],
        "merge_log UPDATE",
    );
    expect_abort("DELETE FROM merge_log", &[], "merge_log DELETE");
    expect_abort("DELETE FROM saved_view", &[], "saved_view DELETE");

    // E18 裁定：允许改 filter/sort/columns（更新走审计），仅禁 DELETE。
    conn.execute(
        "UPDATE saved_view SET filter_json=?2, updated_at=?3 WHERE id=?1",
        rusqlite::params![view_id.as_str(), "{\"status\":\"active\"}", now],
    )
    .expect("saved_view 允许 UPDATE");

    // 触发器目录：9 条只追加触发器全部存在（4 表 × U/D + saved_view 禁 D）。
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='trigger' AND name LIKE 'trg_%'")
        .unwrap();
    let names: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    for expected in [
        "trg_stage_history_no_update",
        "trg_stage_history_no_delete",
        "trg_audit_log_no_update",
        "trg_audit_log_no_delete",
        "trg_merge_log_no_update",
        "trg_merge_log_no_delete",
        "trg_change_log_no_update",
        "trg_change_log_no_delete",
        "trg_saved_view_no_delete",
    ] {
        assert!(
            names.iter().any(|n| n == expected),
            "缺触发器 {expected}，实际 {names:?}"
        );
    }
    drop(stmt);

    // 只追加表的行仍可继续 INSERT（不是冻结整表），且 audit_log 行数只增。
    let before = count(conn, "SELECT COUNT(*) FROM audit_log", []);
    store::audit_event(
        conn_mut(&mut fx),
        &admin,
        AuditAction::Query,
        Some("account"),
        Some(account.id.as_str()),
        json!({}),
        AuditResult::Success,
        None,
    )
    .unwrap();
    assert_eq!(
        count(fx.db.conn(), "SELECT COUNT(*) FROM audit_log", []),
        before + 1
    );
}

fn conn_mut(fx: &mut Fixture) -> &mut rusqlite::Connection {
    fx.db.conn_mut()
}

#[test]
fn test_s4_masking_matrix() {
    let fx = fixture();
    let rep = fx.rep.clone();
    let rep_b = fx.rep_b.clone();
    let viewer = fx.viewer.clone();
    let manager = fx.manager.clone();
    let admin = fx.admin.clone();

    let account = json!({
        "id": "01HX0000000000000000000001",
        "name": "掩码客户",
        "tax_no": "91310000123456789X",
        "internal_note": "内部机密",
    });
    let rep_view =
        rules::mask_entity_json("account", account.clone(), &rep, &rep.user_id, "/root/a/");
    assert_eq!(rep_view["tax_no"], "********789X", "rep 税号尾 4 位");
    assert!(
        rep_view.get("internal_note").is_none(),
        "rep 不可见内部备注"
    );
    assert_eq!(rep_view["_masked"], json!(["tax_no"]));
    assert_eq!(rep_view["_hidden"], json!(["internal_note"]));

    let viewer_view = rules::mask_entity_json(
        "account",
        account.clone(),
        &viewer,
        &rep.user_id,
        "/root/a/",
    );
    assert_eq!(viewer_view["tax_no"], "********", "viewer 税号全掩码");
    assert!(viewer_view.get("internal_note").is_none());

    let admin_view =
        rules::mask_entity_json("account", account.clone(), &admin, &rep.user_id, "/root/a/");
    assert_eq!(admin_view["tax_no"], "91310000123456789X");
    assert_eq!(admin_view["internal_note"], "内部机密");

    let contact =
        json!({"id": "01HX0000000000000000000002", "name": "联系人", "mobile": "13800001234"});
    let own = rules::mask_entity_json("contact", contact.clone(), &rep, &rep.user_id, "/root/a/");
    assert_eq!(
        own["mobile"], "13800001234",
        "rep 看本人负责客户的手机号全码"
    );
    let others =
        rules::mask_entity_json("contact", contact.clone(), &rep, &rep_b.user_id, "/root/b/");
    assert_eq!(
        others["mobile"], "********1234",
        "rep 看他人客户手机号尾 4 位"
    );
    let viewer_contact = rules::mask_entity_json(
        "contact",
        contact.clone(),
        &viewer,
        &rep.user_id,
        "/root/a/",
    );
    assert_eq!(
        viewer_contact["mobile"], "********1234",
        "viewer 手机号尾 4 位"
    );

    let opp = json!({"id": "01HX0000000000000000000003", "name": "商机", "amount_cents": 123456, "currency": "CNY"});
    let rep_own =
        rules::mask_entity_json("opportunity", opp.clone(), &rep, &rep.user_id, "/root/a/");
    assert_eq!(rep_own["amount_cents"], 123456);
    let rep_other =
        rules::mask_entity_json("opportunity", opp.clone(), &rep, &admin.user_id, "/root/");
    assert!(
        rep_other.get("amount_cents").is_none(),
        "rep 看他人商机金额移除"
    );
    assert!(rep_other.get("currency").is_none());
    assert_eq!(rep_other["_hidden"], json!(["amount"]));
    let viewer_opp = rules::mask_entity_json(
        "opportunity",
        opp.clone(),
        &viewer,
        &rep.user_id,
        "/root/a/",
    );
    assert!(
        viewer_opp.get("amount_cents").is_none(),
        "viewer 商机金额移除"
    );
    let manager_opp = rules::mask_entity_json(
        "opportunity",
        opp.clone(),
        &manager,
        &rep.user_id,
        "/root/a/",
    );
    assert_eq!(manager_opp["amount_cents"], 123456, "manager 可见金额");

    let contract = json!({"id": "01HX0000000000000000000004", "title": "合同", "amount_cents": 654321, "currency": "CNY"});
    for (actor, label) in [(&rep, "rep"), (&viewer, "viewer")] {
        let masked = rules::mask_entity_json(
            "contract",
            contract.clone(),
            actor,
            &rep.user_id,
            "/root/a/",
        );
        assert!(
            masked.get("amount_cents").is_none(),
            "{label} 不可见合同金额"
        );
    }
    let manager_contract = rules::mask_entity_json(
        "contract",
        contract.clone(),
        &manager,
        &rep.user_id,
        "/root/a/",
    );
    assert_eq!(
        manager_contract["amount_cents"], 654321,
        "manager 可见合同金额"
    );

    // 写路径不可见字段清单与读掩码口径一致。
    assert_eq!(
        rules::hidden_write_fields("account", &rep, &rep.user_id),
        &["internal_note"]
    );
    assert_eq!(
        rules::hidden_write_fields("account", &viewer, &rep.user_id),
        &["internal_note"]
    );
    assert_eq!(
        rules::hidden_write_fields("opportunity", &rep, &admin.user_id),
        &["amount_cents", "currency"]
    );
    assert_eq!(
        rules::hidden_write_fields("contract", &rep, &rep.user_id),
        &["amount_cents", "currency"]
    );
    assert!(rules::hidden_write_fields("contract", &manager, &rep.user_id).is_empty());
    assert!(rules::hidden_write_fields("account", &admin, &rep.user_id).is_empty());
}
