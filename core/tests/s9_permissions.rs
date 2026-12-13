//! S9.A5 本地权限 / 掩码对齐（core 侧验收）。
//!
//! 覆盖：
//! - `/auth/me` 快照结构与双 epoch 同值、modules_hash 随角色变化；
//! - 本地预判（role_can/scope_allows）拒绝时不得入队/落库；
//! - 本地字段判定与 server `mask_entity_json` 同口径（含同团队他人手机尾 4）；
//! - 离线缓存边界：只缓存已裁剪行，不可见字段本地不存在、重复裁剪不可“还原”；
//! - 不可见字段写入静默忽略 + `audit(result=denied)`，不落库。

use crm_core::foundation::Id;
use crm_core::models::*;
use crm_core::rules::{self, Field, FieldMode};
use crm_core::store;
use crm_core::sync;
use crm_core::testkit::{add_open_opportunity, fixture, insert_account, Fixture};
use serde_json::{json, Map, Value};

fn reload_actor(fx: &Fixture, user_id: &Id, device: &str) -> Actor {
    let user = store::load_user(fx.db.conn(), user_id).expect("load user");
    store::actor_from_user(&user, device)
}

/// rep 角色 scope 改为 team，并把 rep_b 移入 team_a，构造“同 team 他人”场景。
fn enable_same_team(fx: &mut Fixture) -> (Actor, Actor) {
    fx.db
        .conn()
        .execute("UPDATE role SET scope='team' WHERE code='rep'", [])
        .expect("role scope team");
    fx.db
        .conn()
        .execute(
            "UPDATE user SET team_id=?1 WHERE id=?2",
            rusqlite::params![fx.team_a.as_str(), fx.rep_b.user_id.as_str()],
        )
        .expect("move rep_b");
    let rep = reload_actor(fx, &fx.rep.user_id, "dev-rep");
    let rep_b = reload_actor(fx, &fx.rep_b.user_id, "dev-rep_b");
    assert_eq!(rep.scope, Scope::Team);
    assert_eq!(rep.team_path, rep_b.team_path);
    (rep, rep_b)
}

fn push_fields(entity: &str, id: &Id, fields: Value) -> PushChange {
    PushChange {
        change_id: Id::new(),
        entity: entity.into(),
        entity_id: id.clone(),
        op: ChangeOp::Upsert,
        base_row_version: Some(1),
        fields: fields.as_object().cloned().unwrap_or_else(Map::new),
        base_fields: Map::new(),
        deleted_at: None,
    }
}

