mod common;

use axum::http::{Method, StatusCode};
use common::Ctx;
use crm_core::foundation::Id;
use crm_core::models::*;
use serde_json::json;

#[tokio::test]
async fn test_sync_device_registration_and_bidirectional() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "双端同步客户", AccountStatus::Active);
    let (rv, _): (i64, String) = {
        let db = ctx.state.db.lock().unwrap();
        db.conn().query_row("SELECT row_version, name FROM account WHERE id=?1", [account.as_str()], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
    };

    let manager_token = ctx.token("manager").await;
    let (status, device) = ctx.json(Method::POST, "/sync/devices", &manager_token, Some(json!({"name": "Arch 桌面", "platform": "linux"}))).await;
    assert_eq!(status, StatusCode::OK, "{device}");
    let device_token = device["token"].as_str().unwrap().to_string();

    let (status, status_body) = ctx.json(Method::GET, "/sync/status", &device_token, None).await;
    assert_eq!(status, StatusCode::OK, "设备令牌可用于同步：{status_body}");

    let change_id = Id::new();
    let change = json!({
        "change_id": change_id.as_str(),
        "entity": "account",
        "entity_id": account.as_str(),
        "op": "upsert",
        "base_row_version": rv,
        "fields": {"name": "双端同步客户-桌面改", "phone": "13800008888"},
        "base_fields": {"name": "双端同步客户", "phone": null}
    });
    let (status, pushed) = ctx.json(Method::POST, "/sync/changes", &manager_token, Some(json!({"base_seq": 0, "changes": [change.clone()]}))).await;
    assert_eq!(status, StatusCode::OK, "{pushed}");
    assert_eq!(pushed["results"][0]["status"], "applied");

    let (_, again) = ctx.json(Method::POST, "/sync/changes", &manager_token, Some(json!({"changes": [change]}))).await;
    assert_eq!(again["results"][0]["row_version"], pushed["results"][0]["row_version"], "重复 push 幂等");

    let admin_token = ctx.token("admin").await;
    let (status, page) = ctx.json(Method::GET, "/sync/changes?since=0&limit=500", &admin_token, None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    let changes = page["changes"].as_array().unwrap();
    assert!(changes.iter().any(|c| c["entity_id"] == account.as_str() && c["fields"]["phone"] == "13800008888"));
}

#[tokio::test]
async fn test_sync_conflict_resolution_api() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "冲突裁决客户", AccountStatus::Active);
    let rv: i64 = {
        let db = ctx.state.db.lock().unwrap();
        db.conn().query_row("SELECT row_version FROM account WHERE id=?1", [account.as_str()], |r| r.get(0)).unwrap()
    };
    let token = ctx.token("manager").await;
    let first = json!({
        "change_id": Id::new().as_str(), "entity": "account", "entity_id": account.as_str(), "op": "upsert",
        "base_row_version": rv, "fields": {"name": "第一次改名"}, "base_fields": {"name": "冲突裁决客户"}
    });
    ctx.json(Method::POST, "/sync/changes", &token, Some(json!({"changes": [first]}))).await;
    let second = json!({
        "change_id": Id::new().as_str(), "entity": "account", "entity_id": account.as_str(), "op": "upsert",
        "base_row_version": rv, "fields": {"name": "第二次改名"}, "base_fields": {"name": "冲突裁决客户"}
    });
    let (status, pushed) = ctx.json(Method::POST, "/sync/changes", &token, Some(json!({"changes": [second]}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pushed["results"][0]["status"], "conflict");

    let (status, list) = ctx.json(Method::GET, "/conflicts", &token, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let conflict_id = items[0]["id"].as_str().unwrap().to_string();

    let (status, _) = ctx.json(Method::POST, &format!("/conflicts/{conflict_id}/resolve"), &token, Some(json!({"resolution": "client"}))).await;
    assert_eq!(status, StatusCode::OK);
    let name: String = {
        let db = ctx.state.db.lock().unwrap();
        db.conn().query_row("SELECT name FROM account WHERE id=?1", [account.as_str()], |r| r.get(0)).unwrap()
    };
    assert_eq!(name, "第二次改名");
}
