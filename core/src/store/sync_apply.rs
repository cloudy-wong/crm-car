//! 同步落库（S8.4-B）：把远端快照/本地裁决结果写入本地业务表。
//!
//! 只在 `core/src/sync_client.rs` 的事务内调用，因此放在 store 层，满足
//! “store 之外不得出现业务表 raw UPDATE”的静态边界。写入仍追加 `change_log`。

use crate::foundation::{Id, Result};
use crate::models::{Actor, ChangeOp};
use crate::store::{append_change, row_to_json};
use crate::sync::{table_for, value_to_sql};
use rusqlite::{params_from_iter, Connection, Transaction};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy)]
pub struct RemoteApply {
    pub local_row_version: i64,
    pub changed: bool,
}

fn columns(conn: &Connection, table: &str) -> Result<Vec<(String, bool, Option<String>)>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(1)?,
            r.get::<_, i64>(3)? != 0,
            r.get::<_, Option<String>>(4)?,
        ))
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

fn has_live_row(conn: &Connection, table: &str, id: &str) -> Result<bool> {
    let sql = format!("SELECT COUNT(*) FROM {table} WHERE id=?1 AND deleted_at IS NULL");
    let n: i64 = conn.query_row(&sql, [id], |r| r.get(0))?;
    Ok(n > 0)
}

/// 远端用户/团队/父级在本地不存在时，降级到本地 actor 或置空，保证 FK 可落库。
fn map_ownership(
    conn: &Connection,
    table: &str,
    row: &mut Map<String, Value>,
    _actor: &Actor,
) -> Result<()> {
    if matches!(table, "account" | "opportunity" | "task") {
        if let Some(Value::String(owner)) = row.get("owner_id") {
            if !has_live_row(conn, "user", owner)? {
                // 本地账号体系与远端独立：单人桌面把归属映射到本地当前用户。
                let local: String = conn.query_row(
                    "SELECT id FROM user WHERE deleted_at IS NULL ORDER BY created_at LIMIT 1",
                    [],
                    |r| r.get(0),
                )?;
                row.insert("owner_id".into(), json!(local));
            }
        }
        if let Some(Value::String(team)) = row.get("team_id") {
            if !has_live_row(conn, "team", team)? {
                let local: String = conn.query_row(
                    "SELECT id FROM team WHERE deleted_at IS NULL ORDER BY created_at LIMIT 1",
                    [],
                    |r| r.get(0),
                )?;
                row.insert("team_id".into(), json!(local));
            }
        }
    }
    if table == "account" {
        for key in ["parent_id", "merged_into_id"] {
            if let Some(Value::String(v)) = row.get(key) {
                if !has_live_row(conn, "account", v)? {
                    row.insert(key.into(), Value::Null);
                }
            }
        }
    }
    Ok(())
}

fn fallback_value(
    table: &str,
    column: &str,
    row: &Map<String, Value>,
    entity_id: &str,
    now: &str,
    device_id: &str,
) -> Option<Value> {
    match (table, column) {
        ("account", "norm_name") => row
            .get("name")
            .and_then(Value::as_str)
            .map(|n| json!(crate::rules::normalize_name(n))),
        ("account", "industry") => Some(json!("其他")),
        ("account", "source") => Some(json!("自建")),
        ("account", "level") => Some(json!("C")),
        ("account", "status") => Some(json!("lead")),
        ("account", "depth") => Some(json!(1)),
        ("opportunity", "code") => {
            let tail = entity_id.get(18..).unwrap_or(entity_id);
            Some(json!(format!("OPP-{tail}")))
        }
        ("opportunity", "stage") => Some(json!("S0")),
        ("opportunity", "amount_cents") => Some(json!(0)),
        ("opportunity", "currency") => Some(json!("CNY")),
        ("opportunity", "source") => Some(json!("自建")),
        ("opportunity", "stage_entered_at") => Some(json!(now)),
        ("opportunity", "is_stale") => Some(json!(0)),
        ("opportunity", "frozen") => Some(json!(0)),
        ("contact", "decision_role") => Some(json!("未知")),
        ("contact", "is_primary") => Some(json!(0)),
        ("contact", "status") => Some(json!("active")),
        ("contract", "status") => Some(json!("draft")),
        ("contract", "currency") => Some(json!("CNY")),
        ("contract", "amount_cents") => Some(json!(0)),
        ("contract", "contract_no") => {
            let tail = entity_id.get(18..).unwrap_or(entity_id);
            Some(json!(format!("HT-{tail}")))
        }
        ("task", "status") => Some(json!("open")),
        ("task", "urgency") => Some(json!("normal")),
        ("activity", "activity_type") => Some(json!("note")),
        ("activity", "result") => Some(json!("未知")),
        ("activity", "occurred_at") => Some(json!(now)),
        (_, "row_version") => Some(json!(1)),
        (_, "origin_device_id") => Some(json!(device_id)),
        (_, "created_at") | (_, "updated_at") => Some(json!(now)),
        (_, "created_by") | (_, "updated_by") => Some(json!("sync")),
        _ => None,
    }
}

