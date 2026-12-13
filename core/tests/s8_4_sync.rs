//! S8.4-B 本地 ↔ 远端同步：内存直连同一套 server 应用层（push/pull/conflict）。
//!
//! 真实 TCP 的版本见 `server/examples/s8_4_sync.rs` + `scripts/s8_4_sync.sh`。

use crm_core::models::*;
use crm_core::store::{self, Db};
use crm_core::sync;
use crm_core::sync_client::{self, PullBatch, SyncConfig, SyncReport, SyncTransport};
use crm_core::testkit::*;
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
        let cid = crm_core::Id::from_str_checked(id).map_err(|e| e.message)?;
        sync::resolve_conflict(&mut db, &self.actor, &self.now, &cid, resolution, fields)
            .map_err(|e| e.message)
    }
}

/// 第一次 push 实际生效但响应丢失，模拟弱网；用于验证 change_id 幂等。
struct DropFirstResponse {
    inner: DirectTransport,
    dropped: std::cell::Cell<bool>,
}

impl SyncTransport for DropFirstResponse {
    fn push(&self, changes: &[PushChange]) -> Result<Vec<PushResult>, String> {
        let out = self.inner.push(changes);
        if !self.dropped.replace(true) {
            return Err("模拟响应丢失".into());
        }
        out
    }
    fn pull(&self, since: i64, limit: i64) -> Result<PullBatch, String> {
        self.inner.pull(since, limit)
    }
    fn open_conflicts(&self) -> Result<Vec<ConflictRecord>, String> {
        self.inner.open_conflicts()
    }
    fn resolve_conflict(
        &self,
        id: &str,
        resolution: &str,
        fields: Option<serde_json::Map<String, serde_json::Value>>,
    ) -> Result<(), String> {
        self.inner.resolve_conflict(id, resolution, fields)
    }
}

struct FailingTransport;
impl SyncTransport for FailingTransport {
    fn push(&self, _: &[PushChange]) -> Result<Vec<PushResult>, String> {
        Err("网络不可达".into())
    }
    fn pull(&self, _: i64, _: i64) -> Result<PullBatch, String> {
        Err("网络不可达".into())
    }
    fn open_conflicts(&self) -> Result<Vec<ConflictRecord>, String> {
        Err("网络不可达".into())
    }
    fn resolve_conflict(
        &self,
        _: &str,
        _: &str,
        _: Option<serde_json::Map<String, serde_json::Value>>,
    ) -> Result<(), String> {
        Err("网络不可达".into())
    }
}

fn do_sync(db: &mut Db, actor: &Actor, now: &str, t: &dyn SyncTransport) -> SyncReport {
    sync_client::sync_once(db, actor, now, &SyncConfig::default(), t)
}

fn new_account(db: &mut Db, actor: &Actor, now: &str, name: &str, phone: &str) -> Account {
    match store::create_account(
        db,
        actor,
        now,
        NewAccount {
            name: name.into(),
            phone: Some(phone.into()),
            ..Default::default()
        },
    )
    .unwrap()
    {
        store::CreateAccountOutcome::Created(a) => a,
        store::CreateAccountOutcome::Duplicates(_) => panic!("夹具数据不应重复"),
    }
}

fn count_server_changes(server: &Db, entity: &str, id: &crm_core::Id) -> i64 {
    store::get_i64(
        server.conn(),
        "SELECT COUNT(*) FROM change_log WHERE entity=?1 AND entity_id=?2",
        rusqlite::params![entity, id.as_str()],
    )
    .unwrap()
}

