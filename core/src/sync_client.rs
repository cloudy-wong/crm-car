//! S8.4-B 同步客户端：本地 SQLCipher ↔ 远端自托管 server。
//!
//! 权威模型：本地为主、远端汇聚。每轮 `sync_once`：
//! 1. 处理本地已裁决的冲突（把裁决结果转成下一轮 push 的基线）；
//! 2. pull 远端 `change_log`（`since` 游标）→ 字段级合并/墓碑/本地冲突；
//! 3. push 本地 `change_log` 中与基线有差异的实体（`change_id` 幂等 + 乐观锁）；
//! 4. 再 pull 一次吸收 merged/裁决后的规范结果；
//! 5. 收口远端因竞态产生的 open 冲突（保留当前服务端值，即本地刚写入的裁决值）。
//!
//! 网络传输由宿主注入（桌面用 ureq；测试用内存直连），本模块不依赖 HTTP 客户端。

use crate::foundation::{Id, Result};
use crate::models::{
    Actor, ChangeOp, ChangeRecord, ConflictRecord, PushChange, PushResult, PushStatus,
};
use crate::store::{self, Db};
use crate::sync;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap};

pub const PULL_LIMIT: i64 = 500;

#[derive(Debug, Clone)]
pub struct PullBatch {
    pub changes: Vec<ChangeRecord>,
    pub next_since: i64,
    pub has_more: bool,
}

/// 宿主注入的传输层：桌面走 HTTP，测试可直连另一套 server 库（仍应实现同一语义）。
pub trait SyncTransport {
    fn push(&self, changes: &[PushChange]) -> std::result::Result<Vec<PushResult>, String>;
    fn pull(&self, since: i64, limit: i64) -> std::result::Result<PullBatch, String>;
    fn open_conflicts(&self) -> std::result::Result<Vec<ConflictRecord>, String>;
    fn resolve_conflict(
        &self,
        id: &str,
        resolution: &str,
        fields: Option<Map<String, Value>>,
    ) -> std::result::Result<(), String>;
}

#[derive(Debug, Clone)]
pub struct SyncConfig {
    pub batch: usize,
    pub max_pages: usize,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            batch: 200,
            max_pages: 40,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SyncReport {
    pub pulled: usize,
    pub pushed: usize,
    pub applied: usize,
    pub merged: usize,
    pub conflicts_created: usize,
    pub conflicts_handled: usize,
    pub remote_conflicts_closed: usize,
    pub rejected: usize,
    pub pending: i64,
    pub pull_cursor: i64,
    pub errors: Vec<String>,
}

impl SyncReport {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

#[derive(Debug, Clone)]
struct Baseline {
    remote_rv: i64,
    base_fields: Map<String, Value>,
    pending_change_id: Option<String>,
    pending_until_rv: Option<i64>,
    state: String,
    attempts: i64,
}

impl Default for Baseline {
    fn default() -> Self {
        Self {
            remote_rv: 0,
            base_fields: Map::new(),
            pending_change_id: None,
            pending_until_rv: None,
            state: "idle".into(),
            attempts: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// sync_state / sync_entity 存取
// ---------------------------------------------------------------------------

fn state_get(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM sync_state WHERE key=?1", [key], |r| {
            r.get::<_, String>(0)
        })
        .optional()?)
}

fn state_set(conn: &Connection, key: &str, value: &str, now: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO sync_state (key, value, updated_at) VALUES (?1,?2,?3)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
        params![key, value, now],
    )?;
    Ok(())
}

fn cursor_get(conn: &Connection, key: &str) -> Result<i64> {
    Ok(state_get(conn, key)?
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0))
}

