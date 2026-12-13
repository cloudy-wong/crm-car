//! S9.A6 归属 / 转交 / 离线拒绝（core 侧验收）。
//!
//! 覆盖受控转交（账户/商机/合同/任务）、跨团队拒绝、目标非 active、
//! 离线 push Rejected 的可见性，以及被拒后 pull 不静默覆盖/删除本地内容。

use crm_core::models::*;
use crm_core::store::{self, Db, OwnerTransfer};
use crm_core::sync;
use crm_core::sync_client::{self, PullBatch, SyncConfig, SyncTransport};
use crm_core::testkit::*;
use crm_core::Id;
use serde_json::json;
use std::cell::RefCell;

struct DirectTransport {
    db: RefCell<Db>,
    actor: Actor,
    now: String,
}

impl DirectTransport {
    fn new(db: Db, actor: Actor, now: &str) -> Self {
        Self {
            db: RefCell::new(db),
            actor,
            now: now.to_string(),
        }
    }
}

impl SyncTransport for DirectTransport {
    fn push(&self, changes: &[PushChange]) -> Result<Vec<PushResult>, String> {
        let mut db = self.db.borrow_mut();
        sync::push(&mut db, &self.actor, &self.now, changes).map_err(|e| e.message)
    }

    fn pull(&self, since: i64, limit: i64) -> Result<PullBatch, String> {
        let db = self.db.borrow();
        let page =
            sync::pull_with_own(&db, &self.actor, since, limit, true).map_err(|e| e.message)?;
        Ok(PullBatch {
            changes: page.changes,
            next_since: page.next_since,
            has_more: page.has_more,
        })
    }

    fn open_conflicts(&self) -> Result<Vec<ConflictRecord>, String> {
        let db = self.db.borrow();
        let items = sync::open_conflicts(&db, &self.actor).map_err(|e| e.message)?;
        Ok(items
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect())
    }

    fn resolve_conflict(
        &self,
        id: &str,
        resolution: &str,
        fields: Option<serde_json::Map<String, serde_json::Value>>,
    ) -> Result<(), String> {
        let mut db = self.db.borrow_mut();
        let cid = Id::from_str_checked(id).map_err(|e| e.message)?;
        sync::resolve_conflict(&mut db, &self.actor, &self.now, &cid, resolution, fields)
            .map_err(|e| e.message)
    }
}

fn do_sync(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    t: &dyn SyncTransport,
) -> sync_client::SyncReport {
    sync_client::sync_once(db, actor, now, &SyncConfig::default(), t)
}

fn denied_audits(db: &Db, entity_id: &Id) -> i64 {
    store::get_i64(
        db.conn(),
        "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND result='denied'",
        [entity_id.as_str()],
    )
    .unwrap()
}

#[test]
fn s9_a6_owner_ok() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let rep = fx.rep.clone();
    let manager = fx.manager.clone();
    let account = insert_account(&mut fx, &rep, "转交客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S1).unwrap();
    let contract = add_contract(&mut fx, &rep, &account.id, ContractStatus::Draft).unwrap();
    let task = Id::new();
    fx.db
        .conn()
        .execute(
            "INSERT INTO task (id, title, type, due_at, status, urgency, owner_id, related_type, related_id, source, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
             VALUES (?1,'转交任务','回访',?2,'open','normal',?3,'account',?4,'手工',?2,?5,?2,?5,1,?6)",
            rusqlite::params![task.as_str(), now, rep.user_id.as_str(), account.id.as_str(), rep.user_id.as_str(), rep.device_id],
        )
        .unwrap();

    for (entity, id) in [
        ("account", account.id.clone()),
        ("opportunity", opp.clone()),
        ("task", task.clone()),
    ] {
        let row = store::transfer_owner(
            &mut fx.db,
            &manager,
            &now,
            entity,
            &id,
            OwnerTransfer {
                owner_id: manager.user_id.clone(),
                team_id: None,
                reason: Some("区域调整".into()),
                base_row_version: Some(1),
            },
        )
        .unwrap();
        assert_eq!(row["owner_id"], json!(manager.user_id.as_str()), "{entity}");
        if entity == "account" || entity == "opportunity" {
            assert_eq!(row["team_id"], json!(manager.team_id.as_str()), "{entity}");
        }
        assert_eq!(row["row_version"], json!(2), "{entity} 版本递增");
    }

    // 合同无 owner_id，归属继承客户：合同端点等价转交其所属客户。
    let contract_row = store::transfer_owner(
        &mut fx.db,
        &manager,
        &now,
        "contract",
        &contract,
        OwnerTransfer {
            owner_id: manager.user_id.clone(),
            team_id: None,
            reason: Some("合同归属随客户".into()),
            base_row_version: Some(1),
        },
    )
    .unwrap();
    assert_eq!(contract_row["account_id"], json!(account.id.as_str()));
    let parent = store::get_account(fx.db.conn(), &account.id).unwrap();
    assert_eq!(parent.owner_id, manager.user_id, "合同端点转交所属客户");

    let audit: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND action='update' AND result='success' AND field_changes LIKE '%owner_id%' AND reason LIKE '%区域调整%'",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit, 1, "转交必须写审计，含 owner 变更与原因");
    let changes = store::get_i64(
        fx.db.conn(),
        "SELECT COUNT(*) FROM change_log WHERE entity='account' AND entity_id=?1",
        [account.id.as_str()],
    )
    .unwrap();
    assert!(changes >= 1, "转交必须进 change_log");
}