fn insert_remote_row(
    tx: &Transaction<'_>,
    entity: &str,
    entity_id: &str,
    remote: &Map<String, Value>,
    actor: &Actor,
    now: &str,
    device_id: &str,
) -> Result<i64> {
    let table = table_for(entity).ok_or_else(|| {
        crate::foundation::AppError::validation(format!("不是同步实体：{entity}"))
    })?;
    let mut row = remote.clone();
    row.insert("id".into(), json!(entity_id));
    row.insert("row_version".into(), json!(1));
    row.insert("origin_device_id".into(), json!(device_id));
    map_ownership(tx, table, &mut row, actor)?;

    let mut cols: Vec<String> = Vec::new();
    let mut values: Vec<rusqlite::types::Value> = Vec::new();
    for (name, notnull, default) in columns(tx, table)? {
        let value = match row.get(&name) {
            Some(v) if !v.is_null() => Some(v.clone()),
            _ => fallback_value(table, &name, &row, entity_id, now, device_id),
        };
        match value {
            Some(v) => {
                cols.push(name);
                values.push(value_to_sql(&v));
            }
            None => {
                if notnull && default.is_none() {
                    return Err(crate::foundation::AppError::internal(format!(
                        "远端快照缺少必填列 {table}.{name}，无法在本地重建该行"
                    )));
                }
            }
        }
    }
    let placeholders: Vec<String> = (1..=cols.len()).map(|i| format!("?{i}")).collect();
    let sql = format!(
        "INSERT INTO {table} ({}) VALUES ({})",
        cols.join(", "),
        placeholders.join(", ")
    );
    tx.execute(&sql, params_from_iter(values.iter()))?;
    append_change(
        tx,
        entity,
        entity_id,
        ChangeOp::Upsert,
        1,
        &row_to_json(tx, table, entity_id)?.unwrap_or(json!({})),
        None,
        device_id,
        now,
    )?;
    Ok(1)
}

/// 应用远端 upsert/delete 快照：冲突字段与本地未推送字段保留本地值，其余取远端值。
#[allow(clippy::too_many_arguments)]
pub fn apply_remote_change(
    tx: &Transaction<'_>,
    actor: &Actor,
    now: &str,
    entity: &str,
    entity_id: &str,
    remote: &Map<String, Value>,
    conflict_fields: &BTreeSet<String>,
    local_dirty: &BTreeSet<String>,
    device_id: &str,
) -> Result<RemoteApply> {
    let table = table_for(entity).ok_or_else(|| {
        crate::foundation::AppError::validation(format!("不是同步实体：{entity}"))
    })?;
    let Some(local) = row_to_json(tx, table, entity_id)? else {
        let rv = insert_remote_row(tx, entity, entity_id, remote, actor, now, device_id)?;
        return Ok(RemoteApply {
            local_row_version: rv,
            changed: true,
        });
    };
    let local_map = local.as_object().cloned().unwrap_or_default();
    let local_rv = local_map
        .get("row_version")
        .and_then(Value::as_i64)
        .unwrap_or(1);
    let mut row = remote.clone();
    map_ownership(tx, table, &mut row, actor)?;

    let col_names: BTreeSet<String> = columns(tx, table)?.into_iter().map(|(n, _, _)| n).collect();
    let mut sets: Vec<(String, Value)> = Vec::new();
    for (key, value) in &row {
        if key == "id" || key == "row_version" || !col_names.contains(key) {
            continue;
        }
        if conflict_fields.contains(key) {
            continue; // 冲突字段保留本地值，交由 UI 裁决
        }
        if key == "deleted_at" {
            // 墓碑字段单独处理：非冲突时按远端快照覆盖。
        } else if local_dirty.contains(key) && !conflict_fields.contains(key) {
            let current = local_map.get(key).cloned().unwrap_or(Value::Null);
            if current != *value {
                continue; // 本地未推送的修改优先，等 push 再合并
            }
        }
        let current = local_map.get(key).cloned().unwrap_or(Value::Null);
        if current == *value {
            continue;
        }
        sets.push((key.clone(), value.clone()));
    }
    if sets.is_empty() {
        return Ok(RemoteApply {
            local_row_version: local_rv,
            changed: false,
        });
    }
    let mut assigns: Vec<String> = sets.iter().map(|(k, _)| format!("{k}=?")).collect();
    assigns.push("row_version=row_version+1".into());
    let sql = format!("UPDATE {table} SET {} WHERE id=?", assigns.join(", "));
    let mut values: Vec<rusqlite::types::Value> =
        sets.iter().map(|(_, v)| value_to_sql(v)).collect();
    values.push(rusqlite::types::Value::Text(entity_id.to_string()));
    tx.execute(&sql, params_from_iter(values.iter()))?;

    let after = row_to_json(tx, table, entity_id)?.unwrap_or(json!({}));
    let rv = after
        .get("row_version")
        .and_then(Value::as_i64)
        .unwrap_or(local_rv + 1);
    let deleted = after
        .get("deleted_at")
        .map(|v| !v.is_null())
        .unwrap_or(false);
    let op = if deleted {
        ChangeOp::Delete
    } else {
        ChangeOp::Upsert
    };
    let deleted_at = after
        .get("deleted_at")
        .and_then(Value::as_str)
        .map(str::to_string);
    append_change(
        tx,
        entity,
        entity_id,
        op,
        rv,
        &after,
        deleted_at.as_deref(),
        device_id,
        now,
    )?;
    Ok(RemoteApply {
        local_row_version: rv,
        changed: true,
    })
}