#[test]
fn s9_a5_permission_snapshot() {
    let fx = fixture();
    let rep = fx.rep.clone();
    let viewer = fx.viewer.clone();
    let manager = fx.manager.clone();
    let admin = fx.admin.clone();

    let snapshot = rules::permission_snapshot(&rep, 42);
    let value = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(value["role"], "rep");
    assert_eq!(value["scope"], "self");
    assert_eq!(value["permissions_epoch"], 42);
    assert_eq!(
        value["permissions_epoch"], value["identity_epoch"],
        "两个 epoch 同值（A3 max(permission, identity:global) 口径）"
    );
    let fields = &value["permissions"]["fields"];
    assert_eq!(fields["tax_no"], "tail4", "rep 税号尾 4 位");
    assert_eq!(
        fields["mobile"], "owner_full_otherwise_tail4",
        "rep 仅本人负责且 in_scope 才全码"
    );
    assert_eq!(
        fields["amount"], "owner_full_otherwise_hidden",
        "rep 仅本人负责商机可见金额"
    );
    assert_eq!(fields["internal_note"], "hidden");
    assert_eq!(fields["internal_attachment"], "hidden");
    let hash = value["permissions"]["modules_hash"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(hash.len(), 64, "modules_hash 为 sha256 十六进制");
    assert_eq!(
        hash,
        rules::modules_fingerprint(RoleCode::Rep),
        "同一角色指纹稳定"
    );

    let viewer_fields = rules::field_permissions(&viewer);
    assert_eq!(viewer_fields["tax_no"], "masked", "viewer 税号全掩码");
    assert_eq!(viewer_fields["mobile"], "tail4");
    assert_eq!(viewer_fields["amount"], "hidden");
    assert_eq!(viewer_fields["internal_note"], "hidden");
    assert_ne!(
        rules::modules_fingerprint(RoleCode::Viewer),
        hash,
        "角色不同模块指纹不同"
    );

    for actor in [&manager, &admin] {
        let f = rules::field_permissions(actor);
        assert_eq!(f["tax_no"], "full");
        assert_eq!(f["mobile"], "full");
        assert_eq!(f["amount"], "full");
        assert_eq!(f["internal_note"], "full");
        assert_eq!(f["internal_attachment"], "full");
    }
    assert_eq!(
        rules::modules_fingerprint(RoleCode::Manager),
        rules::modules_fingerprint(RoleCode::Manager)
    );
    assert_ne!(
        rules::modules_fingerprint(RoleCode::Manager),
        rules::modules_fingerprint(RoleCode::Admin),
        "manager 与 admin 的模块矩阵不同"
    );
}

#[test]
fn s9_a5_local_precheck() {
    let mut fx = fixture();
    let (rep_team, rep_b) = enable_same_team(&mut fx);
    let rep_self = fx.rep.clone(); // 原 self scope：只能写本人
    let viewer = fx.viewer.clone();
    let manager = fx.manager.clone();
    let admin = fx.admin.clone();

    // 正例：rep(self) 写本人客户。
    rules::precheck_write(&rep_self, "M1", 'U', &rep_self.user_id, &rep_self.team_path)
        .expect("rep 写本人客户应通过本地预判");
    assert!(rules::precheck_allows(
        &rep_self,
        "M1",
        'U',
        &rep_self.user_id,
        &rep_self.team_path
    ));

    // 反例：rep(self) 写同团队他人客户，scope=self → 拒绝。
    let err =
        rules::precheck_write(&rep_self, "M1", 'U', &rep_b.user_id, &rep_b.team_path).unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);

    // 反例：viewer 写任何模块 → 拒绝。
    let err =
        rules::precheck_write(&viewer, "M1", 'U', &rep_b.user_id, &rep_b.team_path).unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);
    assert!(err.message.contains("权限"), "{}", err.message);

    // rep(team) 在 scope 内可写同团队他人；跨团队拒绝。
    rules::precheck_write(&rep_team, "M1", 'U', &rep_b.user_id, &rep_b.team_path)
        .expect("同 team 他人应在 scope 内");
    let err = rules::precheck_write(&rep_team, "M1", 'U', &rep_b.user_id, "/root/b/").unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);

    // manager(team_tree) 仅本人子树；admin(all) 全通过。
    rules::precheck_write(&manager, "M1", 'U', &rep_b.user_id, &rep_b.team_path).expect("子树内");
    let err =
        rules::precheck_write(&manager, "M1", 'U', &fx.rep_b.user_id, "/root/b/").unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);
    rules::precheck_write(&admin, "M1", 'D', &rep_b.user_id, "/root/b/").expect("admin all");

    // 反例：模块权限不足（rep 无 M7 写）同样在本地被拒。
    let err = rules::precheck_write(&rep_self, "M7", 'U', &rep_self.user_id, &rep_self.team_path)
        .unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);
}

