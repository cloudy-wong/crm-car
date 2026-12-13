//! S9.A6 归属 / 转交（HTTP 侧验收）：
//! `PATCH /{accounts,opportunities,contracts,tasks}/:id/owner`、普通 upsert 自报归属忽略 + 审计。

mod common;

use axum::http::{Method, StatusCode};
use common::Ctx;
use crm_core::models::*;
use crm_core::store;
use serde_json::json;

fn account_row(ctx: &Ctx, id: &crm_core::Id) -> (String, String, String, i64) {
    let db = ctx.state.db.lock().unwrap();
    db.conn()
        .query_row(
            "SELECT owner_id, team_id, name, row_version FROM account WHERE id=?1",
            [id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
}

fn count_audit(ctx: &Ctx, id: &crm_core::Id, result: &str) -> i64 {
    let db = ctx.state.db.lock().unwrap();
    store::get_i64(
        db.conn(),
        "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND result=?2",
        rusqlite::params![id.as_str(), result],
    )
    .unwrap()
}

#[tokio::test]
async fn s9_a6_owner_client_forge() {
    let ctx = Ctx::new();
    let token = ctx.token("manager").await;
    let account = ctx.account(
        &ctx.actors.rep,
        "普通 upsert 自报归属",
        AccountStatus::Active,
    );

    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/accounts/{}", account.as_str()),
            &token,
            Some(json!({
                "patch": {
                    "name": "改名成功",
                    "owner_id": ctx.actors.rep_b.user_id.as_str(),
                    "team_id": ctx.actors.team_b.as_str(),
                },
                "expected_row_version": 1,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (owner, team, name, rv) = account_row(&ctx, &account);
    assert_eq!(
        owner,
        ctx.actors.rep.user_id.as_str(),
        "普通 upsert 不得改归属"
    );
    assert_eq!(team, ctx.actors.team_a.as_str(), "普通 upsert 不得改团队");
    assert_eq!(name, "改名成功", "其他字段正常写入");
    assert_eq!(rv, 2);

    let denied = count_audit(&ctx, &account, "denied");
    assert_eq!(denied, 1, "自报归属必须写 denied 审计");
    let db = ctx.state.db.lock().unwrap();
    let (changes, reason): (String, String) = db
        .conn()
        .query_row(
            "SELECT field_changes, COALESCE(reason,'') FROM audit_log WHERE entity_id=?1 AND result='denied'",
            [account.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!(changes.contains("owner_id"), "{changes}");
    assert!(changes.contains("team_id"), "{changes}");
    assert!(reason.contains("转交端点"), "{reason}");
}

#[tokio::test]
async fn s9_a6_owner_http_transfer() {
    let ctx = Ctx::new();
    let manager = ctx.token("manager").await;
    let rep = ctx.token("rep").await;
    let account = ctx.account(&ctx.actors.rep, "HTTP 转交客户", AccountStatus::Active);

    // 正例：经理同团队转交 → 200 + owner/team 更新 + 审计。
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/accounts/{}/owner", account.as_str()),
            &manager,
            Some(json!({
                "owner_id": ctx.actors.manager.user_id.as_str(),
                "base_row_version": 1,
                "reason": "区域调整",
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["owner_id"], json!(ctx.actors.manager.user_id.as_str()));
    assert_eq!(body["team_id"], json!(ctx.actors.team_a.as_str()));
    let (owner, team, _, rv) = account_row(&ctx, &account);
    assert_eq!(owner, ctx.actors.manager.user_id.as_str());
    assert_eq!(team, ctx.actors.team_a.as_str());
    assert_eq!(rv, 2);
    let db = ctx.state.db.lock().unwrap();
    let audit = store::get_i64(
        db.conn(),
        "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND action='update' AND result='success' AND field_changes LIKE '%owner_id%' AND reason LIKE '%区域调整%'",
        [account.as_str()],
    )
    .unwrap();
    drop(db);
    assert_eq!(audit, 1);

    // 反例 1：rep 跨团队 → 403，message 含「跨团队」，数据不变。
    let account2 = ctx.account(&ctx.actors.rep, "跨团队客户 HTTP", AccountStatus::Active);
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/accounts/{}/owner", account2.as_str()),
            &rep,
            Some(json!({
                "owner_id": ctx.actors.rep_b.user_id.as_str(),
                "base_row_version": 1,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(
        body["message"].as_str().unwrap().contains("跨团队"),
        "{body}"
    );
    assert_eq!(body["details"]["reason"], json!("E_OWNER_DENIED"), "业务码");
    let (owner2, _team2, _name2, rv2) = account_row(&ctx, &account2);
    assert_eq!(owner2, ctx.actors.rep.user_id.as_str());
    assert_eq!(rv2, 1, "被拒后行版本不变");
    assert!(count_audit(&ctx, &account2, "denied") >= 1);

    // 反例 2：目标 disabled → 422 E_OWNER_INACTIVE。
    {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .execute(
                "UPDATE user SET status='disabled' WHERE id=?1",
                [ctx.actors.rep_b.user_id.as_str()],
            )
            .unwrap();
    }
    let director = ctx.token("director").await;
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/accounts/{}/owner", account2.as_str()),
            &director,
            Some(json!({
                "owner_id": ctx.actors.rep_b.user_id.as_str(),
                "base_row_version": 1,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["details"]["reason"], json!("E_OWNER_INACTIVE"));

    // 反例 3：base_row_version 不匹配 → 409，冲突进表，数据不变。
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/accounts/{}/owner", account2.as_str()),
            &manager,
            Some(json!({
                "owner_id": ctx.actors.manager.user_id.as_str(),
                "base_row_version": 99,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let db = ctx.state.db.lock().unwrap();
    let conflicts = store::get_i64(
        db.conn(),
        "SELECT COUNT(*) FROM conflict WHERE entity='account' AND entity_id=?1 AND status='open' AND conflict_fields LIKE '%owner_id%' AND conflict_fields LIKE '%team_id%'",
        [account2.as_str()],
    )
    .unwrap();
    drop(db);
    assert_eq!(conflicts, 1);
    assert_eq!(
        account_row(&ctx, &account2).0,
        ctx.actors.rep.user_id.as_str()
    );

    // 同类端点：opportunity / contract / task。
    let now = ctx.actors.now.clone();
    let opportunity = crm_core::Id::new();
    let contract = crm_core::Id::new();
    let task = crm_core::Id::new();
    {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .execute(
                "INSERT INTO opportunity (id, code, name, account_id, stage, amount_cents, currency, probability, expected_close_date, owner_id, team_id, source, stage_entered_at, stage_weight, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                 VALUES (?1,'OPP-HTTP','端点商机',?2,'S1',1000,'CNY',50,'2026-07-01',?3,?4,'自建',?5,75,?5,?3,?5,?3,1,?6)",
                rusqlite::params![opportunity.as_str(), account2.as_str(), ctx.actors.rep.user_id.as_str(), ctx.actors.team_a.as_str(), now, ctx.actors.rep.device_id],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO contract (id, contract_no, title, account_id, amount_cents, currency, sign_date, start_date, end_date, status, payment_terms, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                 VALUES (?1,'HT-HTTP','端点合同',?2,1000,'CNY',?3,?3,?3,'draft','一次性',?4,?5,?4,?5,1,?6)",
                rusqlite::params![contract.as_str(), account2.as_str(), &now[0..10], now, ctx.actors.rep.user_id.as_str(), ctx.actors.rep.device_id],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO task (id, title, type, due_at, status, urgency, owner_id, related_type, related_id, source, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                 VALUES (?1,'端点任务','回访',?2,'open','normal',?3,'account',?4,'手工',?2,?3,?2,?3,1,?5)",
                rusqlite::params![task.as_str(), now, ctx.actors.rep.user_id.as_str(), account2.as_str(), ctx.actors.rep.device_id],
            )
            .unwrap();
    }
    for (path, entity) in [
        (
            format!("/opportunities/{}/owner", opportunity.as_str()),
            "opportunity",
        ),
        (
            format!("/contracts/{}/owner", contract.as_str()),
            "contract",
        ),
        (format!("/tasks/{}/owner", task.as_str()), "task"),
    ] {
        let (status, body) = ctx
            .json(
                Method::PATCH,
                &path,
                &manager,
                Some(json!({
                    "owner_id": ctx.actors.manager.user_id.as_str(),
                    "base_row_version": 1,
                })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{entity}: {body}");
        assert_eq!(
            body["owner_id"],
            json!(ctx.actors.manager.user_id.as_str()),
            "{entity}"
        );
    }
    // 合同端点等价转交所属客户（合同无 owner 列）。
    assert_eq!(
        account_row(&ctx, &account2).0,
        ctx.actors.manager.user_id.as_str(),
        "合同端点转交所属客户"
    );
}

#[tokio::test]
async fn s9_a6_owner_http_bypass_and_missing_version() {
    let ctx = Ctx::new();
    let rep = ctx.token("rep").await;
    let manager = ctx.token("manager").await;
    let account = ctx.account(&ctx.actors.rep, "伪造 team_id 客户", AccountStatus::Active);

    // F1：rep 跨团队转交并伪造 team_id=本团队 → 仍 403「跨团队」，数据不变。
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/accounts/{}/owner", account.as_str()),
            &rep,
            Some(json!({
                "owner_id": ctx.actors.rep_b.user_id.as_str(),
                "team_id": ctx.actors.team_a.as_str(),
                "base_row_version": 1,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(
        body["message"].as_str().unwrap().contains("跨团队"),
        "{body}"
    );
    let (owner, team, _, rv) = account_row(&ctx, &account);
    assert_eq!(
        owner,
        ctx.actors.rep.user_id.as_str(),
        "伪造 team_id 不得改归属"
    );
    assert_eq!(team, ctx.actors.team_a.as_str());
    assert_eq!(rv, 1);

    // F2：缺失 base_row_version → 409 + conflict 行，数据不变。
    let (status, body) = ctx
        .json(
            Method::PATCH,
            &format!("/accounts/{}/owner", account.as_str()),
            &manager,
            Some(json!({"owner_id": ctx.actors.manager.user_id.as_str()})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["details"]["missing_base_row_version"], json!(true));
    let db = ctx.state.db.lock().unwrap();
    let conflicts = store::get_i64(
        db.conn(),
        "SELECT COUNT(*) FROM conflict WHERE entity='account' AND entity_id=?1 AND status='open' AND conflict_fields LIKE '%owner_id%' AND conflict_fields LIKE '%team_id%'",
        [account.as_str()],
    )
    .unwrap();
    drop(db);
    assert_eq!(conflicts, 1, "缺失版本必须写 conflict 表");
    assert_eq!(
        account_row(&ctx, &account).0,
        ctx.actors.rep.user_id.as_str()
    );
    assert_eq!(account_row(&ctx, &account).3, 1);
}