#[test]
fn test_s8_4_offline_sync_both_directions() {
    let mut a = fixture();
    let mut b = fixture();
    let mut server = fixture();
    let now = a.now.clone();
    let t = DirectTransport::new(
        std::mem::replace(&mut server.db, Db::open_memory(&test_key()).unwrap()),
        server.admin.clone(),
        &now,
    );

    let a1 = new_account(&mut a.db, &a.admin, &now, "离线客户A", "13800000010");
    let b1 = new_account(&mut b.db, &b.admin, &now, "离线客户B", "13800000011");

    let ra = do_sync(&mut a.db, &a.admin, &now, &t);
    let rb = do_sync(&mut b.db, &b.admin, &now, &t);
    let ra2 = do_sync(&mut a.db, &a.admin, &now, &t);
    assert!(ra.ok(), "{:?}", ra.errors);
    assert!(rb.ok(), "{:?}", rb.errors);
    assert!(ra2.ok(), "{:?}", ra2.errors);

    assert_eq!(
        store::get_account(a.db.conn(), &b1.id).unwrap().name,
        "离线客户B"
    );
    assert_eq!(
        store::get_account(b.db.conn(), &a1.id).unwrap().name,
        "离线客户A"
    );
    assert_eq!(
        store::list_accounts(a.db.conn(), &a.admin, 50, 0)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        store::list_accounts(b.db.conn(), &b.admin, 50, 0)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn test_s8_4_field_merge_and_convergence() {
    let mut a = fixture();
    let mut b = fixture();
    let mut server = fixture();
    let now = a.now.clone();
    let t = DirectTransport::new(
        std::mem::replace(&mut server.db, Db::open_memory(&test_key()).unwrap()),
        server.admin.clone(),
        &now,
    );

    let acc = new_account(&mut a.db, &a.admin, &now, "合并客户", "13800000020");
    do_sync(&mut a.db, &a.admin, &now, &t);
    do_sync(&mut b.db, &b.admin, &now, &t);

    // 离线：A 改名，B 改电话（不相交字段）。
    store::update_account(
        &mut a.db,
        &a.admin,
        &now,
        &acc.id,
        AccountPatch {
            name: Some("合并客户-改名".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    store::update_account(
        &mut b.db,
        &b.admin,
        &now,
        &acc.id,
        AccountPatch {
            phone: Some("13800000029".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    do_sync(&mut a.db, &a.admin, &now, &t);
    let rb = do_sync(&mut b.db, &b.admin, &now, &t);
    assert!(rb.ok(), "{:?}", rb.errors);
    do_sync(&mut a.db, &a.admin, &now, &t);

    let a_row = store::get_account(a.db.conn(), &acc.id).unwrap();
    let b_row = store::get_account(b.db.conn(), &acc.id).unwrap();
    assert_eq!(a_row.name, "合并客户-改名");
    assert_eq!(a_row.phone.as_deref(), Some("13800000029"));
    assert_eq!(b_row.name, "合并客户-改名");
    assert_eq!(b_row.phone.as_deref(), Some("13800000029"));
}

#[test]
fn test_s8_4_conflict_resolve_client_converges() {
    let mut a = fixture();
    let mut b = fixture();
    let mut server = fixture();
    let now = a.now.clone();
    let t = DirectTransport::new(
        std::mem::replace(&mut server.db, Db::open_memory(&test_key()).unwrap()),
        server.admin.clone(),
        &now,
    );

    let acc = new_account(&mut a.db, &a.admin, &now, "冲突客户", "13800000030");
    do_sync(&mut a.db, &a.admin, &now, &t);
    do_sync(&mut b.db, &b.admin, &now, &t);

    store::update_account(
        &mut a.db,
        &a.admin,
        &now,
        &acc.id,
        AccountPatch {
            phone: Some("13900000031".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    store::update_account(
        &mut b.db,
        &b.admin,
        &now,
        &acc.id,
        AccountPatch {
            phone: Some("13900000032".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    do_sync(&mut a.db, &a.admin, &now, &t);
    let rb = do_sync(&mut b.db, &b.admin, &now, &t);
    assert!(rb.conflicts_created >= 1, "{:?}", rb);

    let conflicts = sync::open_conflicts(&b.db, &b.admin).unwrap();
    let conflict = conflicts
        .iter()
        .find(|c| c["entity_id"] == acc.id.as_str())
        .expect("B 应生成电话冲突");
    assert!(conflict["conflict_fields"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "phone"));
    assert_eq!(
        store::get_account(b.db.conn(), &acc.id)
            .unwrap()
            .phone
            .as_deref(),
        Some("13900000032"),
        "冲突未决时保留本地值"
    );

    let cid = crm_core::Id::from_str_checked(conflict["id"].as_str().unwrap()).unwrap();
    sync::resolve_conflict(&mut b.db, &b.admin, &now, &cid, "client", None).unwrap();
    let rb2 = do_sync(&mut b.db, &b.admin, &now, &t);
    assert!(rb2.ok(), "{:?}", rb2.errors);
    do_sync(&mut a.db, &a.admin, &now, &t);

    assert_eq!(
        store::get_account(server_db(&t).conn(), &acc.id)
            .unwrap()
            .phone
            .as_deref(),
        Some("13900000032")
    );
    assert_eq!(
        store::get_account(a.db.conn(), &acc.id)
            .unwrap()
            .phone
            .as_deref(),
        Some("13900000032")
    );
    assert!(sync::open_conflicts(&b.db, &b.admin).unwrap().is_empty());
}

fn server_db(t: &DirectTransport) -> std::cell::Ref<'_, Db> {
    t.db.borrow()
}

#[test]
fn test_s8_4_duplicate_push_after_lost_response() {
    let mut a = fixture();
    let mut server = fixture();
    let now = a.now.clone();
    let inner = DirectTransport::new(
        std::mem::replace(&mut server.db, Db::open_memory(&test_key()).unwrap()),
        server.admin.clone(),
        &now,
    );
    let t = DropFirstResponse {
        inner,
        dropped: std::cell::Cell::new(false),
    };

    let acc = new_account(&mut a.db, &a.admin, &now, "幂等客户", "13800000040");
    let first = do_sync(&mut a.db, &a.admin, &now, &t);
    assert!(!first.ok(), "第一次响应应丢失");
    // 丢响应后同一次 sync 的收尾 pull 会拉回自己的变更并清 pending。
    let second = do_sync(&mut a.db, &a.admin, &now, &t);
    assert!(second.ok(), "{:?}", second.errors);
    let third = do_sync(&mut a.db, &a.admin, &now, &t);
    assert!(third.ok(), "{:?}", third.errors);

    let server = server_db(&t.inner);
    assert_eq!(
        count_server_changes(&server, "account", &acc.id),
        1,
        "重复 push 不得产生第二条 change_log"
    );
    assert_eq!(
        store::get_account(server.conn(), &acc.id)
            .unwrap()
            .row_version,
        1,
        "响应丢失重试不得二次加版本"
    );
}

#[test]
fn test_s8_4_tombstone_sync() {
    let mut a = fixture();
    let mut b = fixture();
    let mut server = fixture();
    let now = a.now.clone();
    let t = DirectTransport::new(
        std::mem::replace(&mut server.db, Db::open_memory(&test_key()).unwrap()),
        server.admin.clone(),
        &now,
    );

    let acc = new_account(&mut a.db, &a.admin, &now, "待删客户", "13800000050");
    do_sync(&mut a.db, &a.admin, &now, &t);
    do_sync(&mut b.db, &b.admin, &now, &t);
    store::delete_account(&mut a.db, &a.admin, &now, &acc.id).unwrap();
    let ra = do_sync(&mut a.db, &a.admin, &now, &t);
    assert!(ra.ok(), "{:?}", ra.errors);
    let rb = do_sync(&mut b.db, &b.admin, &now, &t);
    assert!(rb.ok(), "{:?}", rb.errors);

    assert!(
        store::get_account(b.db.conn(), &acc.id).is_err(),
        "B 应收到墓碑"
    );
    let deleted: Option<String> =
        b.db.conn()
            .query_row(
                "SELECT deleted_at FROM account WHERE id=?1",
                [acc.id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
    assert!(deleted.is_some());
    assert_eq!(
        store::list_accounts(b.db.conn(), &b.admin, 50, 0)
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn test_s8_4_stale_delete_conflict_keeps_data() {
    let mut a = fixture();
    let mut b = fixture();
    let mut server = fixture();
    let now = a.now.clone();
    let t = DirectTransport::new(
        std::mem::replace(&mut server.db, Db::open_memory(&test_key()).unwrap()),
        server.admin.clone(),
        &now,
    );

    let acc = new_account(&mut a.db, &a.admin, &now, "删除冲突客户", "13800000060");
    do_sync(&mut a.db, &a.admin, &now, &t);
    do_sync(&mut b.db, &b.admin, &now, &t);

    // A 离线删除；B 先更新电话并同步。
    store::delete_account(&mut a.db, &a.admin, &now, &acc.id).unwrap();
    store::update_account(
        &mut b.db,
        &b.admin,
        &now,
        &acc.id,
        AccountPatch {
            phone: Some("13800000069".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    do_sync(&mut b.db, &b.admin, &now, &t);

    let ra = do_sync(&mut a.db, &a.admin, &now, &t);
    assert!(
        ra.conflicts_created >= 1,
        "stale delete 必须进冲突：{:?}",
        ra
    );
    let conflicts = sync::open_conflicts(&a.db, &a.admin).unwrap();
    let conflict = conflicts
        .iter()
        .find(|c| c["entity_id"] == acc.id.as_str())
        .expect("A 应有删除冲突");
    assert!(conflict["conflict_fields"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "deleted_at"));

    let cid = crm_core::Id::from_str_checked(conflict["id"].as_str().unwrap()).unwrap();
    sync::resolve_conflict(&mut a.db, &a.admin, &now, &cid, "server", None).unwrap();
    let ra2 = do_sync(&mut a.db, &a.admin, &now, &t);
    assert!(ra2.ok(), "{:?}", ra2.errors);

    let row = store::get_account(a.db.conn(), &acc.id).expect("保留服务端后本地应恢复");
    assert_eq!(row.phone.as_deref(), Some("13800000069"));
    assert_eq!(
        store::get_account(server_db(&t).conn(), &acc.id)
            .unwrap()
            .row_version,
        2
    );
}

#[test]
fn test_s8_4_sync_failure_keeps_local_writes() {
    let mut a = fixture();
    let now = a.now.clone();
    let report = do_sync(&mut a.db, &a.admin, &now, &FailingTransport);
    assert!(!report.ok());
    let acc = new_account(&mut a.db, &a.admin, &now, "断网客户", "13800000070");
    assert_eq!(
        store::get_account(a.db.conn(), &acc.id).unwrap().name,
        "断网客户"
    );
    let missing = do_sync(&mut a.db, &a.admin, &now, &FailingTransport);
    assert!(!missing.ok());
    let status = sync::sync_status(&a.db, &a.admin, &now).unwrap();
    assert_eq!(status["pending_count"].as_i64().unwrap(), 1);
    assert!(status["last_sync_at"].is_string());
}