#[test]
fn s9_a5_local_mask_parity() {
    let mut fx = fixture();
    let (rep_team, rep_b) = enable_same_team(&mut fx);
    let rep = fx.rep.clone();
    let viewer = fx.viewer.clone();
    let manager = fx.manager.clone();
    let admin = fx.admin.clone();

    let account = json!({
        "id": "01HX00000000000000000000A1",
        "name": "掩码客户",
        "tax_no": "91310000123456789X",
        "internal_note": "内部机密",
    });
    // rep 本人负责 + in_scope：税号尾 4、内部备注隐藏。
    let own = rules::mask_entity_json("account", account.clone(), &rep, &rep.user_id, "/root/a/");
    assert_eq!(
        rules::local_field_mode(&rep, "account", Field::AccountTaxNo, true, true),
        FieldMode::Tail4
    );
    assert_eq!(own["tax_no"], "********789X");
    assert!(own.get("internal_note").is_none());
    // 同 team 他人（team scope）：税号仍尾 4。
    let other = rules::mask_entity_json(
        "account",
        account.clone(),
        &rep_team,
        &rep_b.user_id,
        "/root/a/",
    );
    assert_eq!(other["tax_no"], "********789X");
    assert_eq!(
        rules::local_field_mode(&rep_team, "account", Field::AccountTaxNo, false, true),
        FieldMode::Tail4
    );
    // viewer 税号全掩码。
    let viewer_view = rules::mask_entity_json(
        "account",
        account.clone(),
        &viewer,
        &rep.user_id,
        "/root/a/",
    );
    assert_eq!(viewer_view["tax_no"], "********");
    assert_eq!(
        rules::local_field_mode(&viewer, "account", Field::AccountTaxNo, false, true),
        FieldMode::Masked
    );
    for actor in [&manager, &admin] {
        let full =
            rules::mask_entity_json("account", account.clone(), actor, &rep.user_id, "/root/a/");
        assert_eq!(full["tax_no"], "91310000123456789X");
        assert_eq!(full["internal_note"], "内部机密");
    }

    let contact =
        json!({"id": "01HX00000000000000000000A2", "name": "联系人", "mobile": "13800001234"});
    // rep 本人负责：手机全码；同 team 他人：尾 4。
    let own_contact = rules::mask_entity_json(
        "contact",
        contact.clone(),
        &rep_team,
        &rep_team.user_id,
        "/root/a/",
    );
    assert_eq!(own_contact["mobile"], "13800001234");
    assert_eq!(
        rules::local_field_mode(&rep_team, "contact", Field::ContactMobile, true, true),
        FieldMode::Full
    );
    let other_contact = rules::mask_entity_json(
        "contact",
        contact.clone(),
        &rep_team,
        &rep_b.user_id,
        "/root/a/",
    );
    assert_eq!(
        other_contact["mobile"], "********1234",
        "同 team 他人不得全码"
    );
    assert_eq!(
        rules::local_field_mode(&rep_team, "contact", Field::ContactMobile, false, true),
        FieldMode::Tail4
    );
    let viewer_contact = rules::mask_entity_json(
        "contact",
        contact.clone(),
        &viewer,
        &rep.user_id,
        "/root/a/",
    );
    assert_eq!(viewer_contact["mobile"], "********1234");

    // 商机金额：本人全码；同 team 他人/viewer 移除。
    let opp =
        json!({"id": "01HX00000000000000000000A3", "amount_cents": 123456, "currency": "CNY"});
    let rep_own = rules::mask_entity_json(
        "opportunity",
        opp.clone(),
        &rep_team,
        &rep_team.user_id,
        "/root/a/",
    );
    assert_eq!(rep_own["amount_cents"], 123456);
    let rep_other = rules::mask_entity_json(
        "opportunity",
        opp.clone(),
        &rep_team,
        &rep_b.user_id,
        "/root/a/",
    );
    assert!(rep_other.get("amount_cents").is_none());
    assert_eq!(
        rules::local_field_mode(
            &rep_team,
            "opportunity",
            Field::OpportunityAmount,
            false,
            true
        ),
        FieldMode::Hidden
    );
    let viewer_opp = rules::mask_entity_json(
        "opportunity",
        opp.clone(),
        &viewer,
        &rep.user_id,
        "/root/a/",
    );
    assert!(viewer_opp.get("amount_cents").is_none());

    // 合同金额：rep/viewer 一律隐藏（即使本人负责），manager/admin 可见。
    let contract =
        json!({"id": "01HX00000000000000000000A4", "amount_cents": 654321, "currency": "CNY"});
    for (actor, owner, label) in [
        (&rep_team, &rep_team.user_id, "rep"),
        (&viewer, &rep.user_id, "viewer"),
    ] {
        let masked =
            rules::mask_entity_json("contract", contract.clone(), actor, owner, "/root/a/");
        assert!(
            masked.get("amount_cents").is_none(),
            "{label} 不可见合同金额"
        );
    }
    assert_eq!(
        rules::local_field_mode(&manager, "contract", Field::ContractAmount, true, true),
        FieldMode::Full
    );
    let manager_contract = rules::mask_entity_json(
        "contract",
        contract.clone(),
        &manager,
        &rep.user_id,
        "/root/a/",
    );
    assert_eq!(manager_contract["amount_cents"], 654321);
    assert_eq!(
        rules::local_field_mode(&viewer, "contract", Field::ContractAmount, true, true),
        FieldMode::Hidden,
        "合同金额对 viewer 隐藏，与 owner 无关"
    );
}

