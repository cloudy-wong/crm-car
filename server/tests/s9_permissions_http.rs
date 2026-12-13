//! S9.A5 权限 / 掩码对齐（HTTP 侧验收）。
//!
//! 覆盖 `/auth/me` 统一快照、token 绑定 actor、rep/viewer 掩码、同团队他人手机尾 4、
//! 不可见字段写入忽略 + denied 审计、降权后下一次请求按新权限裁剪，以及
//! 本地快照判定与 server 返回的同口径对照。

mod common;

use axum::http::{Method, StatusCode};
use common::Ctx;
use crm_core::foundation::{sha256_hex, Id, Locale};
use crm_core::models::*;
use crm_core::rules::{self, Field, FieldMode};
use crm_core::store;
use serde_json::{json, Value};

fn set_account_fields(ctx: &Ctx, account: &Id, tax_no: &str, internal_note: &str) {
    let db = ctx.state.db.lock().unwrap();
    db.conn()
        .execute(
            "UPDATE account SET tax_no=?1, internal_note=?2 WHERE id=?3",
            rusqlite::params![tax_no, internal_note, account.as_str()],
        )
        .unwrap();
}

fn add_primary_contact(ctx: &Ctx, account: &Id, mobile: &str) -> Id {
    let id = Id::new();
    let db = ctx.state.db.lock().unwrap();
    db.conn()
        .execute(
            "INSERT INTO contact (id, account_id, name, mobile, is_primary, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
             VALUES (?1,?2,'主要联系人',?3,1,?4,'system',?4,'system',1,'system')",
            rusqlite::params![id.as_str(), account.as_str(), mobile, ctx.actors.now],
        )
        .unwrap();
    id
}

/// rep 角色改为 team scope，并把 rep_b 移入 team_a，构造“同 team 他人”。
fn enable_same_team(ctx: &Ctx) -> Actor {
    let db = ctx.state.db.lock().unwrap();
    db.conn()
        .execute("UPDATE role SET scope='team' WHERE code='rep'", [])
        .unwrap();
    db.conn()
        .execute(
            "UPDATE user SET team_id=?1 WHERE id=?2",
            rusqlite::params![
                ctx.actors.team_a.as_str(),
                ctx.actors.rep_b.user_id.as_str()
            ],
        )
        .unwrap();
    let user = store::load_user(db.conn(), &ctx.actors.rep_b.user_id).unwrap();
    store::actor_from_user(&user, "dev-rep_b")
}

fn change(
    change_id: &Id,
    entity: &str,
    entity_id: &Id,
    fields: Value,
    forged_actor: Option<&str>,
) -> Value {
    let mut body = json!({
        "change_id": change_id.as_str(),
        "entity": entity,
        "entity_id": entity_id.as_str(),
        "op": "upsert",
        "base_row_version": 1,
        "fields": fields,
        "base_fields": {},
    });
    if let Some(actor_id) = forged_actor {
        // 客户端自报 actor：必须被忽略（actor 只取 token）。
        body["actor_id"] = json!(actor_id);
        body["device_id"] = json!("forged-device");
    }
    body
}