#[test]
fn s9_a6_owner_cross_team() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let rep = fx.rep.clone();
    let rep_b = fx.rep_b.clone();
    let account = insert_account(&mut fx, &rep, "跨团队客户", AccountStatus::Active).unwrap();

    let err = store::transfer_owner(
        &mut fx.db,
        &rep,
        &now,
        "account",
        &account.id,
        OwnerTransfer {
            owner_id: rep_b.user_id.clone(),
            team_id: None,
            reason: None,
            base_row_version: Some(1),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);
    assert!(err.message.contains("跨团队"), "{}", err.message);
    assert_eq!(
        err.details.as_ref().unwrap()["reason"],
        "E_OWNER_DENIED",
        "业务码走 details.reason"
    );

    let row = store::get_account(fx.db.conn(), &account.id).unwrap();
    assert_eq!(row.owner_id, rep.user_id, "被拒后归属不变");
    assert_eq!(row.team_id, rep.team_id, "被拒后团队不变");
    assert!(
        denied_audits(&fx.db, &account.id) >= 1,
        "被拒转交要有 denied 审计"
    );
}

#[test]
fn s9_a6_owner_inactive() {
    let mut fx = fixture();
    let now = fx.now.clone();
    let director = fx.director.clone();
    let rep = fx.rep.clone();
    let rep_b = fx.rep_b.clone();
    let account = insert_account(&mut fx, &rep, "停用目标客户", AccountStatus::Active).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE user SET status='disabled' WHERE id=?1",
            [rep_b.user_id.as_str()],
        )
        .unwrap();

    let err = store::transfer_owner(
        &mut fx.db,
        &director,
        &now,
        "account",
        &account.id,
        OwnerTransfer {
            owner_id: rep_b.user_id.clone(),
            team_id: None,
            reason: None,
            base_row_version: Some(1),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Validation, "422");
    assert_eq!(err.details.as_ref().unwrap()["reason"], "E_OWNER_INACTIVE");
    let row = store::get_account(fx.db.conn(), &account.id).unwrap();
    assert_eq!(row.owner_id, rep.user_id);
    assert_eq!(row.row_version, 1);

    // 相同的 base_row_version 冲突：409 且冲突进表，数据不变。
    let err = store::transfer_owner(
        &mut fx.db,
        &director,
        &now,
        "account",
        &account.id,
        OwnerTransfer {
            owner_id: director.user_id.clone(),
            team_id: None,
            reason: None,
            base_row_version: Some(99),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Conflict, "409");
    let conflicts = store::get_i64(
        fx.db.conn(),
        "SELECT COUNT(*) FROM conflict WHERE entity='account' AND entity_id=?1 AND conflict_fields LIKE '%owner_id%' AND status='open'",
        [account.id.as_str()],
    )
    .unwrap();
    assert_eq!(conflicts, 1, "乐观锁失败要进 conflict 表");
    let row = store::get_account(fx.db.conn(), &account.id).unwrap();
    assert_eq!(row.owner_id, rep.user_id, "冲突时数据不变");
}

#[test]
fn s9_a6_owner_team_id_bypass() {
    // F1 反例：rep 跨团队转交时伪造 team_id=本团队，仍必须 403「跨团队」。
    let mut fx = fixture();
    let now = fx.now.clone();
    let rep = fx.rep.clone();
    let rep_b = fx.rep_b.clone();
    let account = insert_account(&mut fx, &rep, "伪造团队客户", AccountStatus::Active).unwrap();
    let err = store::transfer_owner(
        &mut fx.db,
        &rep,
        &now,
        "account",
        &account.id,
        OwnerTransfer {
            owner_id: rep_b.user_id.clone(),
            team_id: Some(rep.team_id.clone()),
            reason: None,
            base_row_version: Some(1),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);
    assert!(err.message.contains("跨团队"), "{}", err.message);
    assert_eq!(err.details.as_ref().unwrap()["reason"], "E_OWNER_DENIED");
    let row = store::get_account(fx.db.conn(), &account.id).unwrap();
    assert_eq!(row.owner_id, rep.user_id, "伪造 team_id 不得改归属");
    assert_eq!(row.team_id, rep.team_id, "团队不变");
    assert!(denied_audits(&fx.db, &account.id) >= 1);
}

#[test]
fn s9_a6_owner_missing_version() {
    // F2 反例：缺失 base_row_version → 409 + conflict，绝不放行。
    let mut fx = fixture();
    let now = fx.now.clone();
    let rep = fx.rep.clone();
    let manager = fx.manager.clone();
    let account = insert_account(&mut fx, &rep, "缺版本客户", AccountStatus::Active).unwrap();
    let contract = add_contract(&mut fx, &rep, &account.id, ContractStatus::Draft).unwrap();
    for (entity, id) in [
        ("account", account.id.clone()),
        ("contract", contract.clone()),
    ] {
        let err = store::transfer_owner(
            &mut fx.db,
            &manager,
            &now,
            entity,
            &id,
            OwnerTransfer {
                owner_id: manager.user_id.clone(),
                team_id: None,
                reason: None,
                base_row_version: None,
            },
        )
        .unwrap_err();
        assert_eq!(err.code, crm_core::ErrorCode::Conflict, "{entity}");
        assert_eq!(
            err.details.as_ref().unwrap()["missing_base_row_version"],
            json!(true)
        );
        let conflicts = store::get_i64(
            fx.db.conn(),
            "SELECT COUNT(*) FROM conflict WHERE entity=?1 AND entity_id=?2 AND status='open' AND conflict_fields LIKE '%owner_id%' AND conflict_fields LIKE '%team_id%'",
            rusqlite::params![entity, id.as_str()],
        )
        .unwrap();
        assert_eq!(conflicts, 1, "{entity} 缺版本要进 conflict 表");
    }
    let row = store::get_account(fx.db.conn(), &account.id).unwrap();
    assert_eq!(row.owner_id, rep.user_id, "缺版本时数据不变");
    assert_eq!(row.row_version, 1);
}

/// 离线改归属 → server Rejected，客户端保留本地内容并在红点列表可见。
#[test]
fn s9_a6_rejected_visible() {
    let mut server = fixture();
    let now = server.now.clone();
    let rep = server.rep.clone();
    let rep_b = server.rep_b.clone();
    server
        .db
        .conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let client_path = dir.path().join("client.db");
    std::fs::copy(server.db.path().unwrap(), &client_path).unwrap();
    let mut client = Db::open(&client_path, &test_key()).unwrap();
    client.migrate().unwrap();

    let account = match store::create_account(
        &mut client,
        &rep,
        &now,
        NewAccount {
            name: "离线改归属客户".into(),
            ..Default::default()
        },
    )
    .unwrap()
    {
        store::CreateAccountOutcome::Created(a) => a,
        store::CreateAccountOutcome::Duplicates(_) => panic!("夹具不应重复"),
    };
    let server_db = std::mem::replace(&mut server.db, Db::open_memory(&test_key()).unwrap());
    let t = DirectTransport::new(server_db, rep.clone(), &now);
    let first = do_sync(&mut client, &rep, &now, &t);
    assert!(first.ok(), "{:?}", first.errors);

    // 离线：把本地客户转给另一个团队的 rep_b（本地乐观写入 + change_log）。
    client
        .conn()
        .execute(
            "UPDATE account SET owner_id=?2, team_id=?3, row_version=row_version+1 WHERE id=?1",
            rusqlite::params![
                account.id.as_str(),
                rep_b.user_id.as_str(),
                rep_b.team_id.as_str()
            ],
        )
        .unwrap();
    let local = store::get_account(client.conn(), &account.id).unwrap();
    let payload = serde_json::to_value(&local).unwrap();
    store::append_change(
        client.conn(),
        "account",
        account.id.as_str(),
        ChangeOp::Upsert,
        local.row_version,
        &payload,
        None,
        &rep.device_id,
        &now,
    )
    .unwrap();

    let report = do_sync(&mut client, &rep, &now, &t);
    assert_eq!(report.rejected, 1, "{:?}", report.errors);
    let (state, last_error): (String, Option<String>) = client
        .conn()
        .query_row(
            "SELECT state, last_error FROM sync_entity WHERE entity='account' AND entity_id=?1",
            [account.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(state, "rejected");
    assert_eq!(last_error.as_deref(), Some("E_OWNER_DENIED"));

    let items = sync::rejected_items(&client).unwrap();
    assert_eq!(items.len(), 1, "红点列表能看到被拒记录");
    assert_eq!(items[0]["entity_id"], json!(account.id.as_str()));
    assert_eq!(items[0]["last_error"], json!("E_OWNER_DENIED"));
    assert_eq!(
        items[0]["local_fields"]["owner_id"],
        json!(rep_b.user_id.as_str()),
        "列表展示本地内容而不是服务端旧值"
    );

    // 本地内容保留；服务端归属未被改。
    let kept = store::get_account(client.conn(), &account.id).unwrap();
    assert_eq!(kept.owner_id, rep_b.user_id);
    assert_eq!(kept.team_id, rep_b.team_id);
    assert_eq!(kept.name, "离线改归属客户");
    assert!(kept.deleted_at.is_none());
    let srv = t.db.borrow();
    let server_row = store::get_account(srv.conn(), &account.id).unwrap();
    assert_eq!(server_row.owner_id, rep.user_id, "被拒后服务端归属不变");
    let denied = store::get_i64(
        srv.conn(),
        "SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND result='denied' AND field_changes LIKE '%owner_id%'",
        [account.id.as_str()],
    )
    .unwrap();
    assert!(denied >= 1, "服务端拒绝要写 denied 审计");
}

/// 被拒后再次 pull：不自动覆盖本地归属、不静默删除；重试/放弃路径可用。
#[test]
fn s9_a6_rejected_no_silent() {
    let mut server = fixture();
    let now = server.now.clone();
    let rep = server.rep.clone();
    let rep_b = server.rep_b.clone();
    let admin = server.admin.clone();
    server
        .db
        .conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let client_path = dir.path().join("client.db");
    std::fs::copy(server.db.path().unwrap(), &client_path).unwrap();
    let mut client = Db::open(&client_path, &test_key()).unwrap();
    client.migrate().unwrap();
    let account = match store::create_account(
        &mut client,
        &rep,
        &now,
        NewAccount {
            name: "不静默客户".into(),
            ..Default::default()
        },
    )
    .unwrap()
    {
        store::CreateAccountOutcome::Created(a) => a,
        store::CreateAccountOutcome::Duplicates(_) => panic!("夹具不应重复"),
    };
    let server_db = std::mem::replace(&mut server.db, Db::open_memory(&test_key()).unwrap());
    let t = DirectTransport::new(server_db, rep.clone(), &now);
    assert!(do_sync(&mut client, &rep, &now, &t).ok());

    client
        .conn()
        .execute(
            "UPDATE account SET owner_id=?2, team_id=?3, row_version=row_version+1 WHERE id=?1",
            rusqlite::params![
                account.id.as_str(),
                rep_b.user_id.as_str(),
                rep_b.team_id.as_str()
            ],
        )
        .unwrap();
    let local = store::get_account(client.conn(), &account.id).unwrap();
    let payload = serde_json::to_value(&local).unwrap();
    store::append_change(
        client.conn(),
        "account",
        account.id.as_str(),
        ChangeOp::Upsert,
        local.row_version,
        &payload,
        None,
        &rep.device_id,
        &now,
    )
    .unwrap();
    assert_eq!(do_sync(&mut client, &rep, &now, &t).rejected, 1);

    // 服务端同时改了名称：pull 应只合并非冲突字段，本地被拒归属保留。
    {
        let mut srv = t.db.borrow_mut();
        store::update_account(
            &mut srv,
            &admin,
            &now,
            &account.id,
            AccountPatch {
                name: Some("服务端改名".into()),
                ..Default::default()
            },
            None,
        )
        .unwrap();
    }
    let report = do_sync(&mut client, &rep, &now, &t);
    assert!(report.ok(), "{:?}", report.errors);
    let after_pull = store::get_account(client.conn(), &account.id).unwrap();
    assert_eq!(after_pull.owner_id, rep_b.user_id, "不静默回滚归属");
    assert_eq!(after_pull.team_id, rep_b.team_id, "不静默回滚团队");
    assert_eq!(after_pull.name, "服务端改名", "其他字段照常合并");
    assert!(after_pull.deleted_at.is_none(), "不静默删除本地记录");
    let state: String = client
        .conn()
        .query_row(
            "SELECT state FROM sync_entity WHERE entity='account' AND entity_id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(state, "rejected", "被拒状态保持可见");

    // 重新提交：恢复 idle（下一轮仍会被拒，直到权限/目标改变）。
    sync::retry_rejected(&client, &now, "account", account.id.as_str()).unwrap();
    let state: String = client
        .conn()
        .query_row(
            "SELECT state FROM sync_entity WHERE entity='account' AND entity_id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(state, "idle");
    assert_eq!(do_sync(&mut client, &rep, &now, &t).rejected, 1);

    // 放弃并拉 server 版本：本地归属回到服务端值，名称保留服务端内容。
    sync::discard_rejected(&mut client, &rep, &now, "account", account.id.as_str()).unwrap();
    let reverted = store::get_account(client.conn(), &account.id).unwrap();
    assert_eq!(reverted.owner_id, rep.user_id, "放弃后取 server 归属");
    assert_eq!(reverted.team_id, rep.team_id);
    assert_eq!(reverted.name, "服务端改名");
    let (state, last_error): (String, Option<String>) = client
        .conn()
        .query_row(
            "SELECT state, last_error FROM sync_entity WHERE entity='account' AND entity_id=?1",
            [account.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(state, "idle");
    assert!(last_error.is_none());
}

/// F3：拒绝结果不写幂等缓存；条件修复后“重新提交”必须能真正重新裁决并成功。
#[test]
fn s9_a6_rejected_retry_after_fix() {
    let mut server = fixture();
    let now = server.now.clone();
    let rep = server.rep.clone();
    let rep_b = server.rep_b.clone();
    server
        .db
        .conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let client_path = dir.path().join("client.db");
    std::fs::copy(server.db.path().unwrap(), &client_path).unwrap();
    let mut client = Db::open(&client_path, &test_key()).unwrap();
    client.migrate().unwrap();
    let account = match store::create_account(
        &mut client,
        &rep,
        &now,
        NewAccount {
            name: "修复后重试客户".into(),
            ..Default::default()
        },
    )
    .unwrap()
    {
        store::CreateAccountOutcome::Created(a) => a,
        store::CreateAccountOutcome::Duplicates(_) => panic!("夹具不应重复"),
    };
    let server_db = std::mem::replace(&mut server.db, Db::open_memory(&test_key()).unwrap());
    let t = DirectTransport::new(server_db, rep.clone(), &now);
    assert!(do_sync(&mut client, &rep, &now, &t).ok());

    client
        .conn()
        .execute(
            "UPDATE account SET owner_id=?2, team_id=?3, row_version=row_version+1 WHERE id=?1",
            rusqlite::params![
                account.id.as_str(),
                rep_b.user_id.as_str(),
                rep_b.team_id.as_str()
            ],
        )
        .unwrap();
    let local = store::get_account(client.conn(), &account.id).unwrap();
    let payload = serde_json::to_value(&local).unwrap();
    store::append_change(
        client.conn(),
        "account",
        account.id.as_str(),
        ChangeOp::Upsert,
        local.row_version,
        &payload,
        None,
        &rep.device_id,
        &now,
    )
    .unwrap();
    assert_eq!(do_sync(&mut client, &rep, &now, &t).rejected, 1);

    // 修复条件：把目标用户移入本团队（同团队 rep 允许转交）。
    {
        let srv = t.db.borrow();
        srv.conn()
            .execute(
                "UPDATE user SET team_id=?2 WHERE id=?1",
                rusqlite::params![rep_b.user_id.as_str(), rep.team_id.as_str()],
            )
            .unwrap();
    }
    sync::retry_rejected(&client, &now, "account", account.id.as_str()).unwrap();
    let report = do_sync(&mut client, &rep, &now, &t);
    assert_eq!(
        report.rejected, 0,
        "修复后重试不得复用旧 Rejected：{:?}",
        report.errors
    );
    assert!(report.ok(), "{:?}", report.errors);

    let srv = t.db.borrow();
    let server_row = store::get_account(srv.conn(), &account.id).unwrap();
    assert_eq!(server_row.owner_id, rep_b.user_id, "重试后服务端接受转交");
    assert_eq!(server_row.team_id, rep.team_id);
    let (state, last_error): (String, Option<String>) = client
        .conn()
        .query_row(
            "SELECT state, last_error FROM sync_entity WHERE entity='account' AND entity_id=?1",
            [account.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(state, "idle");
    assert!(last_error.is_none());
    let kept = store::get_account(client.conn(), &account.id).unwrap();
    assert_eq!(kept.owner_id, rep_b.user_id, "本地内容不被静默回滚");
}