fn baseline_get(conn: &Connection, entity: &str, entity_id: &str) -> Result<Baseline> {
    let raw: Option<(i64, String, Option<String>, Option<i64>, String, i64)> = conn
        .query_row(
            "SELECT remote_row_version, base_fields, pending_change_id, pending_until_rv, state, attempts
             FROM sync_entity WHERE entity=?1 AND entity_id=?2",
            params![entity, entity_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .optional()?;
    match raw {
        Some((rv, base, pending, until, state, attempts)) => Ok(Baseline {
            remote_rv: rv,
            base_fields: serde_json::from_str(&base).unwrap_or_default(),
            pending_change_id: pending,
            pending_until_rv: until,
            state,
            attempts,
        }),
        None => Ok(Baseline::default()),
    }
}

fn baseline_save(
    conn: &Connection,
    entity: &str,
    entity_id: &str,
    b: &Baseline,
    now: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO sync_entity (entity, entity_id, remote_row_version, base_fields, pending_change_id, pending_until_rv, state, attempts, last_error, updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,NULL,?9)
         ON CONFLICT(entity, entity_id) DO UPDATE SET
           remote_row_version=excluded.remote_row_version,
           base_fields=excluded.base_fields,
           pending_change_id=excluded.pending_change_id,
           pending_until_rv=excluded.pending_until_rv,
           state=excluded.state,
           attempts=excluded.attempts,
           updated_at=excluded.updated_at",
        params![
            entity,
            entity_id,
            b.remote_rv,
            serde_json::to_string(&b.base_fields)?,
            b.pending_change_id.as_deref(),
            b.pending_until_rv,
            b.state,
            b.attempts,
            now
        ],
    )?;
    Ok(())
}

fn baseline_pending(
    conn: &Connection,
    entity: &str,
    entity_id: &str,
    b: &Baseline,
    change_id: &str,
    now: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO sync_entity (entity, entity_id, remote_row_version, base_fields, pending_change_id, state, attempts, updated_at)
         VALUES (?1,?2,?3,?4,?5,'idle',0,?6)
         ON CONFLICT(entity, entity_id) DO UPDATE SET pending_change_id=excluded.pending_change_id, updated_at=excluded.updated_at",
        params![
            entity,
            entity_id,
            b.remote_rv,
            serde_json::to_string(&b.base_fields)?,
            change_id,
            now
        ],
    )?;
    Ok(())
}

fn baseline_error(
    conn: &Connection,
    entity: &str,
    entity_id: &str,
    state: &str,
    attempts: i64,
    err: &str,
    now: &str,
) {
    let _ = conn.execute(
        "UPDATE sync_entity SET state=?3, attempts=?4, last_error=?5, updated_at=?6 WHERE entity=?1 AND entity_id=?2",
        params![entity, entity_id, state, attempts, err, now],
    );
}

fn is_sync_field(entity: &str, key: &str) -> bool {
    key != "deleted_at" && sync::allowed_fields(entity).contains(&key)
}

fn norm(v: Option<&Value>) -> Value {
    v.cloned().unwrap_or(Value::Null)
}

fn diff_fields(
    entity: &str,
    row: &Map<String, Value>,
    base: &Map<String, Value>,
) -> BTreeSet<String> {
    sync::allowed_fields(entity)
        .iter()
        .filter(|k| **k != "deleted_at")
        .filter(|k| norm(row.get(**k)) != norm(base.get(**k)))
        .map(|k| (*k).to_string())
        .collect()
}

fn is_deleted(row: &Map<String, Value>) -> bool {
    row.get("deleted_at").map(|v| !v.is_null()).unwrap_or(false)
}

fn open_conflict_id(conn: &Connection, entity: &str, entity_id: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT id FROM conflict WHERE entity=?1 AND entity_id=?2 AND status='open' ORDER BY created_at DESC LIMIT 1",
            params![entity, entity_id],
            |r| r.get::<_, String>(0),
        )
        .optional()?)
}

