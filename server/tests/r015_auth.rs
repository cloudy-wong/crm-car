mod common;

use axum::http::{Method, StatusCode};
use common::{Ctx, PASSWORD};
use serde_json::json;

#[tokio::test]
async fn test_r015_must_change_pwd() {
    let ctx = Ctx::new();
    ctx.set_must_change(&ctx.actors.rep.user_id);
    let (status, body) = ctx.login("rep", PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["must_change_pwd"], true);
    let token = body["access_token"].as_str().unwrap().to_string();

    let (status, blocked) = ctx.json(Method::GET, "/accounts", &token, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(blocked["error"], "PASSWORD_CHANGE_REQUIRED");

    let new_password = "NewPassw0rd!456";
    let (status, out) = ctx
        .json(
            Method::POST,
            "/auth/change-password",
            &token,
            Some(json!({"old_password": PASSWORD, "new_password": new_password})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{out}");

    let (status, _) = ctx.json(Method::GET, "/accounts", &token, None).await;
    assert_eq!(status, StatusCode::OK, "改密后可进入业务页");
}

#[tokio::test]
async fn test_r015_login_lockout_and_revoke() {
    let ctx = Ctx::new();
    for i in 0..5 {
        let (status, body) = ctx.login("viewer", "wrong-password").await;
        if i < 4 {
            assert_eq!(status, StatusCode::UNAUTHORIZED, "第 {} 次：{body}", i + 1);
        } else {
            assert_eq!(status, StatusCode::LOCKED, "第 5 次应锁定：{body}");
        }
    }
    let (status, _) = ctx.login("viewer", PASSWORD).await;
    assert_eq!(status, StatusCode::LOCKED, "锁定期内正确密码也拒绝");

    let token = ctx.token("manager").await;
    let (status, _) = ctx.json(Method::POST, "/auth/logout", &token, None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = ctx.json(Method::GET, "/auth/me", &token, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "登出后 token 失效");
}
