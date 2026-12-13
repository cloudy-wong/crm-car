//! S9.A1 用户管理 API 验收：正反例、审计、last-admin、幂等、投影、迁移可逆。
//!
//! 测试用固定时钟与 `common::Ctx` 夹具；孤立用例允许直接读写 DB。

mod common;

use axum::http::{Method, StatusCode};
use common::Ctx;
use crm_core::store::Db;
use crm_core::testkit::test_key;
use serde_json::{json, Value};

fn parse(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or(Value::Null)
}

fn role_id(ctx: &Ctx, code: &str) -> String {
    let db = ctx.state.db.lock().unwrap();
    db.conn()
        .query_row(
            "SELECT id FROM role WHERE code=?1 AND deleted_at IS NULL",
            [code],
            |r| r.get(0),
        )
        .unwrap()
}

fn user_count(ctx: &Ctx, login: &str) -> i64 {
    let db = ctx.state.db.lock().unwrap();
    db.conn()
        .query_row(
            "SELECT count(*) FROM user WHERE login=?1 AND deleted_at IS NULL",
            [login],
            |r| r.get(0),
        )
        .unwrap()
}

fn user_status(ctx: &Ctx, id: &str) -> String {
    let db = ctx.state.db.lock().unwrap();
    db.conn()
        .query_row("SELECT status FROM user WHERE id=?1", [id], |r| r.get(0))
        .unwrap()
}

async fn create_payload(
    ctx: &Ctx,
    token: &str,
    login: &str,
    role: &str,
    team: &str,
) -> (StatusCode, Value) {
    ctx.json(
        Method::POST,
        "/admin/users",
        token,
        Some(json!({
            "login": login,
            "display_name": format!("显示名-{login}"),
            "email": format!("{login}@example.com"),
            "role_id": role,
            "team_id": team,
        })),
    )
    .await
}

fn encode_cursor(raw: &str) -> String {
    raw.replace('|', "%7C")
}

