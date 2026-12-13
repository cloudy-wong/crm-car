//! SQLCipher 存储、迁移与统一写入链。
//!
//! 写入链：M7 鉴权 → 业务变更 → M10 审计 → M11 缓存失效，全部在同一事务；审计失败整体回滚。
//! 跨模块只经 id 外键 + 应用服务，禁止在模块外直接 UPDATE 其他表（`scripts/static_check.py` 兜底）。

pub mod accounts;
pub mod admin;
pub mod custom;
pub mod opps;
pub mod sync_apply;

pub use crate::models::{AuditAction, AuditResult};
pub use accounts::*;
pub use custom::*;
pub use opps::*;

use crate::crypto::MasterKey;
use crate::foundation::{canonical_json, sha256_hex, AppError, Id, Locale, Result};
use crate::models::*;
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const MIGRATIONS: &[(&str, &str, &str)] = &[
    (
        "0001_init",
        include_str!("../../../migrations/0001_init.sql"),
        include_str!("../../../migrations/0001_init.down.sql"),
    ),
    (
        "0002_triggers",
        include_str!("../../../migrations/0002_triggers.sql"),
        include_str!("../../../migrations/0002_triggers.down.sql"),
    ),
    (
        "0003_sync_client",
        include_str!("../../../migrations/0003_sync_client.sql"),
        include_str!("../../../migrations/0003_sync_client.down.sql"),
    ),
    (
        "0004_identity_admin",
        include_str!("../../../migrations/0004_identity_admin.sql"),
        include_str!("../../../migrations/0004_identity_admin.down.sql"),
    ),
    (
        "0006_perf_indexes",
        include_str!("../../../migrations/0006_perf_indexes.sql"),
        include_str!("../../../migrations/0006_perf_indexes.down.sql"),
    ),
    (
        "0005_attachments_blob",
        include_str!("../../../migrations/0005_attachments_blob.sql"),
        include_str!("../../../migrations/0005_attachments_blob.down.sql"),
    ),
];

pub struct Db {
    conn: Connection,
    key: MasterKey,
    path: Option<PathBuf>,
}

impl Db {
    /// 打开加密库：先 `PRAGMA key`，再设置 journal（施工手册 §11.2）。
    pub fn open(path: &Path, key: &MasterKey) -> Result<Self> {
        if path.exists() {
            // 已有库：size 0 视为新建
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(&format!("PRAGMA key = \"{}\";", key.sqlcipher_pragma()))
            .map_err(|e| AppError::internal(format!("SQLCipher key 设置失败：{e}")))?;
        conn.execute_batch("PRAGMA cipher_compatibility = 4;")
            .map_err(|e| AppError::internal(format!("SQLCipher 兼容性设置失败：{e}")))?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;
             PRAGMA wal_autocheckpoint = 10000;",
        )?;
        // 触发一次读，确认 key 正确（SQLCipher 在第一次实际读时校验）。
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|e| {
            AppError::denied(format!(
                "无法打开加密库（密钥错误或文件不是 SQLCipher）：{e}"
            ))
        })?;
        Ok(Db {
            conn,
            key: key.clone(),
            path: Some(path.to_path_buf()),
        })
    }

    pub fn open_memory(key: &MasterKey) -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(&format!("PRAGMA key = \"{}\";", key.sqlcipher_pragma()))?;
        conn.execute_batch("PRAGMA cipher_compatibility = 4;")?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        Ok(Db {
            conn,
            key: key.clone(),
            path: None,
        })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub fn key(&self) -> &MasterKey {
        &self.key
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn migrate(&mut self) -> Result<()> {
        let current: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (idx, (name, up, _down)) in MIGRATIONS.iter().enumerate() {
            let version = (idx + 1) as i64;
            if version <= current {
                continue;
            }
            let tx = self.conn.transaction()?;
            tx.execute_batch(up)
                .map_err(|e| AppError::internal(format!("迁移 {name} 失败：{e}")))?;
            tx.commit()?;
            let now: i64 = self
                .conn
                .query_row("PRAGMA user_version", [], |r| r.get(0))?;
            if now != version {
                return Err(AppError::internal(format!(
                    "迁移 {name} 未写入 user_version={version}，实际 {now}"
                )));
            }
        }
        Ok(())
    }

    /// 回滚到空库（迁移可逆的验收路径）。
    pub fn migrate_down_all(&mut self) -> Result<()> {
        let current: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?;
        // 回滚脚本里的 `PRAGMA foreign_keys = OFF` 在事务内是 no-op；必须在事务外先关，
        // 否则被引用表（如 attachment）先于引用方（contract）DROP 时会报 FOREIGN KEY constraint failed。
        self.conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
        let outcome = (|| -> Result<()> {
            for idx in (0..MIGRATIONS.len()).rev() {
                let version = (idx + 1) as i64;
                let (name, _up, down) = MIGRATIONS[idx];
                if version > current {
                    continue;
                }
                let tx = self.conn.transaction()?;
                tx.execute_batch(down)
                    .map_err(|e| AppError::internal(format!("回滚 {name} 失败：{e}")))?;
                tx.commit()?;
            }
            Ok(())
        })();
        let restored = self.conn.execute_batch("PRAGMA foreign_keys = ON;");
        if let Err(e) = outcome {
            let _ = self.conn.execute_batch("PRAGMA foreign_keys = ON;");
            return Err(e);
        }
        restored?;
        Ok(())
    }

    pub fn user_version(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }
}

