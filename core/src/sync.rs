//! 同步协议 v1 应用层：push（幂等 + 乐观锁 + 字段级合并 + 冲突表）与 pull（游标 + 字段裁剪）。

use crate::foundation::{Currency, Id, Result};
use crate::models::*;
use crate::rules;
use crate::store::{
    append_change, changes_json, get_i64, row_to_json, team_path, write, AuditAction, Db,
    ScopeRecord, WriteCtx,
};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};

pub(crate) fn table_for(entity: &str) -> Option<&'static str> {
    Some(match entity {
        "account" => "account",
        "contact" => "contact",
        "opportunity" => "opportunity",
        "contract" => "contract",
        "task" => "task",
        "activity" => "activity",
        _ => return None,
    })
}

pub(crate) fn allowed_fields(entity: &str) -> &'static [&'static str] {
    match entity {
        "account" => &[
            "name",
            "short_name",
            "domain",
            "tax_no",
            "industry",
            "scale",
            "province",
            "city",
            "phone",
            "email",
            "address",
            "source",
            "level",
            "status",
            "internal_note",
            "loss_reason",
            "churn_reason",
            "parent_id",
            "owner_id",
            "team_id",
            "deleted_at",
        ],
        "contact" => &[
            "name",
            "title",
            "dept",
            "mobile",
            "phone",
            "email",
            "wechat",
            "is_primary",
            "decision_role",
            "status",
        ],
        "opportunity" => &[
            "name",
            "amount_cents",
            "currency",
            "probability",
            "expected_close_date",
            "stage",
            "win_loss_reason",
            "competitor",
            "actual_close_date",
            "owner_id",
            "team_id",
        ],
        "contract" => &[
            "contract_no",
            "title",
            "amount_cents",
            "currency",
            "sign_date",
            "start_date",
            "end_date",
            "status",
            "terminate_reason",
        ],
        "task" => &[
            "title",
            "due_at",
            "remind_at",
            "status",
            "urgency",
            "completed_at",
            "owner_id",
        ],
        "activity" => &["subject", "content", "result", "occurred_at", "next_action"],
        _ => &[],
    }
}

pub(crate) fn value_to_sql(v: &Value) -> rusqlite::types::Value {
    match v {
        Value::Null => rusqlite::types::Value::Null,
        Value::Bool(b) => rusqlite::types::Value::Integer(*b as i64),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                rusqlite::types::Value::Integer(i)
            } else {
                rusqlite::types::Value::Real(n.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(s) => rusqlite::types::Value::Text(s.clone()),
        _ => rusqlite::types::Value::Text(v.to_string()),
    }
}

/// 归属字段所属模块（复用角色矩阵的 U 权限）。
fn module_for_entity(entity: &str) -> &'static str {
    match entity {
        "account" => "M1",
        "opportunity" => "M3",
        "contract" => "M4",
        "task" => "M5",
        _ => "M1",
    }
}

/// 客户端本次 push 是否真的在改归属；返回 (目标 owner, 目标团队)。
fn owner_change_target(
    conn: &rusqlite::Connection,
    actor: &Actor,
    change: &PushChange,
    server: &Value,
) -> Result<Option<(Id, Id)>> {
    let changed_owner = change
        .fields
        .get("owner_id")
        .map(|v| server.get("owner_id") != Some(v))
        .unwrap_or(false);
    let changed_team = change
        .fields
        .get("team_id")
        .map(|v| server.get("team_id") != Some(v))
        .unwrap_or(false);
    if !changed_owner && !changed_team {
        return Ok(None);
    }
    let owner = match change.fields.get("owner_id").and_then(|v| v.as_str()) {
        Some(raw) => Id::from_str_checked(raw)?,
        None => Id::from_str_checked(
            server
                .get("owner_id")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
        )?,
    };
    // 单人桌面/迁移期本地账号与远端独立：远端不存在的 owner 映射到当前 actor
    // （与 pull 的 map_ownership 同口径），避免把本地 ULID 当成越权转交。
    let owner_exists = get_i64(
        conn,
        "SELECT COUNT(*) FROM user WHERE id=?1 AND deleted_at IS NULL",
        [owner.as_str()],
    )? > 0;
    let (owner, user) = if owner_exists {
        (owner.clone(), crate::store::load_user(conn, &owner)?)
    } else {
        let mapped = crate::store::load_user(conn, &actor.user_id)?;
        (mapped.id.clone(), mapped)
    };
    // 目标团队只认目标用户真实团队；客户端 `team_id` 不参与权限判定/落库，
    // 否则可伪造 team_id=本团队绕过跨团队限制（F1）。
    let team = user.team_id.clone();
    // 映射后若无实际变化，按普通字段处理（不触发转交规则）。
    let same_owner = server.get("owner_id").and_then(|v| v.as_str()) == Some(owner.as_str());
    let same_team = match server.get("team_id").and_then(|v| v.as_str()) {
        Some(current) => current == team.as_str(),
        None => true,
    };
    if same_owner && same_team {
        return Ok(None);
    }
    Ok(Some((owner, team)))
}

/// 普通 upsert 自报归属：忽略并写 denied 审计（HTTP 与 push 共用）。
pub fn audit_owner_forge(
    conn: &mut rusqlite::Connection,
    actor: &Actor,
    now: &str,
    entity: &str,
    entity_id: &str,
    fields: &[String],
) -> Result<()> {
    let changes: Vec<(&str, Value, Value)> = fields
        .iter()
        .map(|f| (f.as_str(), Value::Null, json!("ignored")))
        .collect();
    let ctx = WriteCtx::new(
        actor,
        module_for_entity(entity),
        AuditAction::Update,
        entity,
        entity_id,
    )
    .at(now)
    .reason(Some("owner_id/team_id 仅允许经转交端点写入".into()))
    .changes(changes_json(changes));
    crate::store::audit_denied(conn, &ctx, "归属字段自报已忽略");
    Ok(())
}

fn stored_result(conn: &rusqlite::Connection, change_id: &Id) -> Result<Option<PushResult>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT result_json FROM sync_applied WHERE change_id=?1",
            [change_id.as_str()],
            |r| r.get(0),
        )
        .optional()?;
    match raw {
        Some(s) => Ok(serde_json::from_str::<PushResult>(&s).ok()),
        None => Ok(None),
    }
}

fn remember_result(
    conn: &rusqlite::Connection,
    change_id: &Id,
    result: &PushResult,
    now: &str,
) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO sync_applied (change_id, result_json, at) VALUES (?1, ?2, ?3)",
        params![change_id.as_str(), serde_json::to_string(result)?, now],
    )?;
    Ok(())
}

fn entity_row(conn: &rusqlite::Connection, entity: &str, id: &str) -> Result<Option<(Value, i64)>> {
    let table = table_for(entity).ok_or_else(|| {
        crate::foundation::AppError::validation(format!("不支持同步实体：{entity}"))
    })?;
    let Some(value) = row_to_json(conn, table, id)? else {
        return Ok(None);
    };
    let rv = value
        .get("row_version")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    Ok(Some((value, rv)))
}

pub fn push(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    changes: &[PushChange],
) -> Result<Vec<PushResult>> {
    let mut results = Vec::new();
    for change in changes {
        if let Some(cached) = stored_result(db.conn(), &change.change_id)? {
            results.push(cached);
            continue;
        }
        let result = push_one(db, actor, now, change);
        let result = match result {
            Ok(r) => r,
            Err(e) => PushResult {
                change_id: change.change_id.clone(),
                status: PushStatus::Rejected,
                row_version: 0,
                conflict_fields: vec![],
                reason: Some(e.message),
            },
        };
        // F3：Rejected 不写幂等缓存。否则“重新提交”若复用同一 change_id 会直接
        // 命中旧拒绝结果，永远无法在权限/目标修复后重新裁决。
        if result.status != PushStatus::Rejected {
            remember_result(db.conn(), &change.change_id, &result, now)?;
        }
        results.push(result);
    }
    Ok(results)
}