fn insert_conflict(
    conn: &Connection,
    id: &str,
    entity: &str,
    entity_id: &str,
    server_rv: i64,
    client_rv: i64,
    client_change_id: &str,
    server_fields: &Value,
    client_fields: &Value,
    conflict_fields: &BTreeSet<String>,
    now: &str,
) -> Result<()> {
    let fields: Vec<&String> = conflict_fields.iter().collect();
    conn.execute(
        "INSERT INTO conflict (id, entity, entity_id, server_row_version, client_row_version, client_change_id, server_fields, client_fields, conflict_fields, status, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,'open',?10)",
        params![
            id,
            entity,
            entity_id,
            server_rv,
            client_rv,
            client_change_id,
            serde_json::to_string(server_fields)?,
            serde_json::to_string(client_fields)?,
            serde_json::to_string(&fields)?,
            now
        ],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// 入口
// ---------------------------------------------------------------------------

/// 执行一轮同步。网络/服务端错误写进 `report.errors`，本地 CRUD 不受影响。
pub fn sync_once(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    cfg: &SyncConfig,
    transport: &dyn SyncTransport,
) -> SyncReport {
    let mut report = SyncReport::default();
    if let Err(e) = process_resolved_conflicts(db, actor, now, &mut report) {
        report
            .errors
            .push(format!("处理本地裁决失败：{}", e.message));
    }
    match pull_all(db, actor, now, cfg, transport, &mut report) {
        Ok(()) => {}
        Err(e) => report.errors.push(format!("pull 失败：{e}")),
    }
    let mut pushed_entities: BTreeSet<(String, String)> = BTreeSet::new();
    match push_all(db, now, cfg, transport, &mut report, &mut pushed_entities) {
        Ok(()) => {}
        Err(e) => report.errors.push(format!("push 失败：{e}")),
    }
    if let Err(e) = pull_all(db, actor, now, cfg, transport, &mut report) {
        report.errors.push(format!("push 后 pull 失败：{e}"));
    }
    if !pushed_entities.is_empty() {
        close_remote_conflicts(transport, &pushed_entities, &mut report);
    }
    let cursor = cursor_get(db.conn(), "pull_since").unwrap_or(0);
    report.pull_cursor = cursor;
    report.pending = pending_count(db.conn(), cursor).unwrap_or(0);
    let _ = state_set(db.conn(), "pull_since", &cursor.to_string(), now);
    let _ = state_set(db.conn(), "pending_count", &report.pending.to_string(), now);
    let _ = state_set(db.conn(), "last_sync_at", now, now);
    let _ = state_set(db.conn(), "last_error", &report.errors.join("；"), now);
    let _ = state_set(
        db.conn(),
        "last_report_json",
        &serde_json::to_string(&report).unwrap_or_else(|_| "{}".into()),
        now,
    );
    report
}

fn pending_count(conn: &Connection, pull_cursor: i64) -> Result<i64> {
    let _ = pull_cursor;
    let cursor = cursor_get(conn, "push_cursor")?;
    let n: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT entity || ':' || entity_id) FROM change_log WHERE seq>?1 AND device_id NOT LIKE 'sync:%'",
        [cursor],
        |r| r.get(0),
    )?;
    Ok(n)
}

fn close_remote_conflicts(
    transport: &dyn SyncTransport,
    pushed: &BTreeSet<(String, String)>,
    report: &mut SyncReport,
) {
    match transport.open_conflicts() {
        Ok(list) => {
            for c in list {
                let key = (c.entity.clone(), c.entity_id.clone());
                if !pushed.contains(&key) {
                    continue;
                }
                // 本地裁决已写入远端；远端冲突保留当前服务端值即可收口。
                match transport.resolve_conflict(c.id.as_str(), "server", None) {
                    Ok(()) => report.remote_conflicts_closed += 1,
                    Err(e) => report
                        .errors
                        .push(format!("收口远端冲突 {} 失败：{e}", c.id.as_str())),
                }
            }
        }
        Err(e) => report.errors.push(format!("读取远端冲突失败：{e}")),
    }
}

// ---------------------------------------------------------------------------
// pull：远端 change_log → 本地业务表
// ---------------------------------------------------------------------------