/// 裁决“保留服务端/逐字段选择”时，把服务端快照中的字段写回本地行。
pub fn apply_server_fields(
    tx: &Transaction<'_>,
    actor: &Actor,
    now: &str,
    entity: &str,
    entity_id: &str,
    fields: &Map<String, Value>,
    device_id: &str,
) -> Result<bool> {
    let table = table_for(entity).ok_or_else(|| {
        crate::foundation::AppError::validation(format!("不是同步实体：{entity}"))
    })?;
    let Some(local) = row_to_json(tx, table, entity_id)? else {
        return Ok(false);
    };
    let local_map = local.as_object().cloned().unwrap_or_default();
    let local_rv = local_map
        .get("row_version")
        .and_then(Value::as_i64)
        .unwrap_or(1);
    let mut row = fields.clone();
    map_ownership(tx, table, &mut row, actor)?;
    let col_names: BTreeSet<String> = columns(tx, table)?.into_iter().map(|(n, _, _)| n).collect();
    let mut sets: Vec<(String, Value)> = Vec::new();
    for (key, value) in &row {
        if key == "id" || key == "row_version" || !col_names.contains(key) {
            continue;
        }
        let current = local_map.get(key).cloned().unwrap_or(Value::Null);
        if current == *value {
            continue;
        }
        sets.push((key.clone(), value.clone()));
    }
    if sets.is_empty() {
        return Ok(false);
    }
    let mut assigns: Vec<String> = sets.iter().map(|(k, _)| format!("{k}=?")).collect();
    assigns.push("row_version=row_version+1".into());
    let sql = format!("UPDATE {table} SET {} WHERE id=?", assigns.join(", "));
    let mut values: Vec<rusqlite::types::Value> =
        sets.iter().map(|(_, v)| value_to_sql(v)).collect();
    values.push(rusqlite::types::Value::Text(entity_id.to_string()));
    tx.execute(&sql, params_from_iter(values.iter()))?;

    let after = row_to_json(tx, table, entity_id)?.unwrap_or(json!({}));
    let rv = after
        .get("row_version")
        .and_then(Value::as_i64)
        .unwrap_or(local_rv + 1);
    let deleted = after
        .get("deleted_at")
        .map(|v| !v.is_null())
        .unwrap_or(false);
    let op = if deleted {
        ChangeOp::Delete
    } else {
        ChangeOp::Upsert
    };
    let deleted_at = after
        .get("deleted_at")
        .and_then(Value::as_str)
        .map(str::to_string);
    append_change(
        tx,
        entity,
        entity_id,
        op,
        rv,
        &after,
        deleted_at.as_deref(),
        device_id,
        now,
    )?;
    Ok(true)
}

/// 本地当前行快照（不含 UI 结构）。
pub fn current_row(conn: &Connection, entity: &str, entity_id: &str) -> Result<Option<Value>> {
    let Some(table) = table_for(entity) else {
        return Ok(None);
    };
    row_to_json(conn, table, entity_id)
}

/// 校验实体 id 是否仍是合法 ULID（冲突/游标数据来自不可信 JSON）。
pub fn parse_entity_id(raw: &str) -> Result<Id> {
    Id::from_str_checked(raw)
}