fn push_one(db: &mut Db, actor: &Actor, now: &str, change: &PushChange) -> Result<PushResult> {
    // S9.A3：身份实体（user/team/role）只允许 server 权威写入。桌面 push 一律拒绝，
    // 不建 conflict、不落业务表；push 入口已按 change_id 缓存结果，重复推送仍幂等。
    if is_identity_entity(&change.entity) {
        return Ok(PushResult {
            change_id: change.change_id.clone(),
            status: PushStatus::Rejected,
            row_version: 0,
            conflict_fields: vec![],
            reason: Some(IDENTITY_SERVER_AUTHORITY.to_string()),
        });
    }
    let table = table_for(&change.entity).ok_or_else(|| {
        crate::foundation::AppError::validation(format!("不支持同步实体：{}", change.entity))
    })?;
    let existing = entity_row(db.conn(), &change.entity, change.entity_id.as_str())?;
    match (existing, change.op) {
        (None, ChangeOp::Delete) => Ok(PushResult {
            change_id: change.change_id.clone(),
            status: PushStatus::Applied,
            row_version: 0,
            conflict_fields: vec![],
            reason: Some("实体不存在，删除幂等".into()),
        }),
        (None, ChangeOp::Upsert) => create_from_sync(db, actor, now, change, table),
        (Some((server, server_rv)), op) => {
            let base_rv = change.base_row_version.unwrap_or(0);
            let (owner, tpath) = owner_team_path(db.conn(), &change.entity, &server)?;
            // S9.A6：归属是受控字段。离线改归属仍走 push，但必须复用服务端转交规则；
            // 不满足条件时明确 Rejected（带业务码），而不是静默忽略。
            let mut allowed_owner: Option<(Id, Id)> = None;
            if let Some((target_owner, target_team)) =
                owner_change_target(db.conn(), actor, change, &server)?
            {
                let target = crate::store::load_user(db.conn(), &target_owner)?;
                let target_path = team_path(db.conn(), &target_team)?;
                let denied = if target.status != UserStatus::Active {
                    Some(rules::E_OWNER_INACTIVE)
                } else if let Err(err) = rules::validate_transfer(actor, true, &target_path) {
                    Some(rules::owner_reason(&err).unwrap_or(rules::E_OWNER_DENIED))
                } else if !rules::scope_allows(actor, &owner, &tpath) {
                    Some(rules::E_OWNER_SCOPE)
                } else if !rules::role_can(actor.role, module_for_entity(&change.entity), 'U') {
                    Some(rules::E_OWNER_SCOPE)
                } else {
                    None
                };
                if let Some(code) = denied {
                    audit_owner_forge(
                        db.conn_mut(),
                        actor,
                        now,
                        &change.entity,
                        change.entity_id.as_str(),
                        &["owner_id".to_string(), "team_id".to_string()],
                    )?;
                    return Ok(PushResult {
                        change_id: change.change_id.clone(),
                        status: PushStatus::Rejected,
                        row_version: server_rv,
                        conflict_fields: vec![],
                        reason: Some(code.to_string()),
                    });
                }
                allowed_owner = Some((target_owner, target_team));
            }
            if op == ChangeOp::Delete {
                // 已删除：重复删除幂等，不再产生新版本或冲突。
                if server
                    .get("deleted_at")
                    .map(|v| !v.is_null())
                    .unwrap_or(false)
                {
                    return Ok(PushResult {
                        change_id: change.change_id.clone(),
                        status: PushStatus::Applied,
                        row_version: server_rv,
                        conflict_fields: vec![],
                        reason: Some("实体已删除，删除幂等".into()),
                    });
                }
                // 删除也参与乐观锁：base 版本与库中不一致（期间有人更新）时，
                // 不再“最后写入的删除直接覆盖”，而是进 conflict 交给 UI 裁决，避免静默丢数据。
                if change.base_row_version.is_none() || base_rv != server_rv {
                    let conflict_id = Id::new();
                    let conflict_fields = vec!["deleted_at".to_string()];
                    let client_fields = json!({
                        "deleted_at": change.deleted_at.clone().unwrap_or_else(|| now.to_string()),
                        "row_version": base_rv,
                    });
                    db.conn().execute(
                        "INSERT INTO conflict (id, entity, entity_id, server_row_version, client_row_version, client_change_id, server_fields, client_fields, conflict_fields, status, created_at)
                         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,'open',?10)",
                        params![
                            conflict_id.as_str(),
                            change.entity,
                            change.entity_id.as_str(),
                            server_rv,
                            base_rv,
                            change.change_id.as_str(),
                            serde_json::to_string(&server)?,
                            serde_json::to_string(&client_fields)?,
                            serde_json::to_string(&conflict_fields)?,
                            now
                        ],
                    )?;
                    return Ok(PushResult {
                        change_id: change.change_id.clone(),
                        status: PushStatus::Conflict,
                        row_version: server_rv,
                        conflict_fields,
                        reason: Some(if change.base_row_version.is_none() {
                            "删除缺少 base_row_version，需 UI 裁决（BR-07）".into()
                        } else {
                            "删除与更新冲突，需 UI 裁决（BR-07）".into()
                        }),
                    });
                }
                let pending = write(
                    db,
                    WriteCtx::new(
                        actor,
                        "M1",
                        AuditAction::Delete,
                        change.entity.clone(),
                        change.entity_id.as_str(),
                    )
                    .at(now)
                    .changes(changes_json(vec![(
                        "deleted_at",
                        json!(null),
                        json!(now),
                    )])),
                    'D',
                    Some(ScopeRecord {
                        owner_id: &owner,
                        team_path: &tpath,
                    }),
                    |tx| {
                        tx.execute(&format!("UPDATE {table} SET deleted_at=?2, updated_at=?2, updated_by=?3, row_version=row_version+1 WHERE id=?1"), params![change.entity_id.as_str(), now, actor.user_id.as_str()])?;
                        append_change(
                            tx,
                            &change.entity,
                            change.entity_id.as_str(),
                            ChangeOp::Delete,
                            server_rv + 1,
                            &json!({}),
                            Some(now),
                            &actor.device_id,
                            now,
                        )?;
                        Ok(())
                    },
                );
                pending?;
                return Ok(PushResult {
                    change_id: change.change_id.clone(),
                    status: PushStatus::Applied,
                    row_version: server_rv + 1,
                    conflict_fields: vec![],
                    reason: None,
                });
            }

            let base_fields = &change.base_fields;
            let client_changed: HashSet<String> = change
                .fields
                .keys()
                .filter(|k| {
                    base_fields
                        .get(*k)
                        .map(|b| b != &change.fields[*k])
                        .unwrap_or(true)
                })
                .cloned()
                .collect();
            let server_changed: HashSet<String> = change
                .fields
                .keys()
                .filter(|k| {
                    base_fields
                        .get(*k)
                        .map(|b| server.get(*k) != Some(b))
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            let conflict_fields: Vec<String> = client_changed
                .iter()
                .filter(|k| server_changed.contains(*k) && change.fields.get(*k) != server.get(*k))
                .cloned()
                .collect();

            if base_rv != server_rv && !conflict_fields.is_empty() {
                let conflict_id = Id::new();
                let (owner, tpath) = owner_team_path(db.conn(), &change.entity, &server)?;
                let _ = (owner, tpath);
                db.conn().execute(
                    "INSERT INTO conflict (id, entity, entity_id, server_row_version, client_row_version, client_change_id, server_fields, client_fields, conflict_fields, status, created_at)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,'open',?10)",
                    params![
                        conflict_id.as_str(), change.entity, change.entity_id.as_str(), server_rv, base_rv, change.change_id.as_str(),
                        serde_json::to_string(&server)?, serde_json::to_string(&change.fields)?, serde_json::to_string(&conflict_fields)?, now
                    ],
                )?;
                return Ok(PushResult {
                    change_id: change.change_id.clone(),
                    status: PushStatus::Conflict,
                    row_version: server_rv,
                    conflict_fields,
                    reason: Some("字段级冲突，需 UI 裁决（BR-07）".into()),
                });
            }

            let to_apply: Vec<String> = if base_rv == server_rv {
                change.fields.keys().cloned().collect()
            } else {
                client_changed.into_iter().collect()
            };
            let hidden = rules::hidden_write_fields(&change.entity, actor, &owner);
            let mut apply: BTreeMap<String, Value> = BTreeMap::new();
            let mut ignored: Vec<String> = Vec::new();
            for key in &to_apply {
                if !allowed_fields(&change.entity).contains(&key.as_str()) {
                    continue;
                }
                if key == "owner_id" || key == "team_id" {
                    // 归属已在上方通过 validate_transfer 受控校验；合同/任务无 team_id 列。
                    if let Some((owner_id, team_id)) = &allowed_owner {
                        if key == "owner_id" {
                            apply.insert(key.clone(), json!(owner_id.as_str()));
                        } else if matches!(change.entity.as_str(), "account" | "opportunity") {
                            apply.insert(key.clone(), json!(team_id.as_str()));
                        }
                    }
                    continue; // 客户端不得自报归属与创建信息
                }
                if key == "created_at" || key == "created_by" {
                    continue; // 客户端不得自报归属与创建信息
                }
                if hidden.contains(&key.as_str()) {
                    ignored.push(key.clone());
                    continue; // 不可见字段：静默忽略，另记 denied
                }
                if let Some(v) = change.fields.get(key) {
                    apply.insert(key.clone(), v.clone());
                }
            }
            if apply.is_empty() {
                if ignored.is_empty() {
                    return Ok(PushResult {
                        change_id: change.change_id.clone(),
                        status: PushStatus::Applied,
                        row_version: server_rv,
                        conflict_fields: vec![],
                        reason: Some("无字段变化".into()),
                    });
                }
                // 只有不可见字段：仍走 M7（角色/scope）校验，越权则整体 denied，不得因忽略而放行。
                write(
                    db,
                    WriteCtx::new(
                        actor,
                        "M1",
                        AuditAction::Update,
                        change.entity.clone(),
                        change.entity_id.as_str(),
                    )
                    .at(now)
                    .reason(Some(format!(
                        "sync {} from {}",
                        change.change_id.as_str(),
                        actor.device_id
                    ))),
                    'U',
                    Some(ScopeRecord {
                        owner_id: &owner,
                        team_path: &tpath,
                    }),
                    |_tx| Ok(()),
                )?;
                audit_denied_fields(
                    db.conn_mut(),
                    actor,
                    now,
                    &change.entity,
                    change.entity_id.as_str(),
                    &ignored,
                );
                return Ok(PushResult {
                    change_id: change.change_id.clone(),
                    status: PushStatus::Applied,
                    row_version: server_rv,
                    conflict_fields: vec![],
                    reason: Some("不可见字段已忽略".into()),
                });
            }
            validate_sync_fields(db.conn(), &change.entity, &server, &apply)?;
            let applied_fields: Vec<(String, Value)> =
                apply.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            let status = if base_rv == server_rv {
                PushStatus::Applied
            } else {
                PushStatus::Merged
            };
            let audit_changes: Vec<(&str, Value, Value)> = applied_fields
                .iter()
                .map(|(k, v)| {
                    (
                        k.as_str(),
                        server.get(k).cloned().unwrap_or(Value::Null),
                        v.clone(),
                    )
                })
                .collect();
            write(
                db,
                WriteCtx::new(
                    actor,
                    "M1",
                    AuditAction::Update,
                    change.entity.clone(),
                    change.entity_id.as_str(),
                )
                .at(now)
                .reason(Some(format!(
                    "sync {} from {}",
                    change.change_id.as_str(),
                    actor.device_id
                )))
                .changes(changes_json(audit_changes)),
                'U',
                Some(ScopeRecord {
                    owner_id: &owner,
                    team_path: &tpath,
                }),
                |tx| {
                    let mut sets = Vec::new();
                    let mut vals: Vec<rusqlite::types::Value> =
                        vec![rusqlite::types::Value::Text(change.entity_id.to_string())];
                    for (idx, (field, value)) in applied_fields.iter().enumerate() {
                        sets.push(format!("{field}=?{}", idx + 2));
                        vals.push(value_to_sql(value));
                    }
                    vals.push(rusqlite::types::Value::Text(now.to_string()));
                    vals.push(rusqlite::types::Value::Text(actor.user_id.to_string()));
                    let n = applied_fields.len();
                    let sql = format!(
                        "UPDATE {table} SET {}, updated_at=?{}, updated_by=?{}, row_version=row_version+1 WHERE id=?1",
                        sets.join(", "),
                        n + 2,
                        n + 3
                    );
                    let refs: Vec<&dyn rusqlite::ToSql> =
                        vals.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
                    tx.execute(&sql, refs.as_slice())?;
                    let payload =
                        row_to_json(tx, table, change.entity_id.as_str())?.unwrap_or(json!({}));
                    let rv = payload
                        .get("row_version")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(server_rv + 1);
                    append_change(
                        tx,
                        &change.entity,
                        change.entity_id.as_str(),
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
            if !ignored.is_empty() {
                audit_denied_fields(
                    db.conn_mut(),
                    actor,
                    now,
                    &change.entity,
                    change.entity_id.as_str(),
                    &ignored,
                );
            }
            Ok(PushResult {
                change_id: change.change_id.clone(),
                status,
                row_version: server_rv + 1,
                conflict_fields: vec![],
                reason: None,
            })
        }
    }
}

fn audit_denied_fields(
    conn: &mut rusqlite::Connection,
    actor: &Actor,
    now: &str,
    entity: &str,
    entity_id: &str,
    fields: &[String],
) {
    let changes: Vec<(&str, Value, Value)> = fields
        .iter()
        .map(|f| (f.as_str(), Value::Null, json!("ignored")))
        .collect();
    let ctx = WriteCtx::new(actor, "M1", AuditAction::Update, entity, entity_id)
        .at(now)
        .reason(Some(format!("不可见字段被忽略：{}", fields.join(","))))
        .changes(changes_json(changes));
    crate::store::audit_denied(conn, &ctx, "字段不可见，写操作静默忽略");
}

fn create_from_sync(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    change: &PushChange,
    table: &str,
) -> Result<PushResult> {
    let get = |k: &str| change.fields.get(k).and_then(|v| v.as_str());
    match change.entity.as_str() {
        "account" => {
            let name = get("name").unwrap_or("").to_string();
            rules::validate_account_fields(&name, get("tax_no"))?;
            crate::foundation::ensure_no_absolute_path(&name)?;
            let id = change.entity_id.clone();
            // 离线创建：客户端 ULID 保留，业务字段按允许集整体落库，避免静默丢字段。
            let input = crate::models::NewAccount {
                name: name.clone(),
                short_name: get("short_name").map(str::to_string),
                domain: get("domain").map(str::to_string),
                tax_no: get("tax_no").map(str::to_string),
                industry: get("industry").map(Industry::parse).transpose()?,
                scale: get("scale").map(Scale::parse).transpose()?,
                province: get("province").map(str::to_string),
                city: get("city").map(str::to_string),
                phone: get("phone").map(str::to_string),
                email: get("email").map(str::to_string),
                address: get("address").map(str::to_string),
                source: get("source").map(AccountSource::parse).transpose()?,
                level: get("level").map(Level::parse).transpose()?,
                internal_note: get("internal_note").map(str::to_string),
                ..Default::default()
            };
            // 归属取 token 用户，避免客户端自报 owner_id/team_id。
            let team = crate::store::load_user(db.conn(), &actor.user_id)?.team_id;
            write(
                db,
                WriteCtx::new(actor, "M1", AuditAction::Create, "account", id.as_str())
                    .at(now)
                    .changes(changes_json(vec![
                        ("status", json!(null), json!("lead")),
                        ("name", json!(null), json!(name.as_str())),
                    ])),
                'C',
                None,
                |tx| {
                    crate::store::insert_account_row(
                        tx,
                        &id,
                        &input,
                        actor,
                        now,
                        &actor.user_id,
                        &team,
                        1,
                    )?;
                    let payload = row_to_json(tx, table, id.as_str())?.unwrap_or(json!({}));
                    append_change(
                        tx,
                        "account",
                        id.as_str(),
                        ChangeOp::Upsert,
                        1,
                        &payload,
                        None,
                        &actor.device_id,
                        now,
                    )?;
                    Ok(())
                },
            )?;
            Ok(PushResult {
                change_id: change.change_id.clone(),
                status: PushStatus::Applied,
                row_version: 1,
                conflict_fields: vec![],
                reason: None,
            })
        }
        "opportunity" => {
            let name = get("name").unwrap_or("").to_string();
            let account_id = get("account_id").ok_or_else(|| {
                crate::foundation::AppError::validation("商机同步创建缺少 account_id")
            })?;
            let amount_cents = change
                .fields
                .get("amount_cents")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let probability = change
                .fields
                .get("probability")
                .and_then(|v| v.as_i64())
                .map(|v| v as i32);
            let currency = match get("currency") {
                Some(raw) => Currency::parse(raw)?,
                None => Currency::CNY,
            };
            let input = crate::models::NewOpportunity {
                name,
                account_id: Id::from_str_checked(account_id)?,
                amount_cents,
                currency,
                probability,
                expected_close_date: get("expected_close_date").map(str::to_string),
                owner_id: None, // 归属取 token 用户
                competitor: get("competitor").map(str::to_string),
                source: get("source").map(str::to_string),
            };
            crate::store::create_opportunity_with_id(
                db,
                actor,
                now,
                input,
                Some(change.entity_id.clone()),
            )?;
            Ok(PushResult {
                change_id: change.change_id.clone(),
                status: PushStatus::Applied,
                row_version: 1,
                conflict_fields: vec![],
                reason: None,
            })
        }
        other => Err(crate::foundation::AppError::validation(format!(
            "同步创建暂不支持实体：{other}"
        ))),
    }
}

fn validate_sync_fields(
    conn: &rusqlite::Connection,
    entity: &str,
    server: &Value,
    apply: &BTreeMap<String, Value>,
) -> Result<()> {
    if let Some(v) = apply.get("amount_cents") {
        if v.as_i64().unwrap_or(-1) < 0 {
            return Err(crate::foundation::AppError::validation("金额不得为负"));
        }
    }
    if entity == "opportunity" {
        if let Some(stage) = apply.get("stage").and_then(|v| v.as_str()) {
            let from =
                OppStage::parse(server.get("stage").and_then(|v| v.as_str()).unwrap_or("S0"))?;
            let to = OppStage::parse(stage)?;
            let amount = apply
                .get("amount_cents")
                .and_then(|v| v.as_i64())
                .or_else(|| server.get("amount_cents").and_then(|v| v.as_i64()))
                .unwrap_or(0);
            let expected = apply
                .get("expected_close_date")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| {
                    server
                        .get("expected_close_date")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                });
            rules::validate_opportunity_transition(
                from,
                to,
                &rules::OppGuard {
                    amount_cents: amount,
                    expected_close_date: expected,
                    ..Default::default()
                },
            )?;
        }
    }
    if entity == "account" {
        if let Some(status) = apply.get("status").and_then(|v| v.as_str()) {
            let from = AccountStatus::parse(
                server
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("lead"),
            )?;
            let to = AccountStatus::parse(status)?;
            let has_contract = get_i64(conn, "SELECT COUNT(*) FROM contract WHERE account_id=?1 AND status IN ('effective','performing','completed') AND deleted_at IS NULL", &[&server.get("id").and_then(|v| v.as_str()).unwrap_or("")])? > 0;
            rules::validate_account_transition(
                from,
                to,
                &rules::AccountGuard {
                    has_effective_contract: has_contract,
                    ..Default::default()
                },
            )?;
        }
    }
    if entity == "contract" {
        if let Some(status) = apply.get("status").and_then(|v| v.as_str()) {
            let from = ContractStatus::parse(
                server
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("draft"),
            )?;
            let to = ContractStatus::parse(status)?;
            let reason = apply.get("terminate_reason").and_then(|v| v.as_str());
            rules::validate_contract_transition(from, to, reason)?;
        }
    }
    Ok(())
}

fn owner_team_path(conn: &rusqlite::Connection, entity: &str, row: &Value) -> Result<(Id, String)> {
    let owner = match entity {
        "account" | "opportunity" | "task" => row.get("owner_id").and_then(|v| v.as_str()),
        "contact" | "contract" | "activity" => {
            let account_id = row.get("account_id").and_then(|v| v.as_str()).unwrap_or("");
            let owner: Option<String> = conn
                .query_row(
                    "SELECT owner_id FROM account WHERE id=?1",
                    [account_id],
                    |r| r.get(0),
                )
                .optional()?;
            return match owner {
                Some(o) => {
                    let oid = Id::from_str_checked(&o)?;
                    let path = team_path(conn, &team_of(conn, &oid)?)?;
                    Ok((oid, path))
                }
                None => Ok((Id::new(), "/".into())),
            };
        }
        _ => None,
    };
    let oid = Id::from_str_checked(owner.unwrap_or(""))?;
    let path = team_path(conn, &team_of(conn, &oid)?)?;
    Ok((oid, path))
}

fn team_of(conn: &rusqlite::Connection, user_id: &Id) -> Result<Id> {
    let team: String = conn.query_row(
        "SELECT team_id FROM user WHERE id=?1",
        [user_id.as_str()],
        |r| r.get(0),
    )?;
    Id::from_str_checked(&team)
}

// ---------------------------------------------------------------------------
// pull
// ---------------------------------------------------------------------------

pub struct PullPage {
    pub changes: Vec<ChangeRecord>,
    pub next_since: i64,
    pub has_more: bool,
}

pub fn pull(db: &Db, actor: &Actor, since: i64, limit: i64) -> Result<PullPage> {
    pull_with_own(db, actor, since, limit, false)
}

/// `include_own=true` 时不过滤本设备产生的变更：同步客户端 push 后需要拉回服务端
/// 的规范结果（merged 字段 / 冲突裁决后的 row_version），否则游标会跳过自己的写入。
pub fn pull_with_own(
    db: &Db,
    actor: &Actor,
    since: i64,
    limit: i64,
    include_own: bool,
) -> Result<PullPage> {
    let limit = limit.clamp(1, 1000);
    let mut stmt = db.conn().prepare(
        "SELECT seq, entity, entity_id, op, entity_row_version, payload, entity_deleted_at, at, device_id FROM change_log WHERE seq>?1 ORDER BY seq ASC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![since, limit + 1], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, String>(7)?,
            r.get::<_, String>(8)?,
        ))
    })?;
    let all: Vec<_> = rows.collect::<std::result::Result<Vec<_>, _>>()?;
    let has_more = all.len() as i64 > limit;
    let mut changes = Vec::new();
    let mut next_since = since;
    for (seq, entity, entity_id, op, row_version, payload, deleted_at, at, device_id) in
        all.into_iter().take(limit as usize)
    {
        next_since = seq;
        if !include_own && device_id == actor.device_id {
            continue; // 不回灌自己的变更
        }
        let table = match table_for(&entity) {
            Some(t) => t,
            None => continue,
        };
        let Some(current) = row_to_json(db.conn(), table, &entity_id)? else {
            continue;
        };
        let owner = if ["contact", "contract", "activity"].contains(&entity.as_str()) {
            let account_id = current
                .get("account_id")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            db.conn()
                .query_row(
                    "SELECT owner_id FROM account WHERE id=?1",
                    [account_id],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
                .unwrap_or_default()
        } else {
            current
                .get("owner_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        let owner_id = Id::from_str_checked(&owner).unwrap_or_else(|_| actor.user_id.clone());
        let path = team_of(db.conn(), &owner_id)
            .and_then(|t| team_path(db.conn(), &t))
            .unwrap_or_else(|_| "/".into());
        if !rules::scope_allows(actor, &owner_id, &path) {
            continue;
        }
        let mut fields = if op == "delete" {
            json!({"id": entity_id, "deleted_at": deleted_at})
        } else {
            current.clone()
        };
        fields = rules::mask_entity_json(&entity, fields, actor, &owner_id, &path);
        let _ = payload;
        changes.push(ChangeRecord {
            seq,
            entity,
            entity_id,
            op: ChangeOp::parse(&op)?,
            row_version,
            fields,
            deleted_at: deleted_at.clone(),
            at,
            device_id,
        });
    }
    Ok(PullPage {
        changes,
        next_since,
        has_more,
    })
}

// ===========================================================================
// S9.A3 身份同步（user/team/role）：独立下行通道
//
// 口径（见 s9/design/identity.md §3.3）：
//   * 只下行：server 是身份唯一写入方，桌面 push 在 `push_one` 入口拒绝；
//   * 下行数据源仍是 `change_log`，但投影走**显式白名单**，绝不含
//     password_hash/failed_attempts/locked_until/access_hash/refresh_hash/token_hash；
//   * 身份**不复用** `table_for` / `pull` / `push` / `apply` 的共享分支；
//   * 客户端应用顺序 role → team（path 段数升序，父先子后）→ user，单事务；
//     缺 FK 记录暂存 `sync_state('identity:stage:...')`，3 次仍失败写
//     `sync_state('identity:error')` 并返回 warning（数据不丢）。
// ===========================================================================

/// 桌面 push 身份实体被拒绝的原因码。
pub const IDENTITY_SERVER_AUTHORITY: &str = "E_IDENTITY_SERVER_AUTHORITY";

pub fn is_identity_entity(entity: &str) -> bool {
    matches!(entity, "role" | "team" | "user")
}

const ROLE_FIELDS: &[&str] = &[
    "id",
    "code",
    "name",
    "scope",
    "is_system",
    "created_at",
    "updated_at",
    "row_version",
    "deleted_at",
];
const TEAM_FIELDS: &[&str] = &[
    "id",
    "name",
    "parent_id",
    "path",
    "leader_id",
    "active",
    "created_at",
    "updated_at",
    "deleted_at",
    "row_version",
    "origin_device_id",
];
const USER_FIELDS: &[&str] = &[
    "id",
    "login",
    "display_name",
    "email",
    "role_id",
    "team_id",
    "manager_id",
    "status",
    "locale",
    "must_change_pwd",
    "created_at",
    "updated_at",
    "deleted_at",
    "row_version",
    "origin_device_id",
];

fn identity_fields(entity: &str) -> &'static [&'static str] {
    match entity {
        "role" => ROLE_FIELDS,
        "team" => TEAM_FIELDS,
        "user" => USER_FIELDS,
        _ => &[],
    }
}

/// 显式白名单投影：只保留字段集里的列，其余（口令/令牌/锁定/权限 JSON）一律丢弃。
pub fn identity_projection(entity: &str, row: &Value) -> Value {
    let mut out = Map::new();
    for key in identity_fields(entity) {
        out.insert(
            (*key).to_string(),
            row.get(*key).cloned().unwrap_or(Value::Null),
        );
    }
    Value::Object(out)
}

/// 当前行 → 身份白名单快照（`change_log.payload` 与下行投影共用）。
pub fn identity_snapshot(conn: &rusqlite::Connection, entity: &str, id: &str) -> Result<Value> {
    if !is_identity_entity(entity) {
        return Ok(json!({ "id": id }));
    }
    let cols = identity_fields(entity);
    let sql = format!("SELECT {} FROM {entity} WHERE id=?1", cols.join(","));
    let mut stmt = conn.prepare(&sql)?;
    let row = stmt
        .query_row([id], |r| {
            let mut out = Map::new();
            for (i, key) in cols.iter().enumerate() {
                let v = match r.get_ref(i)? {
                    rusqlite::types::ValueRef::Null => Value::Null,
                    rusqlite::types::ValueRef::Integer(n) => json!(n),
                    rusqlite::types::ValueRef::Real(f) => json!(f),
                    rusqlite::types::ValueRef::Text(t) => {
                        json!(String::from_utf8_lossy(t))
                    }
                    rusqlite::types::ValueRef::Blob(_) => json!("<blob>"),
                };
                out.insert((*key).to_string(), v);
            }
            Ok(Value::Object(out))
        })
        .optional()?;
    Ok(row.unwrap_or_else(|| json!({ "id": id })))
}

fn identity_depth(path: &str) -> usize {
    path.matches('/').count()
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct IdentityChange {
    pub seq: i64,
    pub entity: String,
    pub entity_id: String,
    pub op: String,
    pub row_version: i64,
    pub fields: Value,
    #[serde(default)]
    pub deleted_at: Option<String>,
    pub at: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct IdentityPage {
    pub seq: i64,
    pub epoch: i64,
    pub identity_epoch: i64,
    #[serde(default)]
    pub roles: Vec<IdentityChange>,
    #[serde(default)]
    pub teams: Vec<IdentityChange>,
    #[serde(default)]
    pub users: Vec<IdentityChange>,
}

#[derive(Debug, Default, Clone)]
pub struct IdentityApplyReport {
    pub applied: usize,
    pub skipped: usize,
    pub staged: usize,
    pub warnings: Vec<String>,
    /// 实际处理顺序（`entity:entity_id`），含命中本地同版本而跳过的记录。
    pub order: Vec<String>,
}

/// 身份下行拉取：`change_log` 过滤 role/team/user，显式白名单投影。
/// `seq` 严格递增：空结果返回当前最大 seq；相同 `since` 重复拉取幂等。
pub fn identity_pull(conn: &rusqlite::Connection, since: i64) -> Result<IdentityPage> {
    let mut stmt = conn.prepare(
        "SELECT seq, entity, entity_id, op, entity_row_version, payload, entity_deleted_at, at
         FROM change_log WHERE seq>?1 AND entity IN ('role','team','user') ORDER BY seq ASC",
    )?;
    let rows = stmt.query_map(params![since], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, String>(7)?,
        ))
    })?;
    let raw: Vec<_> = rows.collect::<std::result::Result<Vec<_>, _>>()?;
    let mut page = IdentityPage::default();
    for (seq, entity, entity_id, op, row_version, payload, deleted_at, at) in raw {
        let projected = match payload
            .as_deref()
            .and_then(|p| serde_json::from_str::<Value>(p).ok())
        {
            Some(v) if v.as_object().map(|o| !o.is_empty()).unwrap_or(false) => {
                identity_projection(&entity, &v)
            }
            _ => identity_snapshot(conn, &entity, &entity_id)?,
        };
        let mut fields = projected;
        if let Some(obj) = fields.as_object_mut() {
            obj.insert("id".into(), json!(entity_id));
            if let Some(d) = &deleted_at {
                obj.insert("deleted_at".into(), json!(d));
            }
        }
        page.seq = page.seq.max(seq);
        let rec = IdentityChange {
            seq,
            entity: entity.clone(),
            entity_id,
            op,
            row_version,
            fields,
            deleted_at,
            at,
        };
        match entity.as_str() {
            "role" => page.roles.push(rec),
            "team" => page.teams.push(rec),
            _ => page.users.push(rec),
        }
    }
    // team 按 path 段数升序，父先子后；同深度保持 seq 顺序（稳定排序）。
    page.teams.sort_by_key(|c| {
        c.fields
            .get("path")
            .and_then(Value::as_str)
            .map(identity_depth)
            .unwrap_or(0)
    });
    let max_seq: i64 = conn.query_row("SELECT COALESCE(MAX(seq),0) FROM change_log", [], |r| {
        r.get(0)
    })?;
    page.seq = page.seq.max(max_seq);
    page.epoch = crate::store::cache_epoch(conn, "identity:global")?;
    page.identity_epoch = page.epoch;
    Ok(page)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct StagedIdentity {
    change: IdentityChange,
    attempts: i64,
}

enum IdentityApplyOutcome {
    Applied,
    Unchanged,
    MissingFk(String),
}

fn identity_state_set(
    conn: &rusqlite::Connection,
    key: &str,
    value: &str,
    now: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO sync_state (key, value, updated_at) VALUES (?1,?2,?3)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
        params![key, value, now],
    )?;
    Ok(())
}

fn identity_stage_key(change: &IdentityChange) -> String {
    format!("identity:stage:{}:{}", change.entity, change.entity_id)
}

fn identity_order_key(c: &IdentityChange) -> (u8, usize, i64) {
    match c.entity.as_str() {
        "role" => (0, 0, c.seq),
        "team" => (
            1,
            c.fields
                .get("path")
                .and_then(Value::as_str)
                .map(identity_depth)
                .unwrap_or(0),
            c.seq,
        ),
        _ => (2, 0, c.seq),
    }
}

fn identity_exists(conn: &rusqlite::Connection, table: &str, id: &str) -> bool {
    conn.query_row(&format!("SELECT 1 FROM {table} WHERE id=?1"), [id], |_| {
        Ok(())
    })
    .optional()
    .ok()
    .flatten()
    .is_some()
}

/// 缺失外键时返回原因（用于暂存）；删除墓碑不做 FK 校验。
fn identity_missing_fk(conn: &rusqlite::Connection, c: &IdentityChange) -> Option<String> {
    if c.op == "delete" {
        return None;
    }
    match c.entity.as_str() {
        "team" => {
            let parent = c.fields.get("parent_id").and_then(Value::as_str)?;
            if !identity_exists(conn, "team", parent) {
                return Some(format!("team.parent_id={parent}"));
            }
            None
        }
        "user" => {
            for (col, table) in [
                ("role_id", "role"),
                ("team_id", "team"),
                ("manager_id", "user"),
            ] {
                if let Some(v) = c.fields.get(col).and_then(Value::as_str) {
                    if !v.is_empty() && !identity_exists(conn, table, v) {
                        return Some(format!("user.{col}={v}"));
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn f_str(c: &IdentityChange, key: &str, default: &str) -> String {
    c.fields
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(default)
        .to_string()
}

fn f_opt(c: &IdentityChange, key: &str) -> Option<String> {
    c.fields
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn f_i64(c: &IdentityChange, key: &str, default: i64) -> i64 {
    c.fields.get(key).and_then(Value::as_i64).unwrap_or(default)
}

fn apply_role(
    conn: &rusqlite::Connection,
    now: &str,
    c: &IdentityChange,
) -> Result<IdentityApplyOutcome> {
    // 删除同样走 upsert（墓碑整行投影 + deleted_at），避免在本模块写 UPDATE 语句。
    if c.op == "delete" && !identity_exists(conn, "role", &c.entity_id) {
        return Ok(IdentityApplyOutcome::Unchanged);
    }
    let n = conn.execute(
        "INSERT INTO role (id,code,name,scope,permissions_json,is_system,created_at,updated_at,row_version,deleted_at)
         VALUES (?1,?2,?3,?4,'{}',?5,?6,?7,?8,?9)
         ON CONFLICT(id) DO UPDATE SET code=excluded.code, name=excluded.name, scope=excluded.scope,
             is_system=excluded.is_system, updated_at=excluded.updated_at,
             row_version=excluded.row_version, deleted_at=excluded.deleted_at
         WHERE excluded.row_version > role.row_version",
        params![
            c.entity_id,
            f_str(c, "code", "rep"),
            f_str(c, "name", ""),
            f_str(c, "scope", "self"),
            f_i64(c, "is_system", 0),
            f_str(c, "created_at", now),
            f_str(c, "updated_at", now),
            c.row_version,
            c.deleted_at.clone(),
        ],
    )?;
    Ok(if n > 0 {
        IdentityApplyOutcome::Applied
    } else {
        IdentityApplyOutcome::Unchanged
    })
}

fn apply_team(
    conn: &rusqlite::Connection,
    now: &str,
    c: &IdentityChange,
) -> Result<IdentityApplyOutcome> {
    if c.op == "delete" && !identity_exists(conn, "team", &c.entity_id) {
        return Ok(IdentityApplyOutcome::Unchanged);
    }
    let n = conn.execute(
        "INSERT INTO team (id,name,parent_id,path,leader_id,active,created_at,updated_at,row_version,origin_device_id,deleted_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
         ON CONFLICT(id) DO UPDATE SET name=excluded.name, parent_id=excluded.parent_id,
             path=excluded.path, leader_id=excluded.leader_id, active=excluded.active,
             updated_at=excluded.updated_at, row_version=excluded.row_version,
             origin_device_id=excluded.origin_device_id, deleted_at=excluded.deleted_at
         WHERE excluded.row_version > team.row_version",
        params![
            c.entity_id,
            f_str(c, "name", ""),
            f_opt(c, "parent_id"),
            f_str(c, "path", "/"),
            f_opt(c, "leader_id"),
            f_i64(c, "active", 1),
            f_str(c, "created_at", now),
            f_str(c, "updated_at", now),
            c.row_version,
            f_str(c, "origin_device_id", "server"),
            c.deleted_at.clone(),
        ],
    )?;
    Ok(if n > 0 {
        IdentityApplyOutcome::Applied
    } else {
        IdentityApplyOutcome::Unchanged
    })
}

fn apply_user(
    conn: &rusqlite::Connection,
    now: &str,
    c: &IdentityChange,
) -> Result<IdentityApplyOutcome> {
    if c.op == "delete" && !identity_exists(conn, "user", &c.entity_id) {
        return Ok(IdentityApplyOutcome::Unchanged);
    }
    let n = conn.execute(
        "INSERT INTO user (id,login,display_name,email,password_hash,pwd_changed_at,role_id,team_id,manager_id,status,locale,must_change_pwd,created_at,updated_at,row_version,origin_device_id,deleted_at)
         VALUES (?1,?2,?3,?4,'!identity',?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)
         ON CONFLICT(id) DO UPDATE SET login=excluded.login, display_name=excluded.display_name,
             email=excluded.email, role_id=excluded.role_id, team_id=excluded.team_id,
             manager_id=excluded.manager_id, status=excluded.status, locale=excluded.locale,
             must_change_pwd=excluded.must_change_pwd, updated_at=excluded.updated_at,
             row_version=excluded.row_version, origin_device_id=excluded.origin_device_id,
             deleted_at=excluded.deleted_at
         WHERE excluded.row_version > user.row_version",
        params![
            c.entity_id,
            f_str(c, "login", ""),
            f_str(c, "display_name", ""),
            f_str(c, "email", ""),
            f_str(c, "created_at", now),
            f_str(c, "role_id", ""),
            f_str(c, "team_id", ""),
            f_opt(c, "manager_id"),
            f_str(c, "status", "active"),
            f_str(c, "locale", "zh-CN"),
            f_i64(c, "must_change_pwd", 1),
            f_str(c, "created_at", now),
            f_str(c, "updated_at", now),
            c.row_version,
            f_str(c, "origin_device_id", "server"),
            c.deleted_at.clone(),
        ],
    )?;
    Ok(if n > 0 {
        IdentityApplyOutcome::Applied
    } else {
        IdentityApplyOutcome::Unchanged
    })
}

fn apply_identity_change(
    conn: &rusqlite::Connection,
    now: &str,
    c: &IdentityChange,
) -> Result<IdentityApplyOutcome> {
    if let Some(missing) = identity_missing_fk(conn, c) {
        return Ok(IdentityApplyOutcome::MissingFk(missing));
    }
    match c.entity.as_str() {
        "role" => apply_role(conn, now, c),
        "team" => apply_team(conn, now, c),
        "user" => apply_user(conn, now, c),
        _ => Ok(IdentityApplyOutcome::Unchanged),
    }
}

/// 客户端身份应用：单事务、role → team（path 段数升序）→ user。
/// 不写 `change_log`（避免下行回环），也不触碰 push/pull 共享分支。
pub fn identity_apply(db: &mut Db, now: &str, page: &IdentityPage) -> Result<IdentityApplyReport> {
    let mut report = IdentityApplyReport::default();
    let mut merged: BTreeMap<String, StagedIdentity> = BTreeMap::new();
    {
        let conn = db.conn();
        let mut stmt =
            conn.prepare("SELECT key, value FROM sync_state WHERE key LIKE 'identity:stage:%'")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for (key, value) in rows.collect::<std::result::Result<Vec<_>, _>>()? {
            if let Ok(staged) = serde_json::from_str::<StagedIdentity>(&value) {
                merged.insert(
                    key.trim_start_matches("identity:stage:").to_string(),
                    staged,
                );
            }
        }
    }
    for rec in page
        .roles
        .iter()
        .chain(page.teams.iter())
        .chain(page.users.iter())
    {
        let logical = format!("{}:{}", rec.entity, rec.entity_id);
        match merged.get_mut(&logical) {
            Some(slot) => {
                if rec.row_version >= slot.change.row_version {
                    slot.change = rec.clone();
                }
            }
            None => {
                merged.insert(
                    logical,
                    StagedIdentity {
                        change: rec.clone(),
                        attempts: 0,
                    },
                );
            }
        }
    }
    let mut ordered: Vec<StagedIdentity> = merged.values().cloned().collect();
    ordered.sort_by_key(|s| identity_order_key(&s.change));
    let tx = db.conn_mut().transaction()?;
    let mut remaining = merged;
    for staged in ordered {
        let rec = staged.change.clone();
        let logical = format!("{}:{}", rec.entity, rec.entity_id);
        let stage_key = identity_stage_key(&rec);
        match apply_identity_change(&tx, now, &rec)? {
            IdentityApplyOutcome::Applied => {
                report.applied += 1;
                report.order.push(logical.clone());
                remaining.remove(&logical);
                tx.execute("DELETE FROM sync_state WHERE key=?1", [stage_key.as_str()])?;
            }
            IdentityApplyOutcome::Unchanged => {
                report.skipped += 1;
                report.order.push(logical.clone());
                remaining.remove(&logical);
                tx.execute("DELETE FROM sync_state WHERE key=?1", [stage_key.as_str()])?;
            }
            IdentityApplyOutcome::MissingFk(reason) => {
                report.staged += 1;
                let attempts = remaining
                    .get(&logical)
                    .map(|s| s.attempts)
                    .unwrap_or(staged.attempts)
                    + 1;
                if let Some(slot) = remaining.get_mut(&logical) {
                    slot.attempts = attempts;
                }
                if attempts >= 3 {
                    let err = json!({
                        "entity": rec.entity,
                        "entity_id": rec.entity_id,
                        "attempts": attempts,
                        "reason": reason,
                        "at": now,
                    });
                    identity_state_set(&tx, "identity:error", &serde_json::to_string(&err)?, now)?;
                    report.warnings.push(format!(
                        "身份记录 {}:{} 连续 {attempts} 次缺少外键（{reason}），已暂存待下轮重试",
                        rec.entity, rec.entity_id
                    ));
                }
            }
        }
    }
    for (logical, staged) in &remaining {
        identity_state_set(
            &tx,
            &format!("identity:stage:{logical}"),
            &serde_json::to_string(staged)?,
            now,
        )?;
    }
    tx.commit()?;
    Ok(report)
}

pub fn sync_status(db: &Db, actor: &Actor, now: &str) -> Result<Value> {
    // 本地同步引擎把完成时间写进 sync_state；远端 server 无该键时退回 change_log 最近时间。
    let sync_last: Option<String> = db
        .conn()
        .query_row(
            "SELECT value FROM sync_state WHERE key='last_sync_at'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let last_sync: Option<String> = match sync_last {
        Some(v) if !v.trim().is_empty() => Some(v),
        _ => db
            .conn()
            .query_row("SELECT MAX(at) FROM change_log", [], |r| {
                r.get::<_, Option<String>>(0)
            })?,
    };
    // 只统计当前用户可见（scope 内）的 open 冲突，与列表口径一致。
    let conflicts = open_conflicts(db, actor)?.len() as i64;
    // 本地同步引擎会在 sync_state 写入上次同步后的待推送数；远端 server 无该表行时为 0。
    let pending: i64 = db
        .conn()
        .query_row(
            "SELECT value FROM sync_state WHERE key='pending_count'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    let epoch = crate::store::cache_epoch(db.conn(), "metrics")?;
    Ok(json!({
        "last_sync_at": last_sync,
        "pending_count": pending,
        "conflict_count": conflicts,
        "metrics_epoch": epoch,
        "server_time": now,
        "user": actor.user_id.as_str(),
    }))
}

pub fn open_conflicts(db: &Db, actor: &Actor) -> Result<Vec<Value>> {
    let mut stmt = db.conn().prepare("SELECT id, entity, entity_id, server_row_version, client_row_version, conflict_fields, server_fields, client_fields, created_at FROM conflict WHERE status='open' ORDER BY created_at")?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, String>(0)?,
            "entity": r.get::<_, String>(1)?,
            "entity_id": r.get::<_, String>(2)?,
            "server_row_version": r.get::<_, i64>(3)?,
            "client_row_version": r.get::<_, i64>(4)?,
            "conflict_fields": serde_json::from_str::<Value>(&r.get::<_, String>(5)?).unwrap_or(json!([])),
            "server_fields": serde_json::from_str::<Value>(&r.get::<_, String>(6)?).unwrap_or(json!({})),
            "client_fields": serde_json::from_str::<Value>(&r.get::<_, String>(7)?).unwrap_or(json!({})),
            "created_at": r.get::<_, String>(8)?,
        }))
    })?;
    let all = rows.collect::<std::result::Result<Vec<_>, _>>()?;
    let mut visible = Vec::new();
    for mut item in all {
        let entity = item
            .get("entity")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let entity_id = item
            .get("entity_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let Some(table) = table_for(&entity) else {
            continue;
        };
        // 以当前实体行判定数据范围；看不到的记录不暴露冲突内容。
        let Some(row) = row_to_json(db.conn(), table, &entity_id)? else {
            continue;
        };
        let (owner_id, path) = match owner_team_path(db.conn(), &entity, &row) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if !rules::scope_allows(actor, &owner_id, &path) {
            continue;
        }
        // 冲突里保存的是双方字段快照，同样按角色裁剪后再下发。
        let server_fields = item.get("server_fields").cloned().unwrap_or(json!({}));
        let client_fields = item.get("client_fields").cloned().unwrap_or(json!({}));
        item["server_fields"] =
            rules::mask_entity_json(&entity, server_fields, actor, &owner_id, &path);
        item["client_fields"] =
            rules::mask_entity_json(&entity, client_fields, actor, &owner_id, &path);
        visible.push(item);
    }
    Ok(visible)
}

pub fn resolve_conflict(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    conflict_id: &Id,
    resolution: &str,
    chosen_fields: Option<Map<String, Value>>,
) -> Result<()> {
    let (entity, entity_id, status, server_fields, client_fields, conflict_fields_raw): (String, String, String, String, String, String) = db
        .conn()
        .query_row(
            "SELECT entity, entity_id, status, server_fields, client_fields, conflict_fields FROM conflict WHERE id=?1",
            [conflict_id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?
        .ok_or_else(|| crate::foundation::AppError::not_found("冲突不存在"))?;
    if status != "open" {
        return Err(crate::foundation::AppError::validation("冲突已裁决"));
    }
    let server: Value = serde_json::from_str(&server_fields)?;
    let client: Value = serde_json::from_str(&client_fields)?;
    let conflict_fields: Vec<String> =
        serde_json::from_str(&conflict_fields_raw).unwrap_or_default();
    let table = table_for(&entity)
        .ok_or_else(|| crate::foundation::AppError::validation("冲突实体不支持"))?;
    // 删除冲突：客户端快照带 deleted_at。裁决“保留客户端/勾选删除”时执行墓碑删除，
    // 而不是把 deleted_at 当普通字段更新（否则 change_log 会记成 upsert）。
    let delete_requested = conflict_fields.iter().any(|f| f == "deleted_at")
        && match resolution {
            "client" => client
                .get("deleted_at")
                .map(|v| !v.is_null())
                .unwrap_or(false),
            "fields" => chosen_fields
                .as_ref()
                .and_then(|m| m.get("deleted_at"))
                .map(|v| !v.is_null())
                .unwrap_or(false),
            _ => false,
        };
    if delete_requested {
        let owner_str = server
            .get("owner_id")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let owner = Id::from_str_checked(owner_str).unwrap_or_else(|_| actor.user_id.clone());
        let path = team_of(db.conn(), &owner)
            .and_then(|t| team_path(db.conn(), &t))
            .unwrap_or_else(|_| "/".into());
        let already_deleted = server
            .get("deleted_at")
            .map(|v| !v.is_null())
            .unwrap_or(false);
        if !already_deleted {
            write(
                db,
                WriteCtx::new(actor, "M1", AuditAction::Delete, &entity, &entity_id)
                    .at(now)
                    .changes(changes_json(vec![("deleted_at", json!(null), json!(now))])),
                'D',
                Some(ScopeRecord {
                    owner_id: &owner,
                    team_path: &path,
                }),
                |tx| {
                    tx.execute(
                        &format!("UPDATE {table} SET deleted_at=?2, updated_at=?2, updated_by=?3, row_version=row_version+1 WHERE id=?1"),
                        params![entity_id.as_str(), now, actor.user_id.as_str()],
                    )?;
                    append_change(
                        tx,
                        &entity,
                        &entity_id,
                        ChangeOp::Delete,
                        server
                            .get("row_version")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0)
                            + 1,
                        &json!({}),
                        Some(now),
                        &actor.device_id,
                        now,
                    )?;
                    Ok(())
                },
            )?;
        }
        db.conn().execute(
            "UPDATE conflict SET status='resolved', resolution=?2, resolved_by=?3, resolved_at=?4 WHERE id=?1",
            params![
                conflict_id.as_str(),
                resolution,
                actor.user_id.as_str(),
                now
            ],
        )?;
        return Ok(());
    }
    let mut apply = Map::new();
    match resolution {
        "server" => {}
        "client" => {
            for (k, v) in client.as_object().into_iter().flatten() {
                // 只覆盖真正冲突的字段，客户端同批提交的其他字段不回灌。
                if conflict_fields.iter().any(|f| f == k)
                    && allowed_fields(&entity).contains(&k.as_str())
                {
                    apply.insert(k.clone(), v.clone());
                }
            }
        }
        "fields" => {
            if let Some(chosen) = chosen_fields {
                for (k, v) in chosen {
                    if allowed_fields(&entity).contains(&k.as_str()) {
                        apply.insert(k.clone(), v);
                    }
                }
            }
        }
        other => {
            return Err(crate::foundation::AppError::validation(format!(
                "未知裁决方式：{other}"
            )))
        }
    }
    // S9.A6：归属冲突裁决同样受转交规则约束，不能借“保留客户端/逐字段”绕过。
    if apply.contains_key("owner_id") || apply.contains_key("team_id") {
        let target_owner = apply
            .get("owner_id")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| {
                server
                    .get("owner_id")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let target_owner = Id::from_str_checked(&target_owner)?;
        let target = crate::store::load_user(db.conn(), &target_owner)?;
        // 目标团队只认目标用户真实团队；裁决里的 team_id 不得用于绕过跨团队限制。
        let target_team = target.team_id.clone();
        let target_path = team_path(db.conn(), &target_team)?;
        rules::validate_transfer(actor, target.status == UserStatus::Active, &target_path)?;
        if matches!(entity.as_str(), "account" | "opportunity") {
            // 归属与团队必须一起落到目标用户真实团队，覆盖客户端/冲突快照里的伪造值。
            apply.insert("team_id".into(), json!(target_team.as_str()));
        }
    }
    let owner_str = server
        .get("owner_id")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let owner = Id::from_str_checked(owner_str).unwrap_or_else(|_| actor.user_id.clone());
    let path = team_of(db.conn(), &owner)
        .and_then(|t| team_path(db.conn(), &t))
        .unwrap_or_else(|_| "/".into());
    // 裁决同样受字段级可见性约束：不可见字段不得借「保留客户端」绕过。
    let hidden = rules::hidden_write_fields(&entity, actor, &owner);
    let mut ignored: Vec<String> = Vec::new();
    if !hidden.is_empty() {
        let keys: Vec<String> = apply.keys().cloned().collect();
        for key in keys {
            if hidden.contains(&key.as_str()) {
                apply.remove(&key);
                ignored.push(key);
            }
        }
    }
    if apply.is_empty() && !ignored.is_empty() {
        // 只含不可见字段：仍过 M7，避免越权方靠空裁决绕过角色检查。
        write(
            db,
            WriteCtx::new(actor, "M1", AuditAction::Update, &entity, &entity_id)
                .at(now)
                .reason(Some(format!(
                    "conflict {conflict_id} resolved by {resolution}"
                ))),
            'U',
            Some(ScopeRecord {
                owner_id: &owner,
                team_path: &path,
            }),
            |_tx| Ok(()),
        )?;
    }
    if !apply.is_empty() {
        let audit_changes: Vec<(&str, Value, Value)> = apply
            .iter()
            .map(|(k, v)| {
                (
                    k.as_str(),
                    server.get(k).cloned().unwrap_or(Value::Null),
                    v.clone(),
                )
            })
            .collect();
        write(
            db,
            WriteCtx::new(actor, "M1", AuditAction::Update, &entity, &entity_id)
                .at(now)
                .reason(Some(format!(
                    "conflict {conflict_id} resolved by {resolution}"
                )))
                .changes(changes_json(audit_changes)),
            'U',
            Some(ScopeRecord {
                owner_id: &owner,
                team_path: &path,
            }),
            |tx| {
                let mut sets = Vec::new();
                let mut vals: Vec<rusqlite::types::Value> =
                    vec![rusqlite::types::Value::Text(entity_id.clone())];
                for (idx, (k, v)) in apply.iter().enumerate() {
                    sets.push(format!("{k}=?{}", idx + 2));
                    vals.push(value_to_sql(v));
                }
                vals.push(rusqlite::types::Value::Text(now.to_string()));
                vals.push(rusqlite::types::Value::Text(actor.user_id.to_string()));
                let n = apply.len();
                let sql = format!("UPDATE {table} SET {}, updated_at=?{}, updated_by=?{}, row_version=row_version+1 WHERE id=?1", sets.join(", "), n + 2, n + 3);
                let refs: Vec<&dyn rusqlite::ToSql> =
                    vals.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
                tx.execute(&sql, refs.as_slice())?;
                // 裁决结果必须进 change_log，否则其他设备永远拉不到（不静默丢数据）。
                let payload = row_to_json(tx, table, &entity_id)?.unwrap_or(json!({}));
                let rv = payload
                    .get("row_version")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                append_change(
                    tx,
                    &entity,
                    &entity_id,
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
    }
    if !ignored.is_empty() {
        audit_denied_fields(db.conn_mut(), actor, now, &entity, &entity_id, &ignored);
    }
    db.conn().execute("UPDATE conflict SET status='resolved', resolution=?2, resolved_by=?3, resolved_at=?4 WHERE id=?1", params![conflict_id.as_str(), resolution, actor.user_id.as_str(), now])?;
    Ok(())
}

/// 桌面端离线队列：把本地未推送变更按 seq 排序（客户端实现），服务端只保证 push 幂等。
pub fn sort_offline_queue(mut changes: Vec<PushChange>) -> Vec<PushChange> {
    changes.sort_by_key(|c| c.change_id.as_str().to_string());
    changes
}

// ---------------------------------------------------------------------------
// S9.A6 离线拒绝队列：可见、可重试、可放弃并拉 server 版本
// ---------------------------------------------------------------------------

/// 本地 `sync_entity.state='rejected'` 列表（桌面本地库；自托管 server 通常为空）。
/// 返回最近一次本地快照，UI 用它在红点列表里展示被拒绝的内容而不丢本地字段。
pub fn rejected_items(db: &Db) -> Result<Vec<Value>> {
    let mut stmt = db.conn().prepare(
        "SELECT s.entity, s.entity_id, s.last_error, s.attempts, s.remote_row_version, s.updated_at,
                (SELECT payload FROM change_log c WHERE c.entity=s.entity AND c.entity_id=s.entity_id ORDER BY c.seq DESC LIMIT 1)
         FROM sync_entity s WHERE s.state='rejected' ORDER BY s.updated_at DESC",
    )?;
    let rows: Vec<(
        String,
        String,
        Option<String>,
        i64,
        i64,
        String,
        Option<String>,
    )> = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut items = Vec::new();
    for (entity, entity_id, last_error, attempts, remote_rv, updated_at, payload) in rows {
        let local = payload
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .unwrap_or_else(|| json!({}));
        items.push(json!({
            "entity": entity,
            "entity_id": entity_id,
            "state": "rejected",
            "last_error": last_error,
            "attempts": attempts,
            "remote_row_version": remote_rv,
            "updated_at": updated_at,
            "local_fields": local,
        }));
    }
    Ok(items)
}

/// 重新提交：把本地实体恢复为 idle，并把 push 游标回退到该实体的最早本地变更，
/// 下一轮同步会复用当前本地内容重新 push（不丢字段）。
pub fn retry_rejected(db: &Db, now: &str, entity: &str, entity_id: &str) -> Result<()> {
    let state: Option<String> = db
        .conn()
        .query_row(
            "SELECT state FROM sync_entity WHERE entity=?1 AND entity_id=?2",
            params![entity, entity_id],
            |r| r.get(0),
        )
        .optional()?;
    if state.as_deref() != Some("rejected") {
        return Err(crate::foundation::AppError::validation(
            "该记录不在被服务端拒绝状态",
        ));
    }
    db.conn().execute(
        "UPDATE sync_entity SET state='idle', last_error=NULL, pending_change_id=NULL,
                attempts=attempts+1, updated_at=?3 WHERE entity=?1 AND entity_id=?2",
        params![entity, entity_id, now],
    )?;
    let min_seq: Option<i64> = db
        .conn()
        .query_row(
            "SELECT MIN(seq) FROM change_log WHERE entity=?1 AND entity_id=?2",
            params![entity, entity_id],
            |r| r.get::<_, Option<i64>>(0),
        )
        .optional()?
        .flatten();
    if let Some(seq) = min_seq {
        let floor = seq.saturating_sub(1);
        let current: Option<String> = db
            .conn()
            .query_row(
                "SELECT value FROM sync_state WHERE key='push_cursor'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let should_rewind = current
            .as_deref()
            .and_then(|v| v.parse::<i64>().ok())
            .map(|v| v > floor)
            .unwrap_or(true);
        if should_rewind {
            db.conn().execute(
                "INSERT INTO sync_state (key, value, updated_at) VALUES ('push_cursor', ?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
                params![floor.to_string(), now],
            )?;
        }
    }
    Ok(())
}

/// 放弃本地被拒修改并拉回 server 版本：用最后一次服务端基线覆盖本地同步字段，
/// 同时把记录恢复为 idle；本地未同步的其他字段不回滚（不静默丢数据）。
pub fn discard_rejected(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    entity: &str,
    entity_id: &str,
) -> Result<()> {
    let (state, base_raw): (String, String) = db
        .conn()
        .query_row(
            "SELECT state, base_fields FROM sync_entity WHERE entity=?1 AND entity_id=?2",
            params![entity, entity_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| crate::foundation::AppError::not_found("本地同步基线不存在"))?;
    if state != "rejected" {
        return Err(crate::foundation::AppError::validation(
            "该记录不在被服务端拒绝状态",
        ));
    }
    let base: Map<String, Value> = serde_json::from_str(&base_raw).unwrap_or_default();
    let tx = db.conn_mut().transaction()?;
    crate::store::sync_apply::apply_server_fields(
        &tx,
        actor,
        now,
        entity,
        entity_id,
        &base,
        &format!("discard:{}", actor.device_id),
    )?;
    tx.execute(
        "UPDATE sync_entity SET state='idle', last_error=NULL, pending_change_id=NULL,
                attempts=attempts+1, updated_at=?3 WHERE entity=?1 AND entity_id=?2",
        params![entity, entity_id, now],
    )?;
    tx.commit()?;
    Ok(())
}
