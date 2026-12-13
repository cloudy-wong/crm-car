//! S9.A3 身份同步 HTTP 验收：`/auth/me` 双 epoch 同值、`/sync/identity` 投影与 Bearer 门禁。

mod common;

use axum::http::{Method, StatusCode};
use common::Ctx;
use serde_json::{json, Value};

#[tokio::test]
async fn s9_a3_identity_http() {
    let ctx = Ctx::new();
    let login: String = {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .query_row(
                "SELECT u.login FROM user u JOIN role r ON r.id=u.role_id
                 WHERE r.code='admin' AND u.deleted_at IS NULL ORDER BY u.created_at LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    let token = ctx.token(&login).await;

    // 反例：无 Bearer 不可拉身份。
    let (status, _) = ctx
        .call(Method::GET, "/sync/identity?since=0", None, None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 正例：任何已登录用户可拉；epoch 与 identity_epoch 同值。
    let (status, body) = ctx
        .call(
            Method::GET,
            "/sync/identity?since=0",
            Some(token.as_str()),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let page: Value = serde_json::from_slice(&body).unwrap();
    assert!(page["seq"].as_i64().unwrap() >= 0);
    assert_eq!(page["epoch"], page["identity_epoch"]);
    assert!(page["roles"].is_array() && page["teams"].is_array() && page["users"].is_array());
    for row in page["users"].as_array().unwrap() {
        for key in [
            "password_hash",
            "failed_attempts",
            "locked_until",
            "access_hash",
            "refresh_hash",
            "token_hash",
            "pwd_changed_at",
        ] {
            assert!(row.get(key).is_none(), "用户投影不得包含 {key}");
        }
    }

    // `/auth/me`：permissions_epoch 与 identity_epoch 同值。
    let (status, me_body) = ctx
        .call(Method::GET, "/auth/me", Some(token.as_str()), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let me: Value = serde_json::from_slice(&me_body).unwrap();
    assert_eq!(me["permissions_epoch"], me["identity_epoch"]);

    // 管理建号经同一事务进 change_log，并出现在身份下行。
    let (role_id, team_id) = {
        let db = ctx.state.db.lock().unwrap();
        let role: String = db
            .conn()
            .query_row(
                "SELECT id FROM role WHERE code='rep' AND deleted_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let team: String = db
            .conn()
            .query_row(
                "SELECT id FROM team WHERE deleted_at IS NULL LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        (role, team)
    };
    let (status, created) = ctx
        .json(
            Method::POST,
            "/admin/users",
            token.as_str(),
            Some(json!({
                "login": "s9a3-http",
                "display_name": "S9 A3 HTTP",
                "email": "s9a3-http@example.com",
                "role_id": role_id,
                "team_id": team_id,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let (_, body2) = ctx
        .call(
            Method::GET,
            "/sync/identity?since=0",
            Some(token.as_str()),
            None,
        )
        .await;
    let page2: Value = serde_json::from_slice(&body2).unwrap();
    let found = page2["users"]
        .as_array()
        .unwrap()
        .iter()
        .any(|u| u["fields"]["login"].as_str() == Some("s9a3-http"));
    assert!(found, "管理建号必须出现在 /sync/identity：{page2}");
}
