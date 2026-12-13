mod common;

use axum::http::{Method, StatusCode};
use common::Ctx;
use crm_core::foundation::Id;
use crm_core::models::*;
use serde_json::json;

#[tokio::test]
async fn test_s8_2_sync_status_uses_injected_clock() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let (status, body) = ctx.json(Method::GET, "/sync/status", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["server_time"].as_str(),
        Some(ctx.actors.now.as_str()),
        "server_time 必须来自注入的 Clock，而不是直接 Utc::now()"
    );
}

#[tokio::test]
async fn test_s8_3_stale_delete_conflict_and_resolution() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "删除冲突客户", AccountStatus::Active);
    let rv: i64 = {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .query_row(
                "SELECT row_version FROM account WHERE id=?1",
                [account.as_str()],
                |r| r.get(0),
            )
            .unwrap()
    };
    let token = ctx.token("admin").await;

    // 另一设备先更新，服务端 rv+1。
    let update = json!({
        "change_id": Id::new().as_str(),
        "entity": "account",
        "entity_id": account.as_str(),
        "op": "upsert",
        "base_row_version": rv,
        "fields": {"name": "更新后的客户"},
        "base_fields": {"name": "删除冲突客户"}
    });
    let (status, pushed) = ctx
        .json(
            Method::POST,
            "/sync/changes",
            &token,
            Some(json!({"changes": [update]})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{pushed}");
    assert_eq!(pushed["results"][0]["status"], "applied");

    // 旧客户端基于 rv 删除：必须进 conflict，而不是直接覆盖。
    let delete = json!({
        "change_id": Id::new().as_str(),
        "entity": "account",
        "entity_id": account.as_str(),
        "op": "delete",
        "base_row_version": rv,
        "fields": {},
        "base_fields": {},
        "deleted_at": ctx.actors.now
    });
    let (status, pushed) = ctx
        .json(
            Method::POST,
            "/sync/changes",
            &token,
            Some(json!({"changes": [delete]})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{pushed}");
    assert_eq!(pushed["results"][0]["status"], "conflict");
    assert_eq!(pushed["results"][0]["conflict_fields"][0], "deleted_at");

    let (_, list) = ctx.json(Method::GET, "/conflicts", &token, None).await;
    let conflict = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["entity_id"] == account.as_str())
        .unwrap()
        .clone();
    let conflict_id = conflict["id"].as_str().unwrap().to_string();

    // 保留服务端：记录保持未删除。
    let (status, _) = ctx
        .json(
            Method::POST,
            &format!("/conflicts/{conflict_id}/resolve"),
            &token,
            Some(json!({"resolution": "server"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let deleted: Option<String> = {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .query_row(
                "SELECT deleted_at FROM account WHERE id=?1",
                [account.as_str()],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert!(deleted.is_none(), "保留服务端不得删除");

    // 再来一次并选择客户端：执行墓碑删除并写 op=delete。
    let delete2 = json!({
        "change_id": Id::new().as_str(),
        "entity": "account",
        "entity_id": account.as_str(),
        "op": "delete",
        "base_row_version": rv,
        "fields": {},
        "base_fields": {},
        "deleted_at": ctx.actors.now
    });
    let (_, pushed2) = ctx
        .json(
            Method::POST,
            "/sync/changes",
            &token,
            Some(json!({"changes": [delete2]})),
        )
        .await;
    assert_eq!(pushed2["results"][0]["status"], "conflict");
    let (_, list2) = ctx.json(Method::GET, "/conflicts", &token, None).await;
    let conflict2 = list2["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["entity_id"] == account.as_str())
        .unwrap()
        .clone();
    let id2 = conflict2["id"].as_str().unwrap().to_string();
    let (status, _) = ctx
        .json(
            Method::POST,
            &format!("/conflicts/{id2}/resolve"),
            &token,
            Some(json!({"resolution": "client"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "删除裁决应成功");
    let (deleted2, deletes): (Option<String>, i64) = {
        let db = ctx.state.db.lock().unwrap();
        let deleted2 = db
            .conn()
            .query_row(
                "SELECT deleted_at FROM account WHERE id=?1",
                [account.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        let deletes = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM change_log WHERE op='delete' AND entity_id=?1",
                [account.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        (deleted2, deletes)
    };
    assert!(deleted2.is_some(), "选择客户端必须写墓碑");
    assert_eq!(deletes, 1, "删除裁决必须写一条 op=delete");
}

#[tokio::test]
async fn test_sync_device_registration_and_bidirectional() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "双端同步客户", AccountStatus::Active);
    let (rv, _): (i64, String) = {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .query_row(
                "SELECT row_version, name FROM account WHERE id=?1",
                [account.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    };

    let manager_token = ctx.token("manager").await;
    let (status, device) = ctx
        .json(
            Method::POST,
            "/sync/devices",
            &manager_token,
            Some(json!({"name": "Arch 桌面", "platform": "linux"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{device}");
    let device_token = device["token"].as_str().unwrap().to_string();

    let (status, status_body) = ctx
        .json(Method::GET, "/sync/status", &device_token, None)
        .await;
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
    let (status, pushed) = ctx
        .json(
            Method::POST,
            "/sync/changes",
            &manager_token,
            Some(json!({"base_seq": 0, "changes": [change.clone()]})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{pushed}");
    assert_eq!(pushed["results"][0]["status"], "applied");

    let (_, again) = ctx
        .json(
            Method::POST,
            "/sync/changes",
            &manager_token,
            Some(json!({"changes": [change]})),
        )
        .await;
    assert_eq!(
        again["results"][0]["row_version"], pushed["results"][0]["row_version"],
        "重复 push 幂等"
    );

    let admin_token = ctx.token("admin").await;
    let (status, page) = ctx
        .json(
            Method::GET,
            "/sync/changes?since=0&limit=500",
            &admin_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    let changes = page["changes"].as_array().unwrap();
    assert!(changes
        .iter()
        .any(|c| c["entity_id"] == account.as_str() && c["fields"]["phone"] == "13800008888"));
}

#[tokio::test]
async fn test_sync_conflict_resolution_api() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "冲突裁决客户", AccountStatus::Active);
    let rv: i64 = {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .query_row(
                "SELECT row_version FROM account WHERE id=?1",
                [account.as_str()],
                |r| r.get(0),
            )
            .unwrap()
    };
    let token = ctx.token("manager").await;
    let first = json!({
        "change_id": Id::new().as_str(), "entity": "account", "entity_id": account.as_str(), "op": "upsert",
        "base_row_version": rv, "fields": {"name": "第一次改名"}, "base_fields": {"name": "冲突裁决客户"}
    });
    ctx.json(
        Method::POST,
        "/sync/changes",
        &token,
        Some(json!({"changes": [first]})),
    )
    .await;
    let second = json!({
        "change_id": Id::new().as_str(), "entity": "account", "entity_id": account.as_str(), "op": "upsert",
        "base_row_version": rv, "fields": {"name": "第二次改名"}, "base_fields": {"name": "冲突裁决客户"}
    });
    let (status, pushed) = ctx
        .json(
            Method::POST,
            "/sync/changes",
            &token,
            Some(json!({"changes": [second]})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pushed["results"][0]["status"], "conflict");

    let (status, list) = ctx.json(Method::GET, "/conflicts", &token, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let conflict_id = items[0]["id"].as_str().unwrap().to_string();

    let (status, _) = ctx
        .json(
            Method::POST,
            &format!("/conflicts/{conflict_id}/resolve"),
            &token,
            Some(json!({"resolution": "client"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let name: String = {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .query_row(
                "SELECT name FROM account WHERE id=?1",
                [account.as_str()],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(name, "第二次改名");
}

#[tokio::test]
async fn test_sync_offline_opportunity_create_and_web_stage_edit() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "离线商机客户", AccountStatus::Active);
    let manager_token = ctx.token("manager").await;
    let (status, device) = ctx
        .json(
            Method::POST,
            "/sync/devices",
            &manager_token,
            Some(json!({"name": "Arch 桌面", "platform": "linux"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{device}");
    let device_token = device["token"].as_str().unwrap().to_string();
    let opp_id = Id::new();
    let change = json!({
        "change_id": Id::new().as_str(),
        "entity": "opportunity",
        "entity_id": opp_id.as_str(),
        "op": "upsert",
        "base_row_version": 0,
        "fields": {
            "name": "离线创建商机",
            "account_id": account.as_str(),
            "amount_cents": 500000,
            "currency": "CNY",
            "probability": 50,
            "expected_close_date": "2026-09-30"
        },
        "base_fields": {}
    });
    let (status, pushed) = ctx
        .json(
            Method::POST,
            "/sync/changes",
            &device_token,
            Some(json!({"changes": [change]})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{pushed}");
    assert_eq!(pushed["results"][0]["status"], "applied");
    assert_eq!(pushed["results"][0]["row_version"], 1);

    let (status, opp) = ctx
        .json(
            Method::GET,
            &format!("/opportunities/{opp_id}"),
            &manager_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{opp}");
    assert_eq!(opp["stage"], "S0");
    assert_eq!(opp["row_version"], 1);

    // Web 改同一商机的阶段字段；桌面下次 pull 应看到 S1。
    let (status, changed) = ctx
        .json(
            Method::POST,
            &format!("/opportunities/{opp_id}/transition"),
            &manager_token,
            Some(json!({"to": "S1"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["stage"], "S1");
    assert_eq!(changed["row_version"], 2);
    let (status, page) = ctx
        .json(
            Method::GET,
            "/sync/changes?since=0&limit=500",
            &device_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let item = page["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["entity_id"] == opp_id.as_str())
        .last()
        .cloned()
        .expect("桌面应拉到商机阶段变更");
    assert_eq!(item["fields"]["stage"], "S1");
    assert_eq!(item["row_version"], 2);
}