#[test]
fn s9_a5_offline_cache_boundary() {
    let fx = fixture();
    let rep = fx.rep.clone();
    let raw = json!({
        "id": "01HX00000000000000000000B1",
        "name": "缓存边界客户",
        "tax_no": "91310000123456789X",
        "internal_note": "内部机密",
    });
    let trimmed = rules::mask_entity_json("account", raw.clone(), &rep, &rep.user_id, "/root/a/");
    assert!(
        trimmed.get("internal_note").is_none(),
        "不可见字段本地不存在"
    );
    assert_eq!(trimmed["tax_no"], "********789X");
    assert_eq!(trimmed["_hidden"], json!(["internal_note"]));
    assert_eq!(trimmed["_masked"], json!(["tax_no"]));

    // 只缓存已裁剪行：对缓存副本重复裁剪不会“还原”不可见字段，掩码值保持幂等。
    let re_trimmed =
        rules::mask_entity_json("account", trimmed.clone(), &rep, &rep.user_id, "/root/a/");
    assert!(re_trimmed.get("internal_note").is_none());
    assert_eq!(re_trimmed["tax_no"], trimmed["tax_no"]);
    assert_eq!(
        re_trimmed["_hidden"],
        json!(["internal_note"]),
        "重复裁剪不丢 hidden 标记"
    );

    // 不可见字段清单与读掩码口径一致（account.internal_note / 他人商机金额）。
    assert_eq!(
        rules::hidden_write_fields("account", &rep, &rep.user_id),
        &["internal_note"]
    );
    assert_eq!(
        rules::hidden_write_fields("opportunity", &rep, &fx.admin.user_id),
        &["amount_cents", "currency"]
    );
    assert_eq!(
        rules::hidden_write_fields("opportunity", &fx.admin, &fx.rep.user_id),
        &[] as &[&str]
    );
}

#[test]
fn s9_a5_hidden_write_ignored() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let (rep_team, rep_b) = enable_same_team(&mut fx);
    let account = insert_account(&mut fx, &rep_b, "同团队他人客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep_b, &account.id, OppStage::S1).unwrap();

    // rep(team) 改同团队他人商机金额：不可见字段静默忽略，不落库。
    let change = push_fields("opportunity", &opp, json!({"amount_cents": 999999}));
    let results = sync::push(&mut fx.db, &rep_team, &now, &[change]).unwrap();
    assert_eq!(results[0].status, PushStatus::Applied);
    assert_eq!(
        results[0].reason.as_deref(),
        Some("不可见字段已忽略"),
        "{:?}",
        results[0].reason
    );
    let amount: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT amount_cents FROM opportunity WHERE id=?1",
            [opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(amount, 10000, "不可见字段未落库");
    let (result, reason): (String, String) = fx
        .db
        .conn()
        .query_row(
            "SELECT result, COALESCE(reason,'') FROM audit_log WHERE entity_id=?1 AND action='update' ORDER BY at DESC, rowid DESC LIMIT 1",
            [opp.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(result, "denied", "忽略必须留 denied 审计：{reason}");
    assert!(reason.contains("不可见字段"), "{reason}");

    // 反例：viewer 写同一条商机金额，模块无 U → 整体拒绝且不落库。
    let change = push_fields("opportunity", &opp, json!({"amount_cents": 888888}));
    let results = sync::push(&mut fx.db, &fx.viewer, &now, &[change]).unwrap();
    assert_eq!(results[0].status, PushStatus::Rejected);
    let amount: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT amount_cents FROM opportunity WHERE id=?1",
            [opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(amount, 10000);
    let denied: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND result='denied'",
            [opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(denied >= 2, "viewer 越权写必须留 denied 审计");
}