async fn push(ctx: &Ctx, token: &str, change: Value) -> Value {
    let (status, body) = ctx
        .json(
            Method::POST,
            "/sync/changes",
            token,
            Some(json!({"base_seq": 0, "changes": [change]})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

fn actor_from_me(me: &Value, team_path: &str) -> Actor {
    Actor {
        user_id: Id::from_str_checked(me["id"].as_str().unwrap()).unwrap(),
        display_name: me["display_name"].as_str().unwrap_or("local").to_string(),
        role: RoleCode::parse(me["role"].as_str().unwrap()).unwrap(),
        scope: Scope::parse(me["scope"].as_str().unwrap()).unwrap(),
        team_id: Id::from_str_checked(me["team_id"].as_str().unwrap()).unwrap(),
        team_path: team_path.to_string(),
        device_id: "local-snapshot".into(),
        locale: Locale::ZhCn,
    }
}

fn team_path(ctx: &Ctx, team: &Id) -> String {
    let db = ctx.state.db.lock().unwrap();
    store::team_path(db.conn(), team).unwrap()
}

#[tokio::test]
async fn s9_a5_snapshot_me() {
    let ctx = Ctx::new();
    let rep_token = ctx.token("rep").await;
    let (status, rep_me) = ctx.json(Method::GET, "/auth/me", &rep_token, None).await;
    assert_eq!(status, StatusCode::OK);
    // A1–A4 既有字段不回归。
    assert_eq!(rep_me["id"], ctx.actors.rep.user_id.as_str());
    assert_eq!(rep_me["role"], "rep");
    assert_eq!(rep_me["scope"], "self");
    assert_eq!(rep_me["team_id"], ctx.actors.team_a.as_str());
    assert!(rep_me["locale"].is_string());
    assert!(rep_me["must_change_pwd"].is_boolean());
    // 新快照结构。
    assert_eq!(
        rep_me["permissions_epoch"], rep_me["identity_epoch"],
        "两个 epoch 同值"
    );
    assert!(rep_me["permissions_epoch"].as_i64().unwrap() >= 0);
    let permissions = &rep_me["permissions"];
    assert_eq!(
        permissions["modules_hash"].as_str().unwrap().len(),
        64,
        "modules_hash 为 sha256"
    );
    assert_eq!(
        permissions["modules_hash"],
        rules::modules_fingerprint(RoleCode::Rep)
    );
    let fields = &permissions["fields"];
    assert_eq!(fields["tax_no"], "tail4");
    assert_eq!(fields["mobile"], "owner_full_otherwise_tail4");
    assert_eq!(fields["amount"], "owner_full_otherwise_hidden");
    assert_eq!(fields["internal_note"], "hidden");
    assert_eq!(fields["internal_attachment"], "hidden");

    let viewer_token = ctx.token("viewer").await;
    let (_, viewer_me) = ctx.json(Method::GET, "/auth/me", &viewer_token, None).await;
    assert_eq!(viewer_me["permissions"]["fields"]["tax_no"], "masked");
    assert_eq!(viewer_me["permissions"]["fields"]["mobile"], "tail4");
    assert_eq!(viewer_me["permissions"]["fields"]["amount"], "hidden");
    assert_ne!(
        viewer_me["permissions"]["modules_hash"], rep_me["permissions"]["modules_hash"],
        "角色不同 modules_hash 不同"
    );

    let admin_token = ctx.token("admin").await;
    let (_, admin_me) = ctx.json(Method::GET, "/auth/me", &admin_token, None).await;
    assert_eq!(admin_me["permissions"]["fields"]["tax_no"], "full");
    assert_eq!(admin_me["permissions"]["fields"]["internal_note"], "full");
}

#[tokio::test]
async fn s9_a5_actor_self() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "token 绑定客户", AccountStatus::Active);
    let token = ctx.token("rep").await;
    let session_device: String = {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .query_row(
                "SELECT device_id FROM session WHERE access_hash=?1",
                [sha256_hex(token.as_bytes())],
                |r| r.get(0),
            )
            .unwrap()
    };

    let change_id = Id::new();
    let body = push(
        &ctx,
        &token,
        change(
            &change_id,
            "account",
            &account,
            json!({"name": "rep 自己改的名字"}),
            None,
        ),
    )
    .await;
    assert_eq!(body["results"][0]["status"], "applied", "{body}");

    let db = ctx.state.db.lock().unwrap();
    let (updated_by, name): (String, String) = db
        .conn()
        .query_row(
            "SELECT updated_by, name FROM account WHERE id=?1",
            [account.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        updated_by,
        rep.user_id.as_str(),
        "updated_by 必须是 token 用户"
    );
    assert_eq!(name, "rep 自己改的名字");

    let (audit_actor, audit_action): (String, String) = db
        .conn()
        .query_row(
            "SELECT actor_id, action FROM audit_log WHERE entity_id=?1 ORDER BY at DESC, rowid DESC LIMIT 1",
            [account.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        audit_actor,
        rep.user_id.as_str(),
        "审计 actor 必须是本人，不再固定 admin"
    );
    assert_eq!(audit_action, "update");

    let (log_device, log_at): (String, String) = db
        .conn()
        .query_row(
            "SELECT device_id, at FROM change_log ORDER BY seq DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        log_device, session_device,
        "change_log 绑定 token 的 session device"
    );
    assert!(!log_at.is_empty());
    assert_ne!(log_device, ctx.actors.admin.device_id);
}

#[tokio::test]
async fn s9_a5_actor_forged() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "伪造 actor 客户", AccountStatus::Active);
    let token = ctx.token("rep").await;

    let body = push(
        &ctx,
        &token,
        change(
            &Id::new(),
            "account",
            &account,
            json!({"name": "伪造 actor 被忽略"}),
            Some(ctx.actors.admin.user_id.as_str()),
        ),
    )
    .await;
    assert_eq!(body["results"][0]["status"], "applied", "{body}");

    let db = ctx.state.db.lock().unwrap();
    let (audit_actor, updated_by): (String, String) = db
        .conn()
        .query_row(
            "SELECT a.actor_id, b.updated_by FROM audit_log a JOIN account b ON b.id=a.entity_id
             WHERE a.entity_id=?1 AND a.action='update' ORDER BY a.rowid DESC LIMIT 1",
            [account.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        audit_actor,
        rep.user_id.as_str(),
        "body 伪造 actor_id 被忽略"
    );
    assert_eq!(updated_by, rep.user_id.as_str());
    let log_device: String = db
        .conn()
        .query_row(
            "SELECT device_id FROM change_log ORDER BY seq DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_ne!(log_device, "forged-device", "body 伪造 device_id 被忽略");
    assert!(log_device.starts_with("web-"), "{log_device}");
}

#[tokio::test]
async fn s9_a5_mask_rep() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "rep 本人客户", AccountStatus::Active);
    set_account_fields(&ctx, &account, "91310000123456789X", "内部机密");
    add_primary_contact(&ctx, &account, "13800001234");
    let token = ctx.token("rep").await;

    let (status, view) = ctx
        .json(
            Method::GET,
            &format!("/accounts/{}", account.as_str()),
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["tax_no"], "********789X", "rep 税号尾 4 位");
    assert!(view.get("internal_note").is_none(), "rep 不可见内部备注");
    assert!(view["_hidden"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "internal_note"));
    assert!(view["_masked"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "tax_no"));

    // 本人负责：手机全码（经导出主联系人路径验证，server 掩码口径）。
    let view_id = ctx.view(
        &rep.user_id,
        ViewScope::Private,
        json!(["name", "tax_no", "internal_note", "primary_contact_mobile"]),
        json!({}),
    );
    let (status, bytes) = ctx
        .call(
            Method::GET,
            &format!("/export/accounts.csv?view_id={}", view_id.as_str()),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let csv = String::from_utf8(bytes).unwrap();
    let row = csv
        .lines()
        .find(|line| line.contains("rep 本人客户"))
        .expect("导出必须包含本人客户")
        .to_string();
    assert!(row.contains("13800001234"), "本人手机应全码：{row}");
    assert!(row.contains("********789X"), "导出税号尾 4：{row}");
    assert!(!row.contains("内部机密"), "导出不得含内部备注：{row}");
}

#[tokio::test]
async fn s9_a5_mask_same_team() {
    let ctx = Ctx::new();
    let rep_b = enable_same_team(&ctx);
    let account = ctx.account(&rep_b, "同团队他人客户", AccountStatus::Active);
    set_account_fields(&ctx, &account, "91310000987654321X", "内部机密");
    add_primary_contact(&ctx, &account, "13900005678");
    let token = ctx.token("rep").await;

    let (status, view) = ctx
        .json(
            Method::GET,
            &format!("/accounts/{}", account.as_str()),
            &token,
            None,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "rep(team) 应能读同团队他人客户：{view}"
    );
    assert_eq!(view["tax_no"], "********321X", "同团队他人税号仍尾 4");
    assert!(view.get("internal_note").is_none());
    assert_eq!(view["_hidden"], json!(["internal_note"]));

    // 手机号：同团队他人必须尾 4，不得全码。
    let rep = ctx.actors.rep.clone();
    let view_id = ctx.view(
        &rep.user_id,
        ViewScope::Private,
        json!(["name", "primary_contact_mobile"]),
        json!({}),
    );
    let (status, bytes) = ctx
        .call(
            Method::GET,
            &format!("/export/accounts.csv?view_id={}", view_id.as_str()),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let csv = String::from_utf8(bytes).unwrap();
    let row = csv
        .lines()
        .find(|line| line.contains("同团队他人客户"))
        .expect("导出必须包含同团队客户")
        .to_string();
    assert!(row.contains("********5678"), "同团队他人手机尾 4：{row}");
    assert!(!row.contains("13900005678"), "同团队他人不得全码：{row}");
}

#[tokio::test]
async fn s9_a5_mask_viewer_denied() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "viewer 越权客户", AccountStatus::Active);
    let opp = add_opportunity(&ctx, &rep, &account);
    let viewer_token = ctx.token("viewer").await;

    // viewer 读：金额被移除。
    let (status, view) = ctx
        .json(
            Method::GET,
            &format!("/opportunities/{}", opp.as_str()),
            &viewer_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(view.get("amount_cents").is_none(), "viewer 不可见金额");
    assert!(view["_hidden"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "amount"));

    // viewer 写金额：server 最终裁决拒绝，不落库，留 denied 审计。
    let body = push(
        &ctx,
        &viewer_token,
        change(
            &Id::new(),
            "opportunity",
            &opp,
            json!({"amount_cents": 777777}),
            None,
        ),
    )
    .await;
    assert_eq!(body["results"][0]["status"], "rejected", "{body}");
    let db = ctx.state.db.lock().unwrap();
    let amount: i64 = db
        .conn()
        .query_row(
            "SELECT amount_cents FROM opportunity WHERE id=?1",
            [opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(amount, 10000, "viewer 写入不得落库");
    let (result, reason): (String, String) = db
        .conn()
        .query_row(
            "SELECT result, COALESCE(reason,'') FROM audit_log WHERE entity_id=?1 ORDER BY rowid DESC LIMIT 1",
            [opp.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(result, "denied");
    assert!(!reason.is_empty());
}

#[tokio::test]
async fn s9_a5_hidden_write_ignored() {
    let ctx = Ctx::new();
    let rep_b = enable_same_team(&ctx);
    let account = ctx.account(&rep_b, "同团队他人商机客户", AccountStatus::Active);
    let opp = add_opportunity(&ctx, &rep_b, &account);
    let token = ctx.token("rep").await;

    // rep(team) 写同团队他人商机金额：不可见字段静默忽略 + denied 审计，不落库。
    let body = push(
        &ctx,
        &token,
        change(
            &Id::new(),
            "opportunity",
            &opp,
            json!({"amount_cents": 999999}),
            None,
        ),
    )
    .await;
    assert_eq!(body["results"][0]["status"], "applied", "{body}");
    assert_eq!(body["results"][0]["reason"], "不可见字段已忽略", "{body}");
    let db = ctx.state.db.lock().unwrap();
    let amount: i64 = db
        .conn()
        .query_row(
            "SELECT amount_cents FROM opportunity WHERE id=?1",
            [opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(amount, 10000);
    let (result, reason): (String, String) = db
        .conn()
        .query_row(
            "SELECT result, COALESCE(reason,'') FROM audit_log WHERE entity_id=?1 AND action='update' ORDER BY rowid DESC LIMIT 1",
            [opp.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(result, "denied");
    assert!(reason.contains("不可见字段"), "{reason}");
}

#[tokio::test]
async fn s9_a5_epoch_refresh() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "降权即时客户", AccountStatus::Active);
    set_account_fields(&ctx, &account, "91310000123456789X", "内部机密");
    let token = ctx.token("rep").await;

    let (_, before_me) = ctx.json(Method::GET, "/auth/me", &token, None).await;
    let epoch_before = before_me["permissions_epoch"].as_i64().unwrap();
    assert_eq!(before_me["permissions"]["fields"]["tax_no"], "tail4");
    let hash_before = before_me["permissions"]["modules_hash"]
        .as_str()
        .unwrap()
        .to_string();
    let (_, before) = ctx
        .json(
            Method::GET,
            &format!("/accounts/{}", account.as_str()),
            &token,
            None,
        )
        .await;
    assert_eq!(before["tax_no"], "********789X");

    let admin_token = ctx.token("admin").await;
    let (status, changed) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/users/{}/permissions", rep.user_id.as_str()),
            &admin_token,
            Some(json!({"role_code": "viewer"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{changed}");

    // 快照立即变化：epoch 递增、字段能力位与模块指纹同步更新。
    let (_, after_me) = ctx.json(Method::GET, "/auth/me", &token, None).await;
    let epoch_after = after_me["permissions_epoch"].as_i64().unwrap();
    assert!(
        epoch_after > epoch_before,
        "{epoch_before} -> {epoch_after}"
    );
    assert_eq!(after_me["permissions_epoch"], after_me["identity_epoch"]);
    assert_eq!(after_me["role"], "viewer");
    assert_eq!(after_me["permissions"]["fields"]["tax_no"], "masked");
    assert_ne!(
        after_me["permissions"]["modules_hash"]
            .as_str()
            .unwrap()
            .to_string(),
        hash_before
    );

    // R-016：降权后下一次请求立即按新权限裁剪。
    let (status, after) = ctx
        .json(
            Method::GET,
            &format!("/accounts/{}", account.as_str()),
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after["tax_no"], "********", "下一次请求即全掩码");
    assert!(after.get("internal_note").is_none());
}

#[tokio::test]
async fn s9_a5_local_snapshot_consistency() {
    let ctx = Ctx::new();
    let rep_b = enable_same_team(&ctx);
    let other_account = ctx.account(&rep_b, "本地快照对照他人客户", AccountStatus::Active);
    set_account_fields(&ctx, &other_account, "91310000111122223X", "内部备注");
    let other_opp = add_opportunity(&ctx, &rep_b, &other_account);
    let own_account = ctx.account(
        &ctx.actors.rep,
        "本地快照对照本人客户",
        AccountStatus::Active,
    );
    set_account_fields(&ctx, &own_account, "91310000444455556X", "");
    let token = ctx.token("rep").await;
    let (_, me) = ctx.json(Method::GET, "/auth/me", &token, None).await;
    let team = team_path(&ctx, &ctx.actors.team_a);
    let local = actor_from_me(&me, &team);
    assert_eq!(local.role, RoleCode::Rep);
    assert_eq!(local.scope, Scope::Team);
    assert_eq!(
        me["permissions"]["modules_hash"],
        rules::modules_fingerprint(local.role)
    );

    // 同团队他人客户：本地判定 tax_no=Tail4 / internal_note=Hidden，与 server 返回一致。
    let (status, other) = ctx
        .json(
            Method::GET,
            &format!("/accounts/{}", other_account.as_str()),
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let is_owner = other["owner_id"].as_str() == Some(local.user_id.as_str());
    let in_scope = rules::scope_allows(
        &local,
        &Id::from_str_checked(other["owner_id"].as_str().unwrap()).unwrap(),
        &team,
    );
    assert!(!is_owner && in_scope);
    assert_eq!(
        rules::local_field_mode(&local, "account", Field::AccountTaxNo, is_owner, in_scope),
        FieldMode::Tail4
    );
    assert_eq!(other["tax_no"], rules::mask_tail4("91310000111122223X"));
    assert_eq!(
        rules::local_field_mode(
            &local,
            "account",
            Field::AccountInternalNote,
            is_owner,
            in_scope
        ),
        FieldMode::Hidden
    );
    assert!(other.get("internal_note").is_none());

    // 同团队他人商机：本地判定 Hidden，server 不返回金额。
    let (status, opp_view) = ctx
        .json(
            Method::GET,
            &format!("/opportunities/{}", other_opp.as_str()),
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        rules::local_field_mode(
            &local,
            "opportunity",
            Field::OpportunityAmount,
            false,
            in_scope
        ),
        FieldMode::Hidden
    );
    assert!(opp_view.get("amount_cents").is_none());

    // 本人客户：本地 Full / Tail4 与 server 一致。
    let (status, own) = ctx
        .json(
            Method::GET,
            &format!("/accounts/{}", own_account.as_str()),
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let own_owner = Id::from_str_checked(own["owner_id"].as_str().unwrap()).unwrap();
    let own_in_scope = rules::scope_allows(&local, &own_owner, &team);
    assert_eq!(
        rules::local_field_mode(&local, "account", Field::AccountTaxNo, true, own_in_scope),
        FieldMode::Tail4
    );
    assert_eq!(own["tax_no"], rules::mask_tail4("91310000444455556X"));

    // 快照本身可直接用于维护本地能力位：字段位与角色匹配。
    assert_eq!(
        me["permissions"]["fields"]["mobile"],
        "owner_full_otherwise_tail4"
    );
    assert_eq!(me["permissions"]["fields"]["internal_attachment"], "hidden");
}

fn add_opportunity(ctx: &Ctx, owner: &Actor, account: &Id) -> Id {
    let id = Id::new();
    let db = ctx.state.db.lock().unwrap();
    db.conn()
        .execute(
            "INSERT INTO opportunity (id, code, name, account_id, stage, amount_cents, currency, probability, expected_close_date, owner_id, team_id, source, stage_entered_at, stage_weight, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
             VALUES (?1,?2,'权限商机',?3,'S1',10000,'CNY',50,'2026-07-01',?4,?5,'自建',?6,75,?6,?4,?6,?4,1,?7)",
            rusqlite::params![
                id.as_str(),
                format!("OPP-{}", &id.as_str()[18..]),
                account.as_str(),
                owner.user_id.as_str(),
                owner.team_id.as_str(),
                ctx.actors.now,
                owner.device_id
            ],
        )
        .unwrap();
    id
}
