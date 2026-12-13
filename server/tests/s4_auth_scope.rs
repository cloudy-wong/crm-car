//! S4 服务端横切门禁：无 token 401、跨用户 403、device token 绑定 user、viewer/rep 掩码、不可见字段静默忽略。

mod common;

use axum::http::{Method, StatusCode};
use common::{Ctx, PASSWORD};
use crm_core::foundation::Id;
use crm_core::models::*;
use serde_json::{json, Value};

fn body_json(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or(Value::Null)
}

fn insert_opportunity(ctx: &Ctx, owner: &Actor, account: &Id, amount_cents: i64) -> Id {
    let id = Id::new();
    let db = ctx.state.db.lock().unwrap();
    db.conn()
        .execute(
            "INSERT INTO opportunity (id, code, name, account_id, stage, amount_cents, currency, probability, expected_close_date, owner_id, team_id, source, stage_entered_at, stage_weight, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
             VALUES (?1,?2,'S4 掩码商机',?3,'S2',?4,'CNY',50,'2026-07-01',?5,?6,'自建',?7,?8,?7,?5,?7,?5,1,?9)",
            rusqlite::params![
                id.as_str(),
                format!("OPP-{}", &id.as_str()[18..]),
                account.as_str(),
                amount_cents,
                owner.user_id.as_str(),
                owner.team_id.as_str(),
                ctx.actors.now,
                75,
                owner.device_id
            ],
        )
        .unwrap();
    id
}

fn insert_contract(ctx: &Ctx, owner: &Actor, account: &Id) -> Id {
    let id = Id::new();
    let today = &ctx.actors.now[0..10];
    let db = ctx.state.db.lock().unwrap();
    db.conn()
        .execute(
            "INSERT INTO contract (id, contract_no, title, account_id, amount_cents, currency, sign_date, start_date, end_date, status, payment_terms, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
             VALUES (?1,?2,'S4 掩码合同',?3,654321,'CNY',?4,?4,?4,'draft','一次性',?5,?6,?5,?6,1,?7)",
            rusqlite::params![
                id.as_str(),
                format!("HT-{}", &id.as_str()[18..]),
                account.as_str(),
                today,
                ctx.actors.now,
                owner.user_id.as_str(),
                owner.device_id
            ],
        )
        .unwrap();
    id
}

