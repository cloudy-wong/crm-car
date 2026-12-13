mod common;

use axum::http::{Method, StatusCode};
use common::Ctx;
use crm_core::foundation::Id;
use crm_core::models::*;
use serde_json::json;

#[tokio::test]
async fn test_r016_permission_change_next_request() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "权限即时客户", AccountStatus::Active);
    {
        let db = ctx.state.db.lock().unwrap();
        db.conn().execute("UPDATE account SET tax_no='91310000123456789X', internal_note='内部机密' WHERE id=?1", [account.as_str()]).unwrap();
    }
    let rep_token = ctx.token("rep").await;
    let (status, before) = ctx
        .json(
            Method::GET,
            &format!("/accounts/{}", account.as_str()),
            &rep_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(before["tax_no"], "********789X");
    assert!(before.get("internal_note").is_none(), "rep 不可见内部备注");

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

    let (status, after) = ctx
        .json(
            Method::GET,
            &format!("/accounts/{}", account.as_str()),
            &rep_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after["tax_no"], "********", "下一次请求即按新权限裁剪");
    let hidden = after["_hidden"].as_array().unwrap();
    assert!(hidden.iter().any(|v| v == "internal_note"));
}

#[tokio::test]
async fn test_r016_cache_stale_until_relogin() {
    let ctx = Ctx::new();
    let rep_token = ctx.token("rep").await;
    let (_, me_before) = ctx.json(Method::GET, "/auth/me", &rep_token, None).await;
    assert_eq!(me_before["role"], "rep");
    let local_cache_role = me_before["role"].as_str().unwrap().to_string();

    let admin_token = ctx.token("admin").await;
    let (status, _) = ctx
        .json(
            Method::PATCH,
            &format!(
                "/admin/users/{}/permissions",
                ctx.actors.rep.user_id.as_str()
            ),
            &admin_token,
            Some(json!({"role_code": "viewer"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    assert_eq!(local_cache_role, "rep", "本地缓存仍是旧值");
    let (status, me_after) = ctx.json(Method::GET, "/auth/me", &rep_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me_after["role"], "viewer", "服务端真值已变");

    let relogin = ctx.token("rep").await;
    let (_, me_relogin) = ctx.json(Method::GET, "/auth/me", &relogin, None).await;
    assert_eq!(me_relogin["role"], "viewer", "重新登录后刷新缓存");
}

#[tokio::test]
async fn test_r016_demoted_field_masked() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "降权商机客户", AccountStatus::Active);
    let opp = Id::new();
    {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .execute(
                "INSERT INTO opportunity (id, code, name, account_id, stage, amount_cents, currency, probability, expected_close_date, owner_id, team_id, source, stage_entered_at, stage_weight, created_at, created_by, updated_at, updated_by, row_version, origin_device_id) VALUES (?1,?2,'降权商机',?3,'S2',10000,'CNY',50,'2026-07-01',?4,?5,'自建',?6,?7,?6,?4,?6,?4,1,?8)",
                rusqlite::params![opp.as_str(), format!("OPP-{}", &opp.as_str()[18..]), account.as_str(), rep.user_id.as_str(), rep.team_id.as_str(), ctx.actors.now, 75, rep.device_id],
            )
            .unwrap();
    }
    let rep_token = ctx.token("rep").await;
    let (status, before) = ctx
        .json(
            Method::GET,
            &format!("/opportunities/{}", opp.as_str()),
            &rep_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(before["amount_cents"], 10000);

    let admin_token = ctx.token("admin").await;
    ctx.json(
        Method::PATCH,
        &format!(
            "/admin/users/{}/permissions",
            ctx.actors.rep.user_id.as_str()
        ),
        &admin_token,
        Some(json!({"role_code": "viewer"})),
    )
    .await;
    let (status, after) = ctx
        .json(
            Method::GET,
            &format!("/opportunities/{}", opp.as_str()),
            &rep_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(after.get("amount_cents").is_none(), "被降权后金额不返回");
    assert!(after["_hidden"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "amount"));
}