// ---------------------------------------------------------------------------
// 事务与统一写入链
// ---------------------------------------------------------------------------

pub struct WriteCtx {
    pub actor: Actor,
    pub module: &'static str,
    pub action: AuditAction,
    pub entity: String,
    pub entity_id: String,
    pub reason: Option<String>,
    pub batch_id: Option<String>,
    pub field_changes: Value,
    pub now: Option<String>,
}

impl WriteCtx {
    pub fn new(
        actor: &Actor,
        module: &'static str,
        action: AuditAction,
        entity: impl Into<String>,
        entity_id: impl Into<String>,
    ) -> Self {
        WriteCtx {
            actor: actor.clone(),
            module,
            action,
            entity: entity.into(),
            entity_id: entity_id.into(),
            reason: None,
            batch_id: None,
            field_changes: json!([]),
            now: None,
        }
    }

    pub fn reason(mut self, reason: Option<String>) -> Self {
        self.reason = reason;
        self
    }

    pub fn batch(mut self, batch: Option<String>) -> Self {
        self.batch_id = batch;
        self
    }

    pub fn changes(mut self, changes: Value) -> Self {
        self.field_changes = changes;
        self
    }

    pub fn at(mut self, now: &str) -> Self {
        self.now = Some(now.to_string());
        self
    }
}

#[derive(Clone, Copy)]
pub struct ScopeRecord<'a> {
    pub owner_id: &'a Id,
    pub team_path: &'a str,
}