#[tokio::test]
async fn test_s4_no_token_401() {
    let ctx = Ctx::new();
    for (method, uri, body) in [
        (Method::GET, "/accounts", None),
        (Method::GET, "/auth/me", None),
        (Method::GET, "/sync/changes", None),
        (
            Method::POST,
            "/accounts",
            Some(json!({"name": "无 token 创建"})),
        ),
    ] {
        let (status, body) = ctx.call(method.clone(), uri, None, body).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "无 token 访问 {uri} 必须 401"
        );
        assert_eq!(body_json(&body)["error"], "UNAUTHORIZED", "{uri}");
    }
    let (status, _) = ctx
        .call(Method::GET, "/accounts", Some("not-a-real-token"), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "伪造 token 必须 401");

    let (_, login) = ctx.login("rep", PASSWORD).await;
    let token = login["access_token"].as_str().unwrap();
    let (status, _) = ctx
        .call(
            Method::POST,
            "/accounts",
            None,
            Some(json!({"name": "无 token 创建"})),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // 带 token 的同名请求正常进入业务层（对比，排除路由问题）
    let (status, _) = ctx
        .json(
            Method::POST,
            "/accounts",
            token,
            Some(json!({"name": "有 token 创建"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn test_s4_session_and_device_token_bound_to_user() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let (status, login) = ctx.login("rep", PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{login}");
    assert_eq!(
        login["user"]["id"],
        rep.user_id.as_str(),
        "登录响应绑定用户"
    );
    let access = login["access_token"].as_str().unwrap().to_string();
    let refresh = login["refresh_token"].as_str().unwrap().to_string();

    let (status, me) = ctx.json(Method::GET, "/auth/me", &access, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        me["id"],
        rep.user_id.as_str(),
        "access token 解出的 actor 是 rep"
    );
    assert_eq!(me["role"], "rep");

    // 客户端自报的 user header 必须被忽略：actor 只取 token。
    let headers = vec![
        ("authorization".to_string(), format!("Bearer {access}")),
        (
            "x-user-id".to_string(),
            ctx.actors.admin.user_id.to_string(),
        ),
    ];
    let (status, bytes) = ctx
        .call_with_headers(Method::GET, "/auth/me", &headers, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body_json(&bytes)["id"],
        rep.user_id.as_str(),
        "自报 x-user-id 不得改变 actor"
    );

    // 设备 token 绑定 user：注册后 /auth/me 仍是 rep，DB 里 device.user_id 也是 rep。
    let (status, device) = ctx
        .json(
            Method::POST,
            "/sync/devices",
            &access,
            Some(json!({"name": "S4 桌面", "platform": "linux"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{device}");
    let device_token = device["token"].as_str().unwrap().to_string();
    let device_id = device["device_id"].as_str().unwrap().to_string();
    assert_eq!(device_token.len(), 64);
    {
        let db = ctx.state.db.lock().unwrap();
        let bound: String = db
            .conn()
            .query_row(
                "SELECT user_id FROM device WHERE id=?1",
                [device_id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            bound,
            rep.user_id.as_str(),
            "device token 绑定注册时的 user"
        );
    }
    let (status, me_dev) = ctx.json(Method::GET, "/auth/me", &device_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me_dev["id"], rep.user_id.as_str());
    let (status, accounts) = ctx
        .json(Method::GET, "/accounts", &device_token, None)
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "设备 token 可走同步/读接口：{accounts}"
    );

    // refresh 轮换后仍是同一用户。
    let (status, bytes) = ctx
        .call(
            Method::POST,
            "/auth/refresh",
            None,
            Some(json!({"refresh_token": refresh})),
        )
        .await;
    let refreshed = body_json(&bytes);
    assert_eq!(status, StatusCode::OK, "{refreshed}");
    let new_access = refreshed["access_token"].as_str().unwrap();
    let (status, me_new) = ctx.json(Method::GET, "/auth/me", new_access, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me_new["id"], rep.user_id.as_str());

    // 登出撤销 access 后必须 401。
    let (status, _) = ctx
        .json(Method::POST, "/auth/logout", new_access, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = ctx.json(Method::GET, "/auth/me", new_access, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "登出后 access 必须失效");
    let (status, _) = ctx.json(Method::GET, "/auth/me", &access, None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "refresh 轮换后的旧 access 也必须失效"
    );
}

#[tokio::test]
async fn test_s4_cross_user_forbidden_403() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let rep_b_token = ctx.token("rep_b").await;
    let account = ctx.account(&rep, "甲团队客户", AccountStatus::Active);
    let opp = insert_opportunity(&ctx, &rep, &account, 123456);
    let contract = insert_contract(&ctx, &rep, &account);

    // rep_b（self scope，另一团队）读 rep 的客户/商机/合同：403，且不返回任何业务字段。
    for uri in [
        format!("/accounts/{}", account.as_str()),
        format!("/opportunities/{}", opp.as_str()),
        format!("/contracts/{}", contract.as_str()),
    ] {
        let (status, body) = ctx.json(Method::GET, &uri, &rep_b_token, None).await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "{uri} 跨用户/范围必须 403：{body}"
        );
        assert_eq!(body["error"], "DENIED", "{uri}");
        assert!(
            body.get("tax_no").is_none() && body.get("amount_cents").is_none(),
            "403 响应不得夹带业务字段"
        );
    }

    // 列表也不得泄露范围外记录。
    let (status, list) = ctx
        .json(Method::GET, "/opportunities", &rep_b_token, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        list["total"], 0,
        "rep_b 的商机列表不应含 rep 的商机：{list}"
    );
    let (status, contracts) = ctx
        .json(Method::GET, "/contracts", &rep_b_token, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        contracts["total"], 0,
        "rep_b 的合同列表不应含 rep 的合同：{contracts}"
    );

    // 跨用户管理操作：rep 调 admin 端点 403；admin 调则成功。
    let rep_token = ctx.token("rep").await;
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!(
                "/admin/users/{}/permissions",
                ctx.actors.rep_b.user_id.as_str()
            ),
            &rep_token,
            Some(json!({"role_code": "viewer"})),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let admin_token = ctx.token("admin").await;
    let (status, _) = ctx
        .json(
            Method::PATCH,
            &format!(
                "/admin/users/{}/permissions",
                ctx.actors.rep_b.user_id.as_str()
            ),
            &admin_token,
            Some(json!({"role_code": "rep"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn test_s4_viewer_and_rep_masking() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "掩码客户", AccountStatus::Active);
    {
        let db = ctx.state.db.lock().unwrap();
        db.conn().execute("UPDATE account SET tax_no='91310000123456789X', internal_note='内部机密' WHERE id=?1", [account.as_str()]).unwrap();
    }
    let opp = insert_opportunity(&ctx, &rep, &account, 123456);
    let contract = insert_contract(&ctx, &rep, &account);
    let rep_token = ctx.token("rep").await;
    let viewer_token = ctx.token("viewer").await;

    let (status, rep_account) = ctx
        .json(
            Method::GET,
            &format!("/accounts/{}", account.as_str()),
            &rep_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rep_account["tax_no"], "********789X", "rep 税号尾 4 位");
    assert!(
        rep_account.get("internal_note").is_none(),
        "rep 不可见内部备注"
    );
    assert_eq!(rep_account["_masked"], json!(["tax_no"]));
    assert_eq!(rep_account["_hidden"], json!(["internal_note"]));

    let (status, viewer_account) = ctx
        .json(
            Method::GET,
            &format!("/accounts/{}", account.as_str()),
            &viewer_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(viewer_account["tax_no"], "********", "viewer 税号全掩码");
    assert!(viewer_account.get("internal_note").is_none());

    let (status, rep_opp) = ctx
        .json(
            Method::GET,
            &format!("/opportunities/{}", opp.as_str()),
            &rep_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rep_opp["amount_cents"], 123456, "rep 看本人负责商机金额");
    let (status, viewer_opp) = ctx
        .json(
            Method::GET,
            &format!("/opportunities/{}", opp.as_str()),
            &viewer_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        viewer_opp.get("amount_cents").is_none(),
        "viewer 商机金额移除"
    );
    assert_eq!(viewer_opp["_hidden"], json!(["amount"]));

    let (status, viewer_contract) = ctx
        .json(
            Method::GET,
            &format!("/contracts/{}", contract.as_str()),
            &viewer_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        viewer_contract.get("amount_cents").is_none(),
        "viewer 合同金额移除"
    );
    let (status, rep_contract) = ctx
        .json(
            Method::GET,
            &format!("/contracts/{}", contract.as_str()),
            &rep_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        rep_contract.get("amount_cents").is_none(),
        "rep 合同金额移除（合同金额仅 manager+）"
    );

    let (status, viewer_list) = ctx
        .json(Method::GET, "/accounts", &viewer_token, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let item = viewer_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == account.as_str())
        .unwrap();
    assert_eq!(item["tax_no"], "********", "列表与详情同口径掩码");
    assert!(item.get("internal_note").is_none());
}

#[tokio::test]
async fn test_s4_invisible_field_update_silently_ignored_http() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let account = ctx.account(&rep, "HTTP 静默忽略客户", AccountStatus::Active);
    {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .execute(
                "UPDATE account SET internal_note='原内部备注' WHERE id=?1",
                [account.as_str()],
            )
            .unwrap();
    }
    let rep_token = ctx.token("rep").await;
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/accounts/{}", account.as_str()),
            &rep_token,
            Some(json!({"patch": {"name": "HTTP 可见改名", "internal_note": "rep 盲写"}})),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "不可见字段必须静默忽略而不是报错：{body}"
    );
    {
        let db = ctx.state.db.lock().unwrap();
        let (name, note): (String, String) = db
            .conn()
            .query_row(
                "SELECT name, internal_note FROM account WHERE id=?1",
                [account.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(name, "HTTP 可见改名");
        assert_eq!(note, "原内部备注", "internal_note 未被 rep 改写");
        let denied: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND action='update' AND result='denied' AND reason LIKE '%不可见字段%'",
                [account.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(denied, 1, "忽略要留 denied 审计");
    }

    // viewer 无 U 权限：整单 403，业务表不变，且留 denied 审计。
    let viewer_token = ctx.token("viewer").await;
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/accounts/{}", account.as_str()),
            &viewer_token,
            Some(json!({"patch": {"name": "viewer 越权改名"}})),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"], "DENIED");
    let db = ctx.state.db.lock().unwrap();
    let name: String = db
        .conn()
        .query_row(
            "SELECT name FROM account WHERE id=?1",
            [account.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(name, "HTTP 可见改名", "403 后业务表不变");
    let denied: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND result='denied' AND reason LIKE '%角色%'",
            [account.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(denied >= 1, "角色越权也要留 denied 审计");
}