// ---------------------------------------------------------------------------
// 建号 / 重复 / 越权
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_a1_create_ok() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let rep_role = role_id(&ctx, "rep");
    let (status, body) =
        create_payload(&ctx, &token, "s9rep", &rep_role, ctx.actors.team_a.as_str()).await;
    assert_eq!(status, StatusCode::CREATED, "建号应 201");
    let temp = body["temp_password"].as_str().unwrap().to_string();
    assert_eq!(temp.chars().count(), 16, "临时密码长度 16");
    assert!(temp.chars().any(|c| c.is_ascii_uppercase()));
    assert!(temp.chars().any(|c| c.is_ascii_lowercase()));
    assert!(temp.chars().any(|c| c.is_ascii_digit()));
    assert_eq!(body["must_change_pwd"], true);
    let uid = body["user"]["id"].as_str().unwrap().to_string();
    assert_eq!(body["user"]["login"], "s9rep");
    assert_eq!(body["user"]["status"], "active");
    assert_eq!(body["user"]["role_code"], "rep");
    assert!(body["user"].get("password_hash").is_none(), "投影不含 hash");

    {
        let db = ctx.state.db.lock().unwrap();
        let (must, hash, algo): (i64, String, String) = db
            .conn()
            .query_row(
                "SELECT must_change_pwd, password_hash, password_algo FROM user WHERE id=?1",
                [&uid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(must, 1, "首登必须改密");
        assert_eq!(algo, "argon2id");
        assert!(hash.starts_with("$argon2id$"), "口令以 Argon2id 存储");
        assert_ne!(hash, temp, "不得存明文");
        let history: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM password_history WHERE user_id=?1",
                [&uid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(history, 1, "建号写 password_history");
        let audits: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE action='create' AND entity_type='user' AND entity_id=?1 AND result='success'",
                [&uid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audits, 1, "建号写 create 审计");
        let changes: String = db
            .conn()
            .query_row(
                "SELECT field_changes FROM audit_log WHERE action='create' AND entity_id=?1",
                [&uid],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!changes.contains(&temp), "审计不含密码明文");
        let user_epoch: i64 = db
            .conn()
            .query_row(
                "SELECT epoch FROM cache_epoch WHERE key=?1",
                [format!("identity:user:{uid}")],
                |r| r.get(0),
            )
            .unwrap();
        let global_epoch: i64 = db
            .conn()
            .query_row(
                "SELECT epoch FROM cache_epoch WHERE key='identity:global'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(user_epoch >= 1);
        assert!(global_epoch >= 1);
    }

    let (status, login) = ctx.login("s9rep", &temp).await;
    assert_eq!(status, StatusCode::OK, "临时密码可登录");
    assert_eq!(login["must_change_pwd"], true);
}

#[tokio::test]
async fn s9_a1_create_denied() {
    let ctx = Ctx::new();
    let rep_token = ctx.token("rep").await;
    let rep_role = role_id(&ctx, "rep");
    let before = user_count(&ctx, "s9denied");
    let (status, body) = create_payload(
        &ctx,
        &rep_token,
        "s9denied",
        &rep_role,
        ctx.actors.team_a.as_str(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "非 admin 建号 403");
    assert_eq!(body["error"], "DENIED");
    assert_eq!(body["details"]["reason"], "DENIED");
    assert_eq!(user_count(&ctx, "s9denied"), before, "未创建用户");

    let (status, body) = ctx
        .json(Method::GET, "/admin/users", &rep_token, None)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "非 admin 列用户 403");
    assert_eq!(body["details"]["reason"], "DENIED");

    let (denied, actor_ok): (i64, i64) = {
        let db = ctx.state.db.lock().unwrap();
        let denied = db
            .conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE result='denied' AND action='permission_change' AND entity_type='user' AND actor_id=?1",
                [ctx.actors.rep.user_id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        let actor_ok = db
            .conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE result='denied' AND actor_id=?1 AND reason='DENIED'",
                [ctx.actors.rep.user_id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        (denied, actor_ok)
    };
    assert!(denied >= 2, "两次越权均写 denied 审计");
    assert!(actor_ok >= 2, "denied reason=DENIED");
}

#[tokio::test]
async fn s9_a1_dup_login() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let rep_role = role_id(&ctx, "rep");
    let team = ctx.actors.team_a.as_str();
    let (status, _) = create_payload(&ctx, &token, "s9dup", &rep_role, team).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(user_count(&ctx, "s9dup"), 1);

    let (status, body) = create_payload(&ctx, &token, "s9dup", &rep_role, team).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "VALIDATION");
    assert_eq!(body["details"]["reason"], "E_DUP_LOGIN");
    assert_eq!(user_count(&ctx, "s9dup"), 1, "只有一行");

    let (status, body) = ctx
        .json(
            Method::POST,
            "/admin/users",
            &token,
            Some(json!({
                "login": "s9dup2",
                "display_name": "重复邮箱",
                "email": "s9dup@example.com",
                "role_id": rep_role,
                "team_id": team,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["details"]["reason"], "E_DUP_EMAIL");
    assert_eq!(user_count(&ctx, "s9dup2"), 0);
}

// ---------------------------------------------------------------------------
// last-admin / owner 保护
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_a1_last_admin_disable() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let admin_id = ctx.actors.admin.user_id.as_str().to_string();
    let manager_role = role_id(&ctx, "manager");

    let (status, body) = ctx
        .json(
            Method::POST,
            &format!("/admin/users/{admin_id}/status"),
            &token,
            Some(json!({"status": "disabled"})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "CONFLICT");
    assert_eq!(body["details"]["reason"], "E_LAST_ADMIN");

    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/users/{admin_id}"),
            &token,
            Some(json!({"role_id": manager_role})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "降级最后 admin 拒绝");
    assert_eq!(body["details"]["reason"], "E_LAST_ADMIN");

    let (status, body) = ctx
        .json(
            Method::DELETE,
            &format!("/admin/users/{admin_id}"),
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "删除最后 admin 拒绝");
    assert_eq!(body["details"]["reason"], "E_LAST_ADMIN");

    assert_eq!(user_status(&ctx, &admin_id), "active", "状态不变");
    let deleted: Option<String> = {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .query_row(
                "SELECT deleted_at FROM user WHERE id=?1",
                [&admin_id],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert!(deleted.is_none(), "未软删");
    let denied: i64 = {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE action='permission_change' AND entity_type='user' AND entity_id=?1 AND result='denied' AND reason='E_LAST_ADMIN'",
                [&admin_id],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(denied, 3, "三次拒绝各写一条 denied 审计");
}

#[tokio::test]
async fn s9_a1_last_admin_ok() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let admin_role = role_id(&ctx, "admin");
    let (status, body) = create_payload(
        &ctx,
        &token,
        "s9admin2",
        &admin_role,
        ctx.actors.team_root.as_str(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let second = body["user"]["id"].as_str().unwrap().to_string();

    let (_, me_before) = ctx.json(Method::GET, "/auth/me", &token, None).await;
    let before = me_before["permissions_epoch"].as_i64().unwrap();

    let (status, body) = ctx
        .json(
            Method::POST,
            &format!("/admin/users/{second}/status"),
            &token,
            Some(json!({"status": "disabled"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "两个 admin 时可禁用其一");
    assert_eq!(body["user"]["status"], "disabled");
    let epoch = body["permissions_epoch"].as_i64().unwrap();
    assert!(epoch > before, "permissions_epoch 递增");
    assert_eq!(user_status(&ctx, &second), "disabled");
    assert_eq!(
        user_status(&ctx, ctx.actors.admin.user_id.as_str()),
        "active",
        "原 admin 仍 active"
    );
}

#[tokio::test]
async fn s9_a1_last_admin_permissions_route() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let admin_id = ctx.actors.admin.user_id.as_str().to_string();

    // 旧路由（PATCH /admin/users/:id/permissions）不得绕过 last-admin 保护。
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/users/{admin_id}/permissions"),
            &token,
            Some(json!({"role_code": "rep"})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "唯一 admin 不能被旧路由降级");
    assert_eq!(body["error"], "CONFLICT");
    assert_eq!(body["details"]["reason"], "E_LAST_ADMIN");
    {
        let db = ctx.state.db.lock().unwrap();
        let role: String = db
            .conn()
            .query_row(
                "SELECT r.code FROM user u JOIN role r ON r.id=u.role_id WHERE u.id=?1",
                [&admin_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(role, "admin", "拒绝后角色不变");
        let denied: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE action='permission_change' AND entity_type='user' AND entity_id=?1 AND result='denied' AND reason='E_LAST_ADMIN'",
                [&admin_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(denied, 1, "写 denied 审计");
    }

    // 非 admin 调旧路由：403 + details.reason=DENIED，并写 denied 审计。
    let rep_token = ctx.token("rep").await;
    let rep_id = ctx.actors.rep.user_id.as_str().to_string();
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/users/{rep_id}/permissions"),
            &rep_token,
            Some(json!({"role_code": "viewer"})),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "DENIED");
    assert_eq!(body["details"]["reason"], "DENIED");
    {
        let db = ctx.state.db.lock().unwrap();
        let denied: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE action='permission_change' AND entity_type='user' AND actor_id=?1 AND result='denied' AND reason='DENIED'",
                [rep_id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert!(denied >= 1, "越权写 denied 审计");
    }

    // 两个 active admin 时旧路由可正常降级其一。
    let admin_role = role_id(&ctx, "admin");
    let (status, created) = create_payload(
        &ctx,
        &token,
        "s9admin4",
        &admin_role,
        ctx.actors.team_root.as_str(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let second = created["user"]["id"].as_str().unwrap().to_string();
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/users/{second}/permissions"),
            &token,
            Some(json!({"role_code": "rep"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "两个 admin 时允许降级其一");
    assert_eq!(body["role"], "rep");
    {
        let db = ctx.state.db.lock().unwrap();
        let role: String = db
            .conn()
            .query_row(
                "SELECT r.code FROM user u JOIN role r ON r.id=u.role_id WHERE u.id=?1",
                [&second],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(role, "rep");
    }
}

#[tokio::test]
async fn s9_a1_disable_active_owner() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let rep = ctx.actors.rep.clone();
    let rep_id = rep.user_id.as_str().to_string();
    let account = ctx.account(
        &rep,
        "S9 未终结客户",
        crm_core::models::AccountStatus::Active,
    );
    {
        let db = ctx.state.db.lock().unwrap();
        let opp = crm_core::Id::new();
        db.conn()
            .execute(
                "INSERT INTO opportunity (id, code, name, account_id, stage, amount_cents, currency, probability, expected_close_date, owner_id, team_id, source, stage_entered_at, stage_weight, created_at, created_by, updated_at, updated_by, row_version, origin_device_id) VALUES (?1,?2,'S9 商机',?3,'S2',10000,'CNY',50,'2026-07-01',?4,?5,'自建',?6,?7,?6,?4,?6,?4,1,?8)",
                rusqlite::params![opp.as_str(), format!("OPP-{}", &opp.as_str()[18..]), account.as_str(), rep_id, rep.team_id.as_str(), ctx.actors.now, 75, rep.device_id],
            )
            .unwrap();
        let task = crm_core::Id::new();
        db.conn()
            .execute(
                "INSERT INTO task (id, title, type, due_at, status, urgency, owner_id, related_type, related_id, source, created_at, updated_at, created_by, updated_by, row_version, origin_device_id) VALUES (?1,'S9 任务','回访',?2,'open','normal',?3,'account',?4,'手工',?5,?5,?3,?3,1,?6)",
                rusqlite::params![task.as_str(), ctx.actors.now, rep_id, account.as_str(), ctx.actors.now, rep.device_id],
            )
            .unwrap();
    }

    let (status, body) = ctx
        .json(
            Method::POST,
            &format!("/admin/users/{rep_id}/status"),
            &token,
            Some(json!({"status": "disabled"})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["details"]["reason"], "E_OWNER_HAS_ACTIVE_RECORDS");
    assert_eq!(body["details"]["counts"]["accounts"], 1);
    assert_eq!(body["details"]["counts"]["opportunities"], 1);
    assert_eq!(body["details"]["counts"]["tasks"], 1);
    assert_eq!(user_status(&ctx, &rep_id), "active", "禁用被拒后状态不变");
    {
        let db = ctx.state.db.lock().unwrap();
        let denied: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE action='permission_change' AND entity_type='user' AND entity_id=?1 AND result='denied' AND reason='E_OWNER_HAS_ACTIVE_RECORDS'",
                [&rep_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(denied, 1);
    }

    // 反例之后的正例：转出/软删未终结记录后可禁用。
    {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .execute(
                "UPDATE account SET deleted_at=?2 WHERE owner_id=?1",
                rusqlite::params![rep_id, ctx.actors.now],
            )
            .unwrap();
        db.conn()
            .execute(
                "UPDATE opportunity SET deleted_at=?2 WHERE owner_id=?1",
                rusqlite::params![rep_id, ctx.actors.now],
            )
            .unwrap();
        db.conn()
            .execute(
                "UPDATE task SET deleted_at=?2 WHERE owner_id=?1",
                rusqlite::params![rep_id, ctx.actors.now],
            )
            .unwrap();
    }
    let (status, body) = ctx
        .json(
            Method::POST,
            &format!("/admin/users/{rep_id}/status"),
            &token,
            Some(json!({"status": "disabled"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user"]["status"], "disabled");
}

// ---------------------------------------------------------------------------
// 重置 / 会话 / 设备
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_a1_reset_revoke() {
    let ctx = Ctx::new();
    let rep_token = ctx.token("rep").await;
    let rep_id = ctx.actors.rep.user_id.as_str().to_string();
    let (status, device) = ctx
        .json(
            Method::POST,
            "/sync/devices",
            &rep_token,
            Some(json!({"name": "s9-device", "platform": "linux"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let device_token = device["token"].as_str().unwrap().to_string();
    let device_id = device["device_id"].as_str().unwrap().to_string();

    let admin = ctx.token("admin").await;
    let (status, body) = ctx
        .json(
            Method::POST,
            &format!("/admin/users/{rep_id}/reset-password"),
            &admin,
            Some(json!({})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let temp = body["temp_password"].as_str().unwrap().to_string();
    assert_eq!(temp.chars().count(), 16);
    assert_eq!(body["must_change_pwd"], true);
    assert!(body["revoked_sessions"].as_i64().unwrap() >= 1);

    let (status, body) = ctx
        .call(Method::GET, "/accounts", Some(&rep_token), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "旧 session 立即失效");
    assert_eq!(parse(&body)["details"]["reason"], "E_SESSION_REVOKED");

    let (status, body) = ctx
        .call(Method::GET, "/accounts", Some(&device_token), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "旧设备令牌立即失效");
    assert_eq!(parse(&body)["details"]["reason"], "E_SESSION_REVOKED");

    {
        let db = ctx.state.db.lock().unwrap();
        let sessions: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM session WHERE user_id=?1 AND revoked_at IS NULL",
                [&rep_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(sessions, 0, "全部 session 已吊销");
        let revoked_device: Option<String> = db
            .conn()
            .query_row(
                "SELECT revoked_at FROM device WHERE id=?1",
                [&device_id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(revoked_device.is_some(), "设备已吊销");
        let audit: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE action='permission_change' AND entity_type='user' AND entity_id=?1 AND result='success'",
                [&rep_id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(audit >= 1, "重置密码写审计");
    }

    let (status, login) = ctx.login("rep", &temp).await;
    assert_eq!(status, StatusCode::OK, "临时密码可登录");
    assert_eq!(login["must_change_pwd"], true);
}

#[tokio::test]
async fn s9_a1_revoke_device() {
    let ctx = Ctx::new();
    let rep_token = ctx.token("rep").await;
    let rep_id = ctx.actors.rep.user_id.as_str().to_string();
    let (_, device) = ctx
        .json(
            Method::POST,
            "/sync/devices",
            &rep_token,
            Some(json!({"name": "s9-revoke", "platform": "linux"})),
        )
        .await;
    let device_id = device["device_id"].as_str().unwrap().to_string();
    let device_token = device["token"].as_str().unwrap().to_string();

    let admin = ctx.token("admin").await;
    let (status, body) = ctx
        .json(
            Method::DELETE,
            &format!("/admin/users/{rep_id}/devices/{device_id}"),
            &admin,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["revoked"], 1);
    {
        let db = ctx.state.db.lock().unwrap();
        let revoked: Option<String> = db
            .conn()
            .query_row(
                "SELECT revoked_at FROM device WHERE id=?1",
                [&device_id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(revoked.is_some(), "revoked_at 已写");
        let audit: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE action='permission_change' AND entity_type='device' AND entity_id=?1 AND result='success'",
                [&device_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audit, 1);
    }

    let (status, body) = ctx
        .json(
            Method::DELETE,
            &format!("/admin/users/{rep_id}/devices/{device_id}"),
            &admin,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "重复撤销 404");
    assert_eq!(body["details"]["reason"], "E_DEVICE_NOT_FOUND");

    let (status, _body) = ctx
        .call(Method::GET, "/accounts", Some(&device_token), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 跨用户设备：manager 的设备不能从 rep 路径撤销。
    let manager_token = ctx.token("manager").await;
    let (_, other) = ctx
        .json(
            Method::POST,
            "/sync/devices",
            &manager_token,
            Some(json!({"name": "s9-other", "platform": "linux"})),
        )
        .await;
    let other_device = other["device_id"].as_str().unwrap().to_string();
    let (status, body) = ctx
        .json(
            Method::DELETE,
            &format!("/admin/users/{rep_id}/devices/{other_device}"),
            &admin,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "跨用户撤销 404");
    assert_eq!(body["details"]["reason"], "E_DEVICE_NOT_FOUND");
}

#[tokio::test]
async fn s9_a1_unlock() {
    let ctx = Ctx::new();
    let rep_id = ctx.actors.rep.user_id.as_str().to_string();
    {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .execute(
                "UPDATE user SET status='locked', failed_attempts=5, locked_until='2099-01-01T00:00:00Z' WHERE id=?1",
                [&rep_id],
            )
            .unwrap();
    }
    let admin = ctx.token("admin").await;
    let (status, body) = ctx
        .json(
            Method::POST,
            &format!("/admin/users/{rep_id}/unlock"),
            &admin,
            Some(json!({})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user"]["status"], "active");
    {
        let db = ctx.state.db.lock().unwrap();
        let (status, attempts, until): (String, i64, Option<String>) = db
            .conn()
            .query_row(
                "SELECT status, failed_attempts, locked_until FROM user WHERE id=?1",
                [&rep_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(status, "active");
        assert_eq!(attempts, 0);
        assert!(until.is_none());
        let audit: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE action='permission_change' AND entity_type='user' AND entity_id=?1 AND result='success'",
                [&rep_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audit, 1);
    }

    let missing = crm_core::Id::new();
    let (status, body) = ctx
        .json(
            Method::POST,
            &format!("/admin/users/{missing}/unlock"),
            &admin,
            Some(json!({})),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["details"]["reason"], "E_USER_NOT_FOUND");
}

// ---------------------------------------------------------------------------
// 列表 / 审计 / 角色
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_a1_list_filter() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let rep_role = role_id(&ctx, "rep");
    let viewer_role = role_id(&ctx, "viewer");
    let (s, _) = create_payload(&ctx, &token, "alpha", &rep_role, ctx.actors.team_a.as_str()).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _) = create_payload(&ctx, &token, "beta", &rep_role, ctx.actors.team_b.as_str()).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, gamma) = create_payload(
        &ctx,
        &token,
        "gamma",
        &viewer_role,
        ctx.actors.team_a.as_str(),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let gamma_id = gamma["user"]["id"].as_str().unwrap().to_string();

    let (status, body) = ctx
        .json(Method::GET, "/admin/users?q=alpha", &token, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["login"], "alpha");
    assert!(items[0].get("password_hash").is_none());

    let (status, body) = ctx
        .json(
            Method::GET,
            &format!("/admin/users?team_id={}&q=beta", ctx.actors.team_b.as_str()),
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 1);

    let (status, _) = ctx
        .json(
            Method::POST,
            &format!("/admin/users/{gamma_id}/status"),
            &token,
            Some(json!({"status": "disabled"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = ctx
        .json(
            Method::GET,
            "/admin/users?status=disabled&q=gamma",
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 1);

    let (status, body) = ctx
        .json(Method::GET, "/admin/users?limit=2", &token, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 2);
    let cursor = body["next_cursor"].as_str().unwrap().to_string();
    let (status, page2) = ctx
        .json(
            Method::GET,
            &format!("/admin/users?limit=2&cursor={}", encode_cursor(&cursor)),
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_str().unwrap())
        .collect();
    for item in page2["items"].as_array().unwrap() {
        assert!(!ids.contains(&item["id"].as_str().unwrap()), "分页不重复");
    }

    let (status, body) = ctx
        .json(Method::GET, "/admin/users?status=bogus", &token, None)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "VALIDATION");
}

#[tokio::test]
async fn s9_a1_audit_query() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let rep_role = role_id(&ctx, "rep");
    let (status, created) = create_payload(
        &ctx,
        &token,
        "audited",
        &rep_role,
        ctx.actors.team_a.as_str(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let uid = created["user"]["id"].as_str().unwrap().to_string();
    let admin_id = ctx.actors.admin.user_id.as_str().to_string();

    // 触发一条 denied 审计。
    let (status, _) = ctx
        .json(
            Method::POST,
            &format!("/admin/users/{admin_id}/status"),
            &token,
            Some(json!({"status": "disabled"})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, body) = ctx
        .json(
            Method::GET,
            "/admin/audit?action=create&entity_type=user&limit=10",
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    assert!(!items.is_empty());
    assert!(items
        .iter()
        .all(|i| i["action"] == "create" && i["entity_type"] == "user"));
    assert!(items.iter().any(|i| i["entity_id"] == uid));

    let (status, body) = ctx
        .json(
            Method::GET,
            &format!("/admin/audit?actor_id={admin_id}&action=permission_change&limit=20"),
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    assert!(!items.is_empty());
    assert!(items.iter().all(|i| i["actor_id"] == admin_id));
    assert!(items
        .iter()
        .any(|i| i["result"] == "denied" && i["reason"] == "E_LAST_ADMIN"));

    let (status, body) = ctx
        .json(
            Method::GET,
            "/admin/audit?from=2099-01-01T00:00:00Z",
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 0);

    let (status, body) = ctx
        .json(
            Method::GET,
            "/admin/audit?entity_type=user&limit=1",
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let cursor = body["next_cursor"].as_str().unwrap().to_string();
    assert!(!cursor.is_empty());
    let first_id = body["items"][0]["id"].as_str().unwrap().to_string();
    let (status, page2) = ctx
        .json(
            Method::GET,
            &format!(
                "/admin/audit?entity_type=user&limit=1&cursor={}",
                encode_cursor(&cursor)
            ),
            &token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(page2["items"][0]["id"], first_id);

    let rep_token = ctx.token("rep").await;
    let (status, _) = ctx
        .json(Method::GET, "/admin/audit", &rep_token, None)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn s9_a1_roles_readonly() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let (status, body) = ctx.json(Method::GET, "/admin/roles", &token, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 5);
    for code in ["admin", "director", "manager", "rep", "viewer"] {
        assert!(items.iter().any(|i| i["code"] == code), "缺少角色 {code}");
    }
    for item in items {
        for key in ["id", "code", "name", "scope", "is_system"] {
            assert!(item.get(key).is_some(), "角色缺字段 {key}");
        }
    }
    let role_count = items.len();
    let first = items[0]["id"].as_str().unwrap().to_string();

    let (status, _) = ctx
        .json(
            Method::POST,
            "/admin/roles",
            &token,
            Some(json!({"code": "admin", "name": "x", "scope": "all"})),
        )
        .await;
    assert!(status.is_client_error(), "角色无写路由：{status}");
    assert_ne!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/roles/{first}"),
            &token,
            Some(json!({"name": "x"})),
        )
        .await;
    assert!(status.is_client_error(), "角色无写路由：{status}");
    let count_now = {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .query_row("SELECT count(*) FROM role", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    assert_eq!(count_now as usize, role_count);

    let rep_token = ctx.token("rep").await;
    let (status, _) = ctx
        .json(Method::GET, "/admin/roles", &rep_token, None)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

// ---------------------------------------------------------------------------
// 团队
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_a1_team_cycle() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let root = ctx.actors.team_root.as_str().to_string();
    let (status, a) = ctx
        .json(
            Method::POST,
            "/admin/teams",
            &token,
            Some(json!({"name": "S9-C1", "parent_id": root})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let a_id = a["team"]["id"].as_str().unwrap().to_string();
    let a_path = a["path"].as_str().unwrap().to_string();
    let (status, b) = ctx
        .json(
            Method::POST,
            "/admin/teams",
            &token,
            Some(json!({"name": "S9-C2", "parent_id": a_id})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let b_id = b["team"]["id"].as_str().unwrap().to_string();

    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/teams/{a_id}"),
            &token,
            Some(json!({"parent_id": b_id})),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["details"]["reason"], "E_TEAM_CYCLE");

    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/teams/{a_id}"),
            &token,
            Some(json!({"parent_id": a_id})),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["details"]["reason"], "E_TEAM_CYCLE");

    {
        let db = ctx.state.db.lock().unwrap();
        let (parent, path): (String, String) = db
            .conn()
            .query_row(
                "SELECT parent_id, path FROM team WHERE id=?1",
                [&a_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(parent, root);
        assert_eq!(path, a_path, "环拒绝后路径不变");
    }
}

#[tokio::test]
async fn s9_a1_team_depth() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let mut parent = ctx.actors.team_root.as_str().to_string();
    let mut ids = Vec::new();
    for i in 2..=5 {
        let (status, body) = ctx
            .json(
                Method::POST,
                "/admin/teams",
                &token,
                Some(json!({"name": format!("S9-D{i}"), "parent_id": parent})),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "建第 {i} 层");
        let id = body["team"]["id"].as_str().unwrap().to_string();
        assert_eq!(body["team"]["depth"], i);
        parent = id.clone();
        ids.push(id);
    }
    let (status, body) = ctx
        .json(
            Method::POST,
            "/admin/teams",
            &token,
            Some(json!({"name": "S9-D6", "parent_id": parent})),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "第 6 层拒绝");
    assert_eq!(body["details"]["reason"], "E_TEAM_DEPTH");

    // 移动整棵子树也不能超深：X(1) + Y(2) 移到 D4(4) → Y 变第 6 层。
    let (status, x) = ctx
        .json(
            Method::POST,
            "/admin/teams",
            &token,
            Some(json!({"name": "S9-X"})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let x_id = x["team"]["id"].as_str().unwrap().to_string();
    let (status, _) = ctx
        .json(
            Method::POST,
            "/admin/teams",
            &token,
            Some(json!({"name": "S9-Y", "parent_id": x_id})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let d4 = ids[2].clone();
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/teams/{x_id}"),
            &token,
            Some(json!({"parent_id": d4})),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["details"]["reason"], "E_TEAM_DEPTH");
}

#[tokio::test]
async fn s9_a1_team_has_users() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let team_a = ctx.actors.team_a.as_str().to_string();

    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/teams/{team_a}"),
            &token,
            Some(json!({"active": false})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["details"]["reason"], "E_TEAM_HAS_USERS");
    assert!(body["details"]["counts"]["users"].as_i64().unwrap() >= 1);

    let root = ctx.actors.team_root.as_str().to_string();
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/teams/{root}"),
            &token,
            Some(json!({"active": false})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body["details"]["counts"]["children"].as_i64().unwrap() >= 1);

    {
        let db = ctx.state.db.lock().unwrap();
        let denied: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE action='update' AND entity_type='team' AND result='denied' AND reason='E_TEAM_HAS_USERS'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(denied, 2);
    }

    let (status, empty) = ctx
        .json(
            Method::POST,
            "/admin/teams",
            &token,
            Some(json!({"name": "S9-Empty"})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let empty_id = empty["team"]["id"].as_str().unwrap().to_string();
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/teams/{empty_id}"),
            &token,
            Some(json!({"active": false})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "空团队可停用");
    assert_eq!(body["team"]["active"], false);
}

// ---------------------------------------------------------------------------
// 幂等 / 投影 / 首登改密 / 错误码
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_a1_idempotent() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let rep_role = role_id(&ctx, "rep");
    let body = json!({
        "login": "idem",
        "display_name": "幂等用户",
        "email": "idem@example.com",
        "role_id": rep_role,
        "team_id": ctx.actors.team_a.as_str(),
    });
    let headers = vec![
        ("authorization".to_string(), format!("Bearer {token}")),
        ("idempotency-key".to_string(), "s9-a1-idem-1".to_string()),
    ];
    let (s1, b1) = ctx
        .call_with_headers(Method::POST, "/admin/users", &headers, Some(body.clone()))
        .await;
    assert_eq!(s1, StatusCode::CREATED);
    let (s2, b2) = ctx
        .call_with_headers(Method::POST, "/admin/users", &headers, Some(body.clone()))
        .await;
    assert_eq!(s2, StatusCode::CREATED, "重放保持原状态码");
    assert_eq!(parse(&b1), parse(&b2), "重放返回原响应");

    assert_eq!(user_count(&ctx, "idem"), 1, "不重复建号");
    {
        let db = ctx.state.db.lock().unwrap();
        let audits: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE action='create' AND entity_type='user'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audits, 1, "不重复写审计");
        let applied: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM sync_applied WHERE change_id='admin:s9-a1-idem-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(applied, 1);
    }

    let body2 = json!({
        "login": "idem2",
        "display_name": "幂等用户2",
        "email": "idem2@example.com",
        "role_id": role_id(&ctx, "rep"),
        "team_id": ctx.actors.team_a.as_str(),
    });
    let headers2 = vec![
        ("authorization".to_string(), format!("Bearer {token}")),
        ("idempotency-key".to_string(), "s9-a1-idem-2".to_string()),
    ];
    let (s3, _) = ctx
        .call_with_headers(Method::POST, "/admin/users", &headers2, Some(body2))
        .await;
    assert_eq!(s3, StatusCode::CREATED, "不同 key 正常建号");
    assert_eq!(user_count(&ctx, "idem2"), 1);
}

#[tokio::test]
async fn s9_a1_no_secret_projection() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let rep_role = role_id(&ctx, "rep");
    let (status, created) = create_payload(
        &ctx,
        &token,
        "secretproj",
        &rep_role,
        ctx.actors.team_a.as_str(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let uid = created["user"]["id"].as_str().unwrap().to_string();
    let temp = created["temp_password"].as_str().unwrap().to_string();

    let (_, login) = ctx.login("secretproj", &temp).await;
    let user_token = login["access_token"].as_str().unwrap().to_string();
    let (status, _) = ctx
        .json(
            Method::POST,
            "/sync/devices",
            &user_token,
            Some(json!({"name": "proj-device", "platform": "linux"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, bytes) = ctx
        .call(Method::GET, "/admin/users", Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let text = String::from_utf8_lossy(&bytes).to_string();
    assert!(!text.contains("password_hash"));
    assert!(!text.contains("failed_attempts"));
    assert!(!text.contains("locked_until"));
    let list = parse(&bytes);
    for item in list["items"].as_array().unwrap() {
        assert!(item.get("password_hash").is_none());
        assert!(item.get("failed_attempts").is_none());
        assert!(item.get("locked_until").is_none());
    }

    let (status, detail) = ctx
        .json(Method::GET, &format!("/admin/users/{uid}"), &token, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    for key in ["password_hash", "failed_attempts", "locked_until"] {
        assert!(detail["user"].get(key).is_none(), "user 泄露 {key}");
    }
    let sessions = detail["sessions"].as_array().unwrap();
    assert!(!sessions.is_empty());
    for s in sessions {
        assert!(s.get("access_hash").is_none());
        assert!(s.get("refresh_hash").is_none());
    }
    let devices = detail["devices"].as_array().unwrap();
    assert!(!devices.is_empty());
    for d in devices {
        assert!(d.get("token_hash").is_none());
    }

    {
        let db = ctx.state.db.lock().unwrap();
        let (hash, changes): (String, String) = db
            .conn()
            .query_row(
                "SELECT u.password_hash, (SELECT group_concat(field_changes) FROM audit_log WHERE entity_type='user' AND entity_id=u.id) FROM user u WHERE u.id=?1",
                [&uid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert_ne!(hash, temp);
        assert!(!changes.contains(&temp), "审计无临时密码明文");
        assert!(!changes.contains("$argon2id$"), "审计无口令哈希");
    }
}

#[tokio::test]
async fn s9_a1_first_login_change() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let rep_role = role_id(&ctx, "rep");
    let (status, created) = create_payload(
        &ctx,
        &token,
        "firstlogin",
        &rep_role,
        ctx.actors.team_a.as_str(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let uid = created["user"]["id"].as_str().unwrap().to_string();
    let temp = created["temp_password"].as_str().unwrap().to_string();

    let (status, login) = ctx.login("firstlogin", &temp).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(login["must_change_pwd"], true);
    let user_token = login["access_token"].as_str().unwrap().to_string();

    let (status, body) = ctx.json(Method::GET, "/accounts", &user_token, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "PASSWORD_CHANGE_REQUIRED");
    assert_eq!(
        body["details"]["reason"], "E_PASSWORD_CHANGE_REQUIRED",
        "首登业务端点受限"
    );

    let (status, _) = ctx
        .json(
            Method::POST,
            "/auth/change-password",
            &user_token,
            Some(json!({"old_password": temp, "new_password": "NewPassw0rd!456"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "改密端点本身不受限");
    let (status, _) = ctx.json(Method::GET, "/accounts", &user_token, None).await;
    assert_eq!(status, StatusCode::OK, "改密后可访问业务");
    {
        let db = ctx.state.db.lock().unwrap();
        let must: i64 = db
            .conn()
            .query_row(
                "SELECT must_change_pwd FROM user WHERE id=?1",
                [&uid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(must, 0);
        let history: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM password_history WHERE user_id=?1",
                [&uid],
                |r| r.get(0),
            )
            .unwrap();
        assert!(history >= 2, "改密写 password_history");
    }
    let (status, login2) = ctx.login("firstlogin", "NewPassw0rd!456").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(login2["must_change_pwd"], false);
}

#[tokio::test]
async fn s9_a1_validation_no_400() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let rep_role = role_id(&ctx, "rep");
    let team = ctx.actors.team_a.as_str().to_string();

    let mut checked = Vec::new();
    // 1) 缺必填字段
    let (status, body) = ctx
        .json(Method::POST, "/admin/users", &token, Some(json!({})))
        .await;
    assert_ne!(status, StatusCode::BAD_REQUEST);
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.get("details").is_some());
    checked.push(status);
    // 2) 角色不存在
    let (status, body) = ctx
        .json(
            Method::POST,
            "/admin/users",
            &token,
            Some(json!({
                "login": "badrole",
                "display_name": "坏角色",
                "email": "badrole@example.com",
                "role_id": crm_core::Id::new().as_str(),
                "team_id": team,
            })),
        )
        .await;
    assert_ne!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["details"]["reason"], "E_ROLE_INVALID");
    checked.push(status);
    // 3) 团队已停用
    let (status, team_body) = ctx
        .json(
            Method::POST,
            "/admin/teams",
            &token,
            Some(json!({"name": "S9-Inactive"})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let inactive = team_body["team"]["id"].as_str().unwrap().to_string();
    let (status, _) = ctx
        .json(
            Method::PATCH,
            &format!("/admin/teams/{inactive}"),
            &token,
            Some(json!({"active": false})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = ctx
        .json(
            Method::POST,
            "/admin/users",
            &token,
            Some(json!({
                "login": "badteam",
                "display_name": "坏团队",
                "email": "badteam@example.com",
                "role_id": rep_role,
                "team_id": inactive,
            })),
        )
        .await;
    assert_ne!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["details"]["reason"], "E_TEAM_INACTIVE");
    checked.push(status);
    // 4) 非法 status
    let target = ctx.actors.rep.user_id.as_str().to_string();
    let (status, body) = ctx
        .json(
            Method::POST,
            &format!("/admin/users/{target}/status"),
            &token,
            Some(json!({"status": "bogus"})),
        )
        .await;
    assert_ne!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["details"]["reason"], "E_STATUS_INVALID");
    checked.push(status);
    // 4b) 管理入口不接受 locked（只由登录失败/解锁流程产生）
    let (status, body) = ctx
        .json(
            Method::POST,
            &format!("/admin/users/{target}/status"),
            &token,
            Some(json!({"status": "locked"})),
        )
        .await;
    assert_ne!(status, StatusCode::BAD_REQUEST);
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["details"]["reason"], "E_STATUS_INVALID");
    checked.push(status);
    // 5) 非法 id
    let (status, _) = ctx
        .json(Method::GET, "/admin/users/not-a-ulid", &token, None)
        .await;
    assert_ne!(status, StatusCode::BAD_REQUEST);
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    checked.push(status);
    // 6) 非法 limit
    let (status, _) = ctx
        .json(Method::GET, "/admin/users?limit=abc", &token, None)
        .await;
    assert_ne!(status, StatusCode::BAD_REQUEST);
    checked.push(status);
    // 7) 非法 JSON 语法也不能是 400
    let headers = vec![("authorization".to_string(), format!("Bearer {token}"))];
    let (status, bytes) = ctx
        .call_bytes(
            Method::POST,
            "/admin/users",
            &headers,
            b"{not-json".to_vec(),
        )
        .await;
    assert_ne!(status, StatusCode::BAD_REQUEST, "语法错误归 422");
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(parse(&bytes)["details"]["reason"], "E_VALIDATION");
    checked.push(status);

    assert!(checked.iter().all(|s| *s != StatusCode::BAD_REQUEST));
}

// ---------------------------------------------------------------------------
// 迁移可逆
// ---------------------------------------------------------------------------

#[test]
fn s9_a1_migration_reversible() {
    let mut db = Db::open_memory(&test_key()).expect("open memory");
    db.migrate().expect("migrate");
    assert_eq!(db.user_version().expect("version"), 6);
    for index in [
        "ix_user_status",
        "ix_user_role",
        "ix_session_user",
        "ix_device_user",
        "ix_audit_at",
    ] {
        let n: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='index' AND name=?1",
                [index],
                |r| r.get(0),
            )
            .expect("index query");
        assert_eq!(n, 1, "0004 索引缺失：{index}");
    }
    db.migrate_down_all().expect("down all");
    assert_eq!(db.user_version().expect("version"), 0);
    let tables: i64 = db
        .conn()
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            [],
            |r| r.get(0),
        )
        .expect("table count");
    assert_eq!(tables, 0, "回滚到空库");
    db.migrate().expect("re-migrate");
    assert_eq!(db.user_version().expect("version"), 6);
}