/// 统一写入链。`op` ∈ {C,R,U,D,X,B,F}；`f` 内只做本实体写入。
pub fn write<T>(
    db: &mut Db,
    ctx: WriteCtx,
    op: char,
    scope: Option<ScopeRecord<'_>>,
    f: impl FnOnce(&Transaction<'_>) -> Result<T>,
) -> Result<T> {
    let allowed = crate::rules::role_can(ctx.actor.role, ctx.module, op);
    let in_scope = scope
        .map(|s| crate::rules::scope_allows(&ctx.actor, s.owner_id, s.team_path))
        .unwrap_or(true);
    if !allowed {
        audit_denied(db.conn_mut(), &ctx, "角色无模块权限");
        return Err(AppError::denied(format!(
            "角色 {} 无 {} 模块 {} 权限",
            ctx.actor.role.as_str(),
            ctx.module,
            op
        )));
    }
    if !in_scope {
        audit_denied(db.conn_mut(), &ctx, "记录不在数据范围内");
        return Err(AppError::denied("记录不在当前用户数据范围内"));
    }

    let tx = db.conn_mut().transaction()?;
    let value = f(&tx)?;
    insert_audit(&tx, &ctx, AuditResult::Success)?;
    bump_epoch(&tx, &ctx.entity)?;
    tx.commit()?;
    Ok(value)
}

// ---------------------------------------------------------------------------
// S9.A6 归属转交（唯一可写 owner_id/team_id 的普通业务写入助手）
// ---------------------------------------------------------------------------

/// 转交入参：`team_id` 可选；`base_row_version` 用于乐观锁（不匹配进 conflict 表）。
#[derive(Clone, Debug)]
pub struct OwnerTransfer {
    pub owner_id: Id,
    pub team_id: Option<Id>,
    pub reason: Option<String>,
    pub base_row_version: Option<i64>,
}

fn owner_entity_table(entity: &str) -> Result<(&'static str, &'static str, bool)> {
    Ok(match entity {
        "account" => ("account", "M1", true),
        "opportunity" => ("opportunity", "M3", true),
        "task" => ("task", "M5", false),
        other => {
            return Err(AppError::validation(format!(
                "该实体不支持归属转交：{other}"
            )))
        }
    })
}

/// 转交当前记录的归属范围（用于 M7 scope 预判；contract 继承客户范围）。
fn owner_scope_of(conn: &rusqlite::Connection, entity: &str, row: &Value) -> Result<(Id, String)> {
    if entity == "contract" {
        let account_id = row.get("account_id").and_then(|v| v.as_str()).unwrap_or("");
        let (owner, team): (String, String) = conn.query_row(
            "SELECT owner_id, team_id FROM account WHERE id=?1",
            [account_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        return Ok((
            Id::from_str_checked(&owner)?,
            team_path(conn, &Id::from_str_checked(&team)?)?,
        ));
    }
    let owner = Id::from_str_checked(row.get("owner_id").and_then(|v| v.as_str()).unwrap_or(""))?;
    let team = match row.get("team_id").and_then(|v| v.as_str()) {
        Some(team) => Id::from_str_checked(team)?,
        None => load_user(conn, &owner)?.team_id,
    };
    Ok((owner, team_path(conn, &team)?))
}

fn insert_owner_conflict(
    conn: &rusqlite::Connection,
    entity: &str,
    entity_id: &Id,
    server_rv: i64,
    client_rv: i64,
    server_fields: &Value,
    owner_id: &Id,
    team_id: Option<&Id>,
    reason: Option<&str>,
    now: &str,
) -> Result<Id> {
    let id = Id::new();
    let mut client = json!({
        "owner_id": owner_id.as_str(),
        "base_row_version": client_rv,
    });
    if let Some(team) = team_id {
        client["team_id"] = json!(team.as_str());
    }
    if let Some(reason) = reason {
        client["reason"] = json!(reason);
    }
    conn.execute(
        "INSERT INTO conflict (id, entity, entity_id, server_row_version, client_row_version, client_change_id, server_fields, client_fields, conflict_fields, status, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,'open',?10)",
        params![
            id.as_str(),
            entity,
            entity_id.as_str(),
            server_rv,
            client_rv,
            Id::new().as_str(),
            canonical_json(server_fields),
            canonical_json(&client),
            serde_json::to_string(&["owner_id", "team_id"])?,
            now,
        ],
    )?;
    Ok(id)
}

/// 受控转交：只允许 admin/director/manager 在 scope 内修改 owner/team，
/// 目标必须 active；`base_row_version` 不匹配时写 conflict 表并返回 409。
pub fn transfer_owner(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    entity: &str,
    entity_id: &Id,
    input: OwnerTransfer,
) -> Result<Value> {
    // 合同表没有 owner_id；合同的归属完全继承客户。`/contracts/:id/owner`
    // 等价于转交该合同所属客户（审计落在 account），返回合同最新快照。
    if entity == "contract" {
        let current = row_to_json(db.conn(), "contract", entity_id.as_str())?
            .ok_or_else(|| AppError::not_found("合同不存在"))?;
        let contract_rv = current
            .get("row_version")
            .and_then(|v| v.as_i64())
            .unwrap_or(1);
        let base = input.base_row_version.unwrap_or(0);
        if input.base_row_version.is_none() || base != contract_rv {
            insert_owner_conflict(
                db.conn(),
                "contract",
                entity_id,
                contract_rv,
                base,
                &current,
                &input.owner_id,
                None,
                input.reason.as_deref(),
                now,
            )?;
            return Err(
                AppError::conflict("归属已被他人修改，需冲突裁决（BR-07）").with_details(json!({
                    "reason": "CONFLICT",
                    "conflict_fields": ["owner_id", "team_id"],
                    "server_row_version": contract_rv,
                    "client_row_version": base,
                    "missing_base_row_version": input.base_row_version.is_none(),
                })),
            );
        }
        let account_id = Id::from_str_checked(
            current
                .get("account_id")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
        )?;
        // 合同无 owner 列，归属继承客户；父客户按它自己的当前版本做乐观锁，
        // 避免合同版本匹配但父客户已被并发修改时静默覆盖。
        let parent_rv: i64 = db.conn().query_row(
            "SELECT row_version FROM account WHERE id=?1",
            [account_id.as_str()],
            |r| r.get(0),
        )?;
        transfer_owner(
            db,
            actor,
            now,
            "account",
            &account_id,
            OwnerTransfer {
                owner_id: input.owner_id,
                team_id: input.team_id,
                reason: input.reason,
                base_row_version: Some(parent_rv),
            },
        )?;
        return row_to_json(db.conn(), "contract", entity_id.as_str())?
            .ok_or_else(|| AppError::not_found("合同不存在"));
    }
    let (table, module, has_team) = owner_entity_table(entity)?;
    let current = row_to_json(db.conn(), table, entity_id.as_str())?
        .ok_or_else(|| AppError::not_found("记录不存在"))?;
    if current
        .get("deleted_at")
        .map(|v| !v.is_null())
        .unwrap_or(false)
    {
        return Err(AppError::denied("已删除记录不能转交"));
    }
    let current_rv = current
        .get("row_version")
        .and_then(|v| v.as_i64())
        .unwrap_or(1);
    // 缺失版本同样视为不可安全覆盖：409 + conflict，绝不静默改归属。
    let base = input.base_row_version.unwrap_or(0);
    if input.base_row_version.is_none() || base != current_rv {
        insert_owner_conflict(
            db.conn(),
            entity,
            entity_id,
            current_rv,
            base,
            &current,
            &input.owner_id,
            input.team_id.as_ref(),
            input.reason.as_deref(),
            now,
        )?;
        return Err(
            AppError::conflict("归属已被他人修改，需冲突裁决（BR-07）").with_details(json!({
                "reason": "CONFLICT",
                "conflict_fields": ["owner_id", "team_id"],
                "server_row_version": current_rv,
                "client_row_version": base,
                "missing_base_row_version": input.base_row_version.is_none(),
            })),
        );
    }
    let target = load_user(db.conn(), &input.owner_id)?;
    // 目标团队只认目标用户的真实团队；客户端 `team_id` 不得参与权限判定，
    // 否则可用「伪造 team_id=本团队」绕过跨团队限制（与 accounts.rs 旧实现同口径）。
    let target_team = target.team_id.clone();
    let target_path = team_path(db.conn(), &target_team)?;
    if let Err(err) =
        crate::rules::validate_transfer(actor, target.status == UserStatus::Active, &target_path)
    {
        let ctx = WriteCtx::new(
            actor,
            module,
            AuditAction::Update,
            entity,
            entity_id.as_str(),
        )
        .at(now)
        .reason(Some(format!("归属转交被拒绝：{}", err.message)))
        .changes(changes_json(vec![
            (
                "owner_id",
                json!(current.get("owner_id").cloned().unwrap_or(Value::Null)),
                json!(target.id.as_str()),
            ),
            (
                "team_id",
                json!(current.get("team_id").cloned().unwrap_or(Value::Null)),
                json!(target_team.as_str()),
            ),
        ]));
        audit_denied(db.conn_mut(), &ctx, "转交规则拒绝");
        return Err(err);
    }
    // 转交授权只由目标用户真实团队决定；客户端显式 team_id 仅作一致性断言。
    if let Some(claimed) = &input.team_id {
        if claimed != &target_team {
            let err = AppError::validation("team_id 必须与目标用户所属团队一致");
            let ctx = WriteCtx::new(
                actor,
                module,
                AuditAction::Update,
                entity,
                entity_id.as_str(),
            )
            .at(now)
            .reason(Some(format!("归属转交被拒绝：{}", err.message)))
            .changes(changes_json(vec![(
                "team_id",
                json!(current.get("team_id").cloned().unwrap_or(Value::Null)),
                json!(claimed.as_str()),
            )]));
            audit_denied(db.conn_mut(), &ctx, "转交参数不一致");
            return Err(err);
        }
    }

    let (record_owner, record_path) = owner_scope_of(db.conn(), entity, &current)?;
    let mut ctx = WriteCtx::new(
        actor,
        module,
        AuditAction::Update,
        entity,
        entity_id.as_str(),
    )
    .at(now)
    .changes(changes_json(vec![
        (
            "owner_id",
            json!(current.get("owner_id").cloned().unwrap_or(Value::Null)),
            json!(target.id.as_str()),
        ),
        (
            "team_id",
            json!(current.get("team_id").cloned().unwrap_or(Value::Null)),
            json!(target_team.as_str()),
        ),
    ]));
    if let Some(reason) = input.reason.clone() {
        ctx = ctx.reason(Some(format!("归属转交：{reason}")));
    } else {
        ctx = ctx.reason(Some("归属转交".into()));
    }
    write(
        db,
        ctx,
        'U',
        Some(ScopeRecord {
            owner_id: &record_owner,
            team_path: &record_path,
        }),
        |tx| {
            if has_team {
                tx.execute(
                    &format!("UPDATE {table} SET owner_id=?2, team_id=?3, updated_at=?4, updated_by=?5, row_version=row_version+1 WHERE id=?1"),
                    params![entity_id.as_str(), target.id.as_str(), target_team.as_str(), now, actor.user_id.as_str()],
                )?;
            } else {
                tx.execute(
                    &format!("UPDATE {table} SET owner_id=?2, updated_at=?3, updated_by=?4, row_version=row_version+1 WHERE id=?1"),
                    params![entity_id.as_str(), target.id.as_str(), now, actor.user_id.as_str()],
                )?;
            }
            let payload = row_to_json(tx, table, entity_id.as_str())?.unwrap_or(json!({}));
            let rv = payload
                .get("row_version")
                .and_then(|v| v.as_i64())
                .unwrap_or(current_rv + 1);
            append_change(
                tx,
                entity,
                entity_id.as_str(),
                ChangeOp::Upsert,
                rv,
                &payload,
                None,
                &actor.device_id,
                now,
            )?;
            Ok(())
        },
    )?;
    row_to_json(db.conn(), table, entity_id.as_str())?
        .ok_or_else(|| AppError::not_found("转交后记录不存在"))
}

pub fn audit_denied(conn: &mut Connection, ctx: &WriteCtx, reason: &str) {
    let tx = match conn.transaction() {
        Ok(t) => t,
        Err(_) => return,
    };
    let mut c = WriteCtx::new(
        &ctx.actor,
        ctx.module,
        ctx.action,
        ctx.entity.clone(),
        ctx.entity_id.clone(),
    );
    // 保留调用方给的细节（例如被忽略的字段名），便于审计复核。
    c.reason = Some(
        match ctx
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(detail) => format!("{reason}：{detail}"),
            None => reason.to_string(),
        },
    );
    c.field_changes = ctx.field_changes.clone();
    c.batch_id = ctx.batch_id.clone();
    c.now = ctx.now.clone();
    let _ = insert_audit(&tx, &c, AuditResult::Denied);
    let _ = tx.commit();
}

pub fn insert_audit(conn: &Connection, ctx: &WriteCtx, result: AuditResult) -> Result<()> {
    let now = ctx
        .now
        .clone()
        .unwrap_or_else(crate::foundation::utc_now_iso);
    let changes = if ctx.field_changes.is_null() {
        json!([])
    } else {
        ctx.field_changes.clone()
    };
    let before_hash = sha256_hex(canonical_json(&changes).as_bytes());
    conn.execute(
        "INSERT INTO audit_log (id, at, actor_id, actor_device, action, entity_type, entity_id, field_changes, before_hash, after_hash, result, batch_id, reason)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            Id::new().as_str(),
            now,
            ctx.actor.user_id.as_str(),
            ctx.actor.device_id,
            ctx.action.as_str(),
            ctx.entity,
            ctx.entity_id,
            canonical_json(&changes),
            before_hash,
            before_hash,
            result.as_str(),
            ctx.batch_id,
            ctx.reason,
        ],
    )?;
    Ok(())
}

/// 显式审计（登录/导出/导入等非实体写入）。
pub fn audit_event(
    conn: &mut Connection,
    actor: &Actor,
    action: AuditAction,
    entity: Option<&str>,
    entity_id: Option<&str>,
    changes: Value,
    result: AuditResult,
    reason: Option<&str>,
) -> Result<()> {
    let tx = conn.transaction()?;
    insert_audit(
        &tx,
        &WriteCtx {
            actor: actor.clone(),
            module: "M10",
            action,
            entity: entity.unwrap_or("").to_string(),
            entity_id: entity_id.unwrap_or("").to_string(),
            reason: reason.map(|s| s.to_string()),
            batch_id: None,
            field_changes: changes,
            now: Some(crate::foundation::utc_now_iso()),
        },
        result,
    )?;
    tx.commit()?;
    Ok(())
}

pub fn bump_epoch(tx: &Transaction<'_>, entity: &str) -> Result<()> {
    let now = crate::foundation::utc_now_iso();
    tx.execute(
        "INSERT INTO cache_epoch(key, epoch, updated_at) VALUES (?1, 1, ?2)
         ON CONFLICT(key) DO UPDATE SET epoch = epoch + 1, updated_at = excluded.updated_at",
        params![entity, now],
    )?;
    tx.execute(
        "INSERT INTO cache_epoch(key, epoch, updated_at) VALUES ('metrics', 1, ?1)
         ON CONFLICT(key) DO UPDATE SET epoch = epoch + 1, updated_at = excluded.updated_at",
        params![now],
    )?;
    Ok(())
}

pub fn cache_epoch(conn: &Connection, key: &str) -> Result<i64> {
    let v: Option<i64> = conn
        .query_row("SELECT epoch FROM cache_epoch WHERE key=?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(v.unwrap_or(0))
}

pub fn changes_json(pairs: Vec<(&str, Value, Value)>) -> Value {
    Value::Array(
        pairs
            .into_iter()
            .map(|(field, before, after)| json!({"field": field, "before": before, "after": after}))
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// 通用读取与校验助手
// ---------------------------------------------------------------------------

pub fn team_path(conn: &Connection, team_id: &Id) -> Result<String> {
    conn.query_row(
        "SELECT path FROM team WHERE id=?1",
        [team_id.as_str()],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| AppError::not_found(format!("团队不存在：{team_id}")))
}

pub fn load_user(conn: &Connection, user_id: &Id) -> Result<User> {
    let sql = "SELECT u.id, u.login, u.display_name, u.email, u.role_id, r.code, r.scope, u.team_id, t.path, u.manager_id, u.status, u.must_change_pwd, u.locale, u.password_hash, u.failed_attempts, u.locked_until
               FROM user u JOIN role r ON r.id=u.role_id JOIN team t ON t.id=u.team_id WHERE u.id=?1 AND u.deleted_at IS NULL";
    conn.query_row(sql, [user_id.as_str()], |row| {
        Ok(User {
            id: Id::from_str_checked(&row.get::<_, String>(0)?).map_err(to_sql_err)?,
            login: row.get(1)?,
            display_name: row.get(2)?,
            email: row.get(3)?,
            role_id: Id::from_str_checked(&row.get::<_, String>(4)?).map_err(to_sql_err)?,
            role_code: RoleCode::parse(&row.get::<_, String>(5)?).map_err(to_sql_err)?,
            scope: Scope::parse(&row.get::<_, String>(6)?).map_err(to_sql_err)?,
            team_id: Id::from_str_checked(&row.get::<_, String>(7)?).map_err(to_sql_err)?,
            team_path: row.get(8)?,
            manager_id: row
                .get::<_, Option<String>>(9)?
                .map(|s| Id::from_str_checked(&s))
                .transpose()
                .map_err(to_sql_err)?,
            status: UserStatus::parse(&row.get::<_, String>(10)?).map_err(to_sql_err)?,
            must_change_pwd: row.get::<_, i64>(11)? != 0,
            locale: Locale::parse(&row.get::<_, String>(12)?).map_err(to_sql_err)?,
            password_hash: row.get(13)?,
            failed_attempts: row.get(14)?,
            locked_until: row.get(15)?,
        })
    })
    .map_err(AppError::from)
}

pub fn actor_from_user(user: &User, device_id: &str) -> Actor {
    Actor {
        user_id: user.id.clone(),
        display_name: user.display_name.clone(),
        role: user.role_code,
        scope: user.scope,
        team_id: user.team_id.clone(),
        team_path: user.team_path.clone(),
        device_id: device_id.to_string(),
        locale: user.locale,
    }
}

pub fn ensure_active_owner(conn: &Connection, user_id: &Id) -> Result<()> {
    let status: Option<String> = conn
        .query_row(
            "SELECT status FROM user WHERE id=?1 AND deleted_at IS NULL",
            [user_id.as_str()],
            |r| r.get(0),
        )
        .optional()?;
    match status.as_deref() {
        Some("active") => Ok(()),
        Some(other) => Err(AppError::validation(format!(
            "owner 必须是 active 用户，当前 {other}"
        ))),
        None => Err(AppError::validation("owner 用户不存在")),
    }
}

pub fn to_sql_err(e: AppError) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::other(e.message)),
    )
}

pub fn id_from_str(raw: &str) -> Result<Id> {
    Id::from_str_checked(raw)
}

pub fn opt_id(raw: Option<String>) -> Result<Option<Id>> {
    raw.map(|s| Id::from_str_checked(&s)).transpose()
}

/// 把实体当前行序列化为 JSON（同步下发/审计用；字段名即列名，不含 UI 结构）。
pub fn row_to_json(conn: &Connection, table: &str, id: &str) -> Result<Option<Value>> {
    let allowed = [
        "account",
        "contact",
        "opportunity",
        "contract",
        "contract_line",
        "product",
        "activity",
        "task",
        "tag",
        "tag_link",
        "attachment",
        "custom_field_def",
        "custom_field_value",
        "saved_view",
        "stage_history",
        "import_batch",
        "import_row_error",
        "merge_log",
    ];
    if !allowed.contains(&table) {
        return Err(AppError::internal(format!("非白名单表：{table}")));
    }
    let mut stmt = conn.prepare(&format!("SELECT * FROM {table} WHERE id=?1"))?;
    let column_names: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
    let mut rows = stmt.query([id])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let mut obj = Map::new();
    for (i, name) in column_names.iter().enumerate() {
        let v = match row.get_ref(i)? {
            rusqlite::types::ValueRef::Null => Value::Null,
            rusqlite::types::ValueRef::Integer(n) => json!(n),
            rusqlite::types::ValueRef::Real(f) => json!(f),
            rusqlite::types::ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
            rusqlite::types::ValueRef::Blob(_) => json!("<blob>"),
        };
        obj.insert(name.clone(), v);
    }
    Ok(Some(Value::Object(obj)))
}

/// 写 change_log（只追加）。payload 用当前实体快照或空对象；墓碑带 deleted_at。
pub fn append_change(
    conn: &Connection,
    entity: &str,
    entity_id: &str,
    op: ChangeOp,
    row_version: i64,
    payload: &Value,
    deleted_at: Option<&str>,
    device_id: &str,
    at: &str,
) -> Result<()> {
    let payload_text = canonical_json(payload);
    conn.execute(
        "INSERT INTO change_log (entity, entity_id, op, entity_row_version, payload, payload_hash, entity_deleted_at, device_id, at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![entity, entity_id, op.as_str(), row_version, payload_text, sha256_hex(payload_text.as_bytes()), deleted_at, device_id, at],
    )?;
    Ok(())
}

pub fn get_i64(conn: &Connection, sql: &str, params: impl rusqlite::Params) -> Result<i64> {
    let v: Option<i64> = conn.query_row(sql, params, |r| r.get(0)).optional()?;
    Ok(v.unwrap_or(0))
}

/// 权限变更立即生效（R-016）：角色/字段可见性写入后 bump permission epoch。
pub fn set_user_role(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    target: &Id,
    role: RoleCode,
    field_visibility: Option<Value>,
) -> Result<()> {
    let role_id: String = db
        .conn()
        .query_row(
            "SELECT id FROM role WHERE code=?1 AND deleted_at IS NULL",
            [role.as_str()],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::validation("角色不存在"))?;
    // S9.A1：旧权限路由也必须遵守 last-admin 保护（降级唯一 active admin → 409）。
    let current: Option<(String, String)> = db
        .conn()
        .query_row(
            "SELECT r.code, u.status FROM user u JOIN role r ON r.id=u.role_id
             WHERE u.id=?1 AND u.deleted_at IS NULL",
            [target.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((current_role, current_status)) = current else {
        return Err(AppError::not_found(format!("用户不存在：{target}")));
    };
    if current_role == "admin" && current_status == "active" && role != RoleCode::Admin {
        if admin::active_admin_count(db.conn())? <= 1 {
            let denied_ctx = WriteCtx::new(
                actor,
                "M7",
                AuditAction::PermissionChange,
                "user",
                target.as_str(),
            )
            .at(now)
            .changes(changes_json(vec![(
                "role_id",
                json!(current_role),
                json!(role.as_str()),
            )]));
            audit_denied(db.conn_mut(), &denied_ctx, "E_LAST_ADMIN");
            let mut err = AppError::conflict("不能降级最后一个 active admin");
            err.details = Some(json!({ "reason": "E_LAST_ADMIN" }));
            return Err(err);
        }
    }
    let before: String = db.conn().query_row(
        "SELECT role_id FROM user WHERE id=?1",
        [target.as_str()],
        |r| r.get(0),
    )?;
    let ctx = WriteCtx::new(
        actor,
        "M7",
        AuditAction::PermissionChange,
        "user",
        target.as_str(),
    )
    .at(now)
    .changes(changes_json(vec![(
        "role_id",
        json!(before),
        json!(role_id.clone()),
    )]));
    write(db, ctx, 'U', None, |tx| {
        tx.execute(
            "UPDATE user SET role_id=?2, updated_at=?3, updated_by=?4, row_version=row_version+1 WHERE id=?1",
            params![target.as_str(), role_id, now, actor.user_id.as_str()],
        )?;
        bump_epoch(tx, "permission")?;
        if let Some(vis) = &field_visibility {
            tx.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES ('field_visibility', ?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
                params![canonical_json(vis), now],
            )?;
        }
        Ok(())
    })
}

pub fn is_unique_violation(err: &rusqlite::Error) -> bool {
    matches!(
        err,
        rusqlite::Error::SqliteFailure(e, _)
            if e.code == rusqlite::ErrorCode::ConstraintViolation
    )
}

pub(crate) fn map_common(
    row: &Row<'_>,
) -> rusqlite::Result<(String, String, String, String, i64, String, Option<String>)> {
    Ok((
        row.get("created_at")?,
        row.get("created_by")?,
        row.get("updated_at")?,
        row.get("updated_by")?,
        row.get("row_version")?,
        row.get("origin_device_id")?,
        row.get("deleted_at")?,
    ))
}