fn pull_all(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    cfg: &SyncConfig,
    transport: &dyn SyncTransport,
    report: &mut SyncReport,
) -> std::result::Result<(), String> {
    let mut cursor = cursor_get(db.conn(), "pull_since").unwrap_or(0);
    for _ in 0..cfg.max_pages {
        let page = transport.pull(cursor, PULL_LIMIT)?;
        let mut progressed = false;
        for change in &page.changes {
            match apply_remote(db, actor, now, change, report) {
                Ok(()) => {
                    cursor = change.seq;
                    progressed = true;
                    report.pulled += 1;
                }
                Err(e) => {
                    let _ = state_set(db.conn(), "pull_since", &cursor.to_string(), now);
                    return Err(format!(
                        "应用 {}:{} seq={} 失败：{}",
                        change.entity, change.entity_id, change.seq, e.message
                    ));
                }
            }
        }
        if page.next_since > cursor {
            cursor = page.next_since;
        }
        let _ = state_set(db.conn(), "pull_since", &cursor.to_string(), now);
        if !page.has_more || (page.changes.is_empty() && !progressed) {
            break;
        }
    }
    Ok(())
}

fn apply_remote(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    change: &ChangeRecord,
    report: &mut SyncReport,
) -> Result<()> {
    if sync::table_for(&change.entity).is_none() {
        return Ok(()); // 协议外的实体：跳过，游标仍前进
    }
    let entity_id = match Id::from_str_checked(&change.entity_id) {
        Ok(v) => v,
        Err(_) => return Ok(()),
    };
    let entity_id = entity_id.as_str().to_string();
    let remote: Map<String, Value> = change.fields.as_object().cloned().unwrap_or_default();
    let local = store::sync_apply::current_row(db.conn(), &change.entity, &entity_id)?;
    let baseline = baseline_get(db.conn(), &change.entity, &entity_id)?;
    let existing_conflict = open_conflict_id(db.conn(), &change.entity, &entity_id)?;
    let mut conflict_fields: BTreeSet<String> = BTreeSet::new();
    let local_dirty: BTreeSet<String>;
    let is_delete = change.op == ChangeOp::Delete;

    if let Some(local_row) = &local {
        let lm = local_row.as_object().cloned().unwrap_or_default();
        local_dirty = diff_fields(&change.entity, &lm, &baseline.base_fields);
        let local_deleted = is_deleted(&lm);
        let remote_deleted = remote
            .get("deleted_at")
            .map(|v| !v.is_null())
            .unwrap_or(false);
        if existing_conflict.is_some() {
            // 冲突未决期间服务端又变了：刷新快照，冲突字段取当前全部分歧。
            for key in sync::allowed_fields(&change.entity) {
                if *key == "deleted_at" {
                    continue;
                }
                if lm.get(*key).cloned().unwrap_or(Value::Null)
                    != remote.get(*key).cloned().unwrap_or(Value::Null)
                {
                    conflict_fields.insert((*key).to_string());
                }
            }
            if (remote_deleted && !local_deleted) || (local_deleted && !remote_deleted) {
                conflict_fields.insert("deleted_at".into());
            }
        } else if remote_deleted || is_delete {
            // 墓碑 vs 本地未推送修改：不静默覆盖（S8.3 语义）。
            if !local_deleted && !local_dirty.is_empty() {
                conflict_fields.insert("deleted_at".into());
            }
        } else if local_deleted {
            if change.row_version > baseline.remote_rv {
                conflict_fields.insert("deleted_at".into());
            }
        } else {
            let remote_changed = diff_fields(&change.entity, &remote, &baseline.base_fields);
            for key in local_dirty.intersection(&remote_changed) {
                let lv = lm.get(key).cloned().unwrap_or(Value::Null);
                let rv = remote.get(key).cloned().unwrap_or(Value::Null);
                if lv != rv {
                    conflict_fields.insert(key.clone());
                }
            }
        }
    } else {
        local_dirty = BTreeSet::new();
    }

    let device = format!("sync:{}", change.device_id);
    let tx = db.conn_mut().transaction()?;
    if !(is_delete && local.is_none()) {
        store::sync_apply::apply_remote_change(
            &tx,
            actor,
            now,
            &change.entity,
            &entity_id,
            &remote,
            &conflict_fields,
            &local_dirty,
            &device,
        )?;
    }

    // 基线 = 旧基线 ∪ 远端快照（缺字段的设备只更新可见部分，不把缺失当删除）
    let mut new_base = baseline.base_fields.clone();
    for (k, v) in &remote {
        if is_sync_field(&change.entity, k) || k == "deleted_at" {
            new_base.insert(k.clone(), v.clone());
        }
    }
    let mut pending = baseline.pending_change_id.clone();
    let mut until = baseline.pending_until_rv;
    if until.map(|u| change.row_version >= u).unwrap_or(false) {
        pending = None;
        until = None;
    } else if pending.is_some() && until.is_none() {
        // 丢响应后重试：pull 已看到服务端包含本地全部改动，说明 push 实际已生效，清 pending。
        let all_match = local
            .as_ref()
            .and_then(|v| v.as_object())
            .map(|lm| {
                local_dirty.iter().all(|k| {
                    remote.get(k).cloned().unwrap_or(Value::Null)
                        == lm.get(k).cloned().unwrap_or(Value::Null)
                })
            })
            .unwrap_or(false);
        if all_match && !local_dirty.is_empty() {
            pending = None;
        }
    }
    let state = if conflict_fields.is_empty() {
        baseline.state.clone()
    } else {
        "conflict".to_string()
    };
    baseline_save(
        &tx,
        &change.entity,
        &entity_id,
        &Baseline {
            remote_rv: change.row_version,
            base_fields: new_base.clone(),
            pending_change_id: pending,
            pending_until_rv: until,
            state,
            attempts: baseline.attempts,
        },
        now,
    )?;

    if !conflict_fields.is_empty() {
        let client_rv = local
            .as_ref()
            .and_then(|v| v.get("row_version"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let server_snapshot = if is_delete {
            json!({"id": entity_id, "deleted_at": remote.get("deleted_at").cloned().unwrap_or(Value::Null)})
        } else {
            Value::Object(remote.clone())
        };
        let client_snapshot = local.clone().unwrap_or_else(|| json!({"id": entity_id}));
        let cf = serde_json::to_string(&conflict_fields.iter().collect::<Vec<_>>())?;
        let id = match &existing_conflict {
            Some(id) => id.clone(),
            None => Id::new().as_str().to_string(),
        };
        if existing_conflict.is_some() {
            tx.execute(
                "UPDATE conflict SET server_row_version=?2, client_row_version=?3, server_fields=?4, client_fields=?5, conflict_fields=?6 WHERE id=?1",
                params![
                    id,
                    change.row_version,
                    client_rv,
                    serde_json::to_string(&server_snapshot)?,
                    serde_json::to_string(&client_snapshot)?,
                    cf
                ],
            )?;
        } else {
            insert_conflict(
                &tx,
                &id,
                &change.entity,
                &entity_id,
                change.row_version,
                client_rv,
                &format!("pull:{}", change.seq),
                &server_snapshot,
                &client_snapshot,
                &conflict_fields,
                now,
            )?;
            report.conflicts_created += 1;
        }
        tx.execute(
            "INSERT INTO sync_conflict (conflict_id, base_fields, remote_row_version, processed_at, created_at)
             VALUES (?1,?2,?3,NULL,?4)
             ON CONFLICT(conflict_id) DO UPDATE SET base_fields=excluded.base_fields, remote_row_version=excluded.remote_row_version",
            params![
                id,
                serde_json::to_string(&new_base)?,
                change.row_version,
                now
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// 本地裁决处理
// ---------------------------------------------------------------------------

fn process_resolved_conflicts(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    report: &mut SyncReport,
) -> Result<()> {
    loop {
        let row: Option<(String, String, String, String, String, String, i64)> = db
            .conn()
            .query_row(
                "SELECT c.id, c.entity, c.entity_id, c.resolution, c.server_fields, c.conflict_fields, s.remote_row_version
                 FROM sync_conflict s JOIN conflict c ON c.id=s.conflict_id
                 WHERE s.processed_at IS NULL AND c.status='resolved'
                 ORDER BY c.resolved_at LIMIT 1",
                [],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .optional()?;
        let Some((
            conflict_id,
            entity,
            entity_id,
            resolution,
            server_fields_raw,
            conflict_fields_raw,
            remote_rv,
        )) = row
        else {
            break;
        };
        let server_fields: Map<String, Value> =
            serde_json::from_str(&server_fields_raw).unwrap_or_default();
        let conflict_fields: Vec<String> =
            serde_json::from_str(&conflict_fields_raw).unwrap_or_default();
        let base_fields: Map<String, Value> = db
            .conn()
            .query_row(
                "SELECT base_fields FROM sync_conflict WHERE conflict_id=?1",
                [conflict_id.as_str()],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let tx = db.conn_mut().transaction()?;
        if resolution == "server" {
            let mut apply = Map::new();
            for key in &conflict_fields {
                if let Some(v) = server_fields.get(key) {
                    apply.insert(key.clone(), v.clone());
                }
            }
            if !apply.is_empty() {
                store::sync_apply::apply_server_fields(
                    &tx,
                    actor,
                    now,
                    &entity,
                    &entity_id,
                    &apply,
                    &format!("sync:conflict-{}", conflict_id),
                )?;
            }
        }
        baseline_save(
            &tx,
            &entity,
            &entity_id,
            &Baseline {
                remote_rv,
                base_fields,
                pending_change_id: None,
                pending_until_rv: None,
                state: "idle".into(),
                attempts: 0,
            },
            now,
        )?;
        tx.execute(
            "UPDATE sync_conflict SET processed_at=?2 WHERE conflict_id=?1",
            params![conflict_id, now],
        )?;
        tx.commit()?;
        report.conflicts_handled += 1;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// push：本地 change_log/基线差 → 远端
// ---------------------------------------------------------------------------

fn push_all(
    db: &mut Db,
    now: &str,
    cfg: &SyncConfig,
    transport: &dyn SyncTransport,
    report: &mut SyncReport,
    pushed_entities: &mut BTreeSet<(String, String)>,
) -> std::result::Result<(), String> {
    let cursor = cursor_get(db.conn(), "push_cursor").unwrap_or(0);
    let max_seq: i64 = db
        .conn()
        .query_row("SELECT COALESCE(MAX(seq),0) FROM change_log", [], |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?;
    let mut candidates: BTreeSet<(String, String)> = BTreeSet::new();
    {
        let mut stmt = db
            .conn()
            .prepare(
                "SELECT DISTINCT entity, entity_id FROM change_log WHERE seq>?1 AND entity IN ('account','contact','opportunity','contract','task','activity')",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([cursor], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            candidates.insert(row.map_err(|e| e.to_string())?);
        }
    }
    {
        let mut stmt = db
            .conn()
            .prepare(
                "SELECT entity, entity_id FROM sync_entity WHERE pending_change_id IS NOT NULL",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows {
            candidates.insert(row.map_err(|e| e.to_string())?);
        }
    }
    let list: Vec<(String, String)> = candidates.into_iter().collect();

    for chunk in list.chunks(cfg.batch.max(1)) {
        let mut changes: Vec<PushChange> = Vec::new();
        let mut metas: HashMap<String, (String, String, Baseline, Map<String, Value>)> =
            HashMap::new();
        for (entity, entity_id) in chunk {
            let baseline = baseline_get(db.conn(), entity, entity_id).map_err(|e| e.to_string())?;
            if baseline.state != "idle" {
                continue;
            }
            let Some(local) = store::sync_apply::current_row(db.conn(), entity, entity_id)
                .map_err(|e| e.to_string())?
            else {
                continue;
            };
            let lm = local.as_object().cloned().unwrap_or_default();
            let mut changed = diff_fields(entity, &lm, &baseline.base_fields);
            let local_deleted = is_deleted(&lm);
            let base_deleted = baseline
                .base_fields
                .get("deleted_at")
                .map(|v| !v.is_null())
                .unwrap_or(false);
            let op_delete = local_deleted && !base_deleted;
            let mut fields = Map::new();
            let deleted_at = if op_delete {
                lm.get("deleted_at")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            } else {
                changed.remove("deleted_at");
                for key in &changed {
                    fields.insert(key.clone(), lm.get(key).cloned().unwrap_or(Value::Null));
                }
                // 离线创建的商机需要 account_id 才能服务端重建。
                if entity == "opportunity" && baseline.remote_rv == 0 {
                    if let Some(v) = lm.get("account_id") {
                        fields.insert("account_id".into(), v.clone());
                    }
                }
                None
            };
            if fields.is_empty() && !op_delete {
                if baseline.pending_change_id.is_some() && baseline.pending_until_rv.is_none() {
                    let mut cleared = baseline.clone();
                    cleared.pending_change_id = None;
                    baseline_save(db.conn(), entity, entity_id, &cleared, now)
                        .map_err(|e| e.to_string())?;
                }
                continue;
            }
            let change_id = match &baseline.pending_change_id {
                Some(id) => id.clone(),
                None => {
                    let id = Id::new().as_str().to_string();
                    baseline_pending(db.conn(), entity, entity_id, &baseline, &id, now)
                        .map_err(|e| e.to_string())?;
                    id
                }
            };
            metas.insert(
                change_id.clone(),
                (
                    entity.clone(),
                    entity_id.clone(),
                    baseline.clone(),
                    fields.clone(),
                ),
            );
            changes.push(PushChange {
                change_id: Id::from_str_checked(&change_id).map_err(|e| e.message)?,
                entity: entity.clone(),
                entity_id: Id::from_str_checked(entity_id).map_err(|e| e.message)?,
                op: if op_delete {
                    ChangeOp::Delete
                } else {
                    ChangeOp::Upsert
                },
                base_row_version: Some(baseline.remote_rv),
                fields,
                base_fields: baseline.base_fields.clone(),
                deleted_at,
            });
        }
        if changes.is_empty() {
            continue;
        }
        let results = transport.push(&changes)?;
        for change in &changes {
            let Some(result) = results.iter().find(|r| r.change_id == change.change_id) else {
                return Err(format!(
                    "服务端未返回 change_id={} 的结果",
                    change.change_id.as_str()
                ));
            };
            let (entity, entity_id, baseline, fields) = metas
                .get(change.change_id.as_str())
                .cloned()
                .ok_or_else(|| "push 元数据缺失".to_string())?;
            report.pushed += 1;
            match result.status {
                PushStatus::Applied => {
                    report.applied += 1;
                    let mut base = baseline.base_fields.clone();
                    for (k, v) in &fields {
                        if is_sync_field(&entity, k) {
                            base.insert(k.clone(), v.clone());
                        }
                    }
                    if let Some(d) = &change.deleted_at {
                        base.insert("deleted_at".into(), json!(d));
                    }
                    let tx = db.conn_mut().transaction().map_err(|e| e.to_string())?;
                    baseline_save(
                        &tx,
                        &entity,
                        &entity_id,
                        &Baseline {
                            remote_rv: result.row_version,
                            base_fields: base,
                            pending_change_id: None,
                            pending_until_rv: None,
                            state: "idle".into(),
                            attempts: 0,
                        },
                        now,
                    )
                    .map_err(|e| e.to_string())?;
                    tx.commit().map_err(|e| e.to_string())?;
                    pushed_entities.insert((entity, entity_id));
                }
                PushStatus::Merged => {
                    report.merged += 1;
                    let tx = db.conn_mut().transaction().map_err(|e| e.to_string())?;
                    baseline_save(
                        &tx,
                        &entity,
                        &entity_id,
                        &Baseline {
                            remote_rv: baseline.remote_rv,
                            base_fields: baseline.base_fields.clone(),
                            pending_change_id: baseline.pending_change_id.clone(),
                            pending_until_rv: Some(result.row_version),
                            state: "idle".into(),
                            attempts: 0,
                        },
                        now,
                    )
                    .map_err(|e| e.to_string())?;
                    tx.commit().map_err(|e| e.to_string())?;
                    pushed_entities.insert((entity, entity_id));
                }
                PushStatus::Conflict => {
                    let tx = db.conn_mut().transaction().map_err(|e| e.to_string())?;
                    baseline_save(
                        &tx,
                        &entity,
                        &entity_id,
                        &Baseline {
                            remote_rv: baseline.remote_rv,
                            base_fields: baseline.base_fields.clone(),
                            pending_change_id: None,
                            pending_until_rv: None,
                            state: "conflict".into(),
                            attempts: 0,
                        },
                        now,
                    )
                    .map_err(|e| e.to_string())?;
                    baseline_error(
                        &tx,
                        &entity,
                        &entity_id,
                        "conflict",
                        0,
                        result.reason.as_deref().unwrap_or("远端冲突"),
                        now,
                    );
                    tx.commit().map_err(|e| e.to_string())?;
                    report.errors.push(format!(
                        "push 冲突（等待 pull 生成本地冲突）：{}:{} {:?}",
                        entity, entity_id, result.conflict_fields
                    ));
                }
                PushStatus::Rejected => {
                    report.rejected += 1;
                    let attempts = baseline.attempts + 1;
                    let tx = db.conn_mut().transaction().map_err(|e| e.to_string())?;
                    baseline_save(
                        &tx,
                        &entity,
                        &entity_id,
                        &Baseline {
                            remote_rv: baseline.remote_rv,
                            base_fields: baseline.base_fields.clone(),
                            pending_change_id: None,
                            pending_until_rv: None,
                            state: "rejected".into(),
                            attempts,
                        },
                        now,
                    )
                    .map_err(|e| e.to_string())?;
                    baseline_error(
                        &tx,
                        &entity,
                        &entity_id,
                        "rejected",
                        attempts,
                        result.reason.as_deref().unwrap_or("远端拒绝"),
                        now,
                    );
                    tx.commit().map_err(|e| e.to_string())?;
                    report.errors.push(format!(
                        "push 被拒绝：{}:{} {}",
                        entity,
                        entity_id,
                        result.reason.clone().unwrap_or_default()
                    ));
                }
            }
        }
    }
    let _ = state_set(db.conn(), "push_cursor", &max_seq.to_string(), now);
    Ok(())
}

/// 单元测试/脚本辅助：把本地 `change_log` 游标归零，强制重扫（幂等性验证用）。
pub fn reset_push_cursor(db: &Db, now: &str) -> Result<()> {
    state_set(db.conn(), "push_cursor", "0", now)
}

/// 持久化远端地址与设备 token（SQLCipher 库内；不写明文文件）。
pub fn set_remote_config(db: &Db, server: &str, token: &str, now: &str) -> Result<()> {
    state_set(db.conn(), "remote_server", server, now)?;
    state_set(db.conn(), "remote_token", token, now)?;
    Ok(())
}

pub fn remote_config(db: &Db) -> Result<Option<(String, String)>> {
    let server = state_get(db.conn(), "remote_server")?;
    let token = state_get(db.conn(), "remote_token")?;
    match (server, token) {
        (Some(s), Some(t)) if !s.trim().is_empty() && !t.trim().is_empty() => Ok(Some((s, t))),
        _ => Ok(None),
    }
}

/// 读取同步状态（供桌面托盘/诊断使用）。
pub fn status(db: &Db) -> Result<Value> {
    let get = |key: &str| state_get(db.conn(), key).ok().flatten();
    Ok(json!({
        "pull_since": get("pull_since").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
        "push_cursor": get("push_cursor").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
        "pending_count": get("pending_count").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
        "last_sync_at": get("last_sync_at"),
        "last_error": get("last_error").filter(|v| !v.is_empty()),
        "last_report": get("last_report_json").and_then(|v| serde_json::from_str::<Value>(&v).ok()),
    }))
}
