use super::*;
use crate::crypto::{self, MasterKey};
use crate::foundation::{sha256_hex, Id, Result};
use crate::models::*;
use crate::ports::Files;
use crate::rules;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

// ---------------------------------------------------------------------------
// 自定义字段
// ---------------------------------------------------------------------------

pub struct NewCustomField {
    pub entity_type: String,
    pub field_key: String,
    pub label: String,
    pub data_type: CustomDataType,
    pub enum_options: Option<Vec<String>>,
    pub required: bool,
    pub max_len: Option<i32>,
    pub visible_roles: Option<Vec<String>>,
    pub editable_roles: Option<Vec<String>>,
    pub indexed: bool,
}

pub fn define_custom_field(db: &mut Db, actor: &Actor, now: &str, input: NewCustomField) -> Result<CustomFieldDef> {
    if !["account", "contact", "opportunity", "contract", "activity"].contains(&input.entity_type.as_str()) {
        return Err(AppError::validation("entity_type 非法"));
    }
    let re = regex::Regex::new(r"^[a-z][a-z0-9_]{1,39}$").expect("field_key regex");
    if !re.is_match(&input.field_key) {
        return Err(AppError::validation("field_key 必须匹配 ^[a-z][a-z0-9_]{1,39}$"));
    }
    if input.data_type == CustomDataType::Enum && input.enum_options.as_deref().unwrap_or(&[]).is_empty() {
        return Err(AppError::validation("enum 类型必须提供 enum_options"));
    }
    let count = get_i64(db.conn(), "SELECT COUNT(*) FROM custom_field_def WHERE entity_type=?1 AND deleted_at IS NULL", &[&input.entity_type])?;
    if count >= 50 {
        return Err(AppError::validation("单实体自定义字段上限 50 个"));
    }
    if input.indexed {
        let indexed = get_i64(db.conn(), "SELECT COUNT(*) FROM custom_field_def WHERE entity_type=?1 AND indexed=1 AND deleted_at IS NULL", &[&input.entity_type])?;
        if indexed >= 8 {
            return Err(AppError::validation("索引字段上限 8 个"));
        }
    }
    let id = Id::new();
    let visible = input.visible_roles.clone().unwrap_or_else(|| vec!["admin".into()]);
    let editable = input.editable_roles.clone().unwrap_or_else(|| vec!["admin".into()]);
    write(
        db,
        WriteCtx::new(actor, "M8", AuditAction::Create, "custom_field_def", id.as_str())
            .at(now)
            .changes(changes_json(vec![("field_key", Value::Null, json!(input.field_key)), ("data_type", Value::Null, json!(input.data_type.as_str()))])),
        'C',
        None,
        |tx| {
            tx.execute(
                "INSERT INTO custom_field_def (id, entity_type, field_key, label, data_type, enum_options_json, required, max_len, visible_roles, editable_roles, indexed, sort_order, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,100,?12,?13,?12,?13,1,?14)",
                params![
                    id.as_str(), input.entity_type, input.field_key, input.label, input.data_type.as_str(),
                    input.enum_options.as_ref().map(|o| serde_json::to_string(o).unwrap_or_else(|_| "[]".into())),
                    input.required as i64, input.max_len, serde_json::to_string(&visible)?, serde_json::to_string(&editable)?,
                    input.indexed as i64, now, actor.user_id.as_str(), actor.device_id
                ],
            )?;
            Ok(())
        },
    )?;
    get_custom_field(db.conn(), &id)
}

pub fn map_custom_field(row: &rusqlite::Row<'_>) -> rusqlite::Result<CustomFieldDef> {
    Ok(CustomFieldDef {
        id: id_from_str(&row.get::<_, String>(0)?).map_err(to_sql_err)?,
        entity_type: row.get(1)?,
        field_key: row.get(2)?,
        label: row.get(3)?,
        data_type: CustomDataType::parse(&row.get::<_, String>(4)?).map_err(to_sql_err)?,
        enum_options: row.get::<_, Option<String>>(5)?.map(|s| serde_json::from_str(&s).unwrap_or_default()),
        required: row.get::<_, i64>(6)? != 0,
        default_value: row.get(7)?,
        max_len: row.get(8)?,
        min_value_cents: row.get(9)?,
        max_value_cents: row.get(10)?,
        visible_roles: row.get::<_, String>(11)?.parse::<Value>().map(|v| serde_json::from_value(v).unwrap_or_default()).unwrap_or_default(),
        editable_roles: row.get::<_, String>(12)?.parse::<Value>().map(|v| serde_json::from_value(v).unwrap_or_default()).unwrap_or_default(),
        indexed: row.get::<_, i64>(13)? != 0,
        sort_order: row.get(14)?,
    })
}

pub fn get_custom_field(conn: &Connection, id: &Id) -> Result<CustomFieldDef> {
    conn.query_row(
        "SELECT id, entity_type, field_key, label, data_type, enum_options_json, required, default_value, max_len, min_value_cents, max_value_cents, visible_roles, editable_roles, indexed, sort_order FROM custom_field_def WHERE id=?1 AND deleted_at IS NULL",
        [id.as_str()],
        map_custom_field,
    )
    .optional()?
    .ok_or_else(|| AppError::not_found("自定义字段不存在"))
}

pub fn list_custom_fields(conn: &Connection, entity_type: &str) -> Result<Vec<CustomFieldDef>> {
    let mut stmt = conn.prepare(
        "SELECT id, entity_type, field_key, label, data_type, enum_options_json, required, default_value, max_len, min_value_cents, max_value_cents, visible_roles, editable_roles, indexed, sort_order FROM custom_field_def WHERE entity_type=?1 AND deleted_at IS NULL ORDER BY sort_order",
    )?;
    let rows = stmt.query_map([entity_type], map_custom_field)?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn set_custom_value(db: &mut Db, actor: &Actor, now: &str, field_def_id: &Id, entity_id: &Id, raw: Value) -> Result<Value> {
    let def = get_custom_field(db.conn(), field_def_id)?;
    if !def.editable_roles.iter().any(|r| r == actor.role.as_str()) && !actor.is_admin() {
        return Err(AppError::denied("当前角色不可编辑该自定义字段"));
    }
    let value = rules::validate_custom_value(&def, &raw)?;
    let column = rules::custom_value_column(&def, &value)?;
    let exists: Option<String> =
        db.conn().query_row("SELECT id FROM custom_field_value WHERE field_def_id=?1 AND entity_id=?2 AND deleted_at IS NULL", params![field_def_id.as_str(), entity_id.as_str()], |r| r.get(0)).optional()?;
    let id = exists.as_deref().and_then(|s| Id::from_str_checked(s).ok()).unwrap_or_else(Id::new);
    let (text, num, date, boolean): (Option<String>, Option<i64>, Option<String>, Option<i64>) = match &value {
        rules::CustomValue::Text(v) => (Some(v.clone()), None, None, None),
        rules::CustomValue::Num(v) => (None, Some(*v), None, None),
        rules::CustomValue::Date(v) => (None, None, Some(v.clone()), None),
        rules::CustomValue::Bool(v) => (None, None, None, Some(*v as i64)),
        rules::CustomValue::Empty => (None, None, None, None),
    };
    let _ = column;
    write(
        db,
        WriteCtx::new(actor, "M8", AuditAction::Update, "custom_field_value", id.as_str())
            .at(now)
            .changes(changes_json(vec![("value", json!(null), raw.clone())])),
        'U',
        None,
        |tx| {
            tx.execute("UPDATE custom_field_value SET value_text=NULL, value_num=NULL, value_date=NULL, value_bool=NULL, deleted_at=NULL WHERE id=?1", [id.as_str()])?;
            if exists.is_some() {
                tx.execute(
                    "UPDATE custom_field_value SET value_text=?2, value_num=?3, value_date=?4, value_bool=?5, updated_at=?6, updated_by=?7, row_version=row_version+1 WHERE id=?1",
                    params![id.as_str(), text, num, date, boolean, now, actor.user_id.as_str()],
                )?;
            } else {
                tx.execute(
                    "INSERT INTO custom_field_value (id, field_def_id, entity_type, entity_id, value_text, value_num, value_date, value_bool, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?9,?10,1,?11)",
                    params![id.as_str(), field_def_id.as_str(), def.entity_type, entity_id.as_str(), text, num, date, boolean, now, actor.user_id.as_str(), actor.device_id],
                )?;
            }
            Ok(())
        },
    )?;
    Ok(json!({"id": id.as_str(), "column": column, "value": raw}))
}

// ---------------------------------------------------------------------------
// 保存视图
// ---------------------------------------------------------------------------

pub fn create_saved_view(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    name: &str,
    entity_type: &str,
    scope: ViewScope,
    filter: Value,
    sort: Value,
    columns: Value,
) -> Result<SavedView> {
    rules::validate_view_scope(actor, scope)?;
    let custom_filters = extract_custom_filters(db.conn(), entity_type, &filter)?;
    rules::validate_custom_filters(&custom_filters)?;
    let columns = validate_view_columns(db.conn(), entity_type, &columns)?;
    let id = Id::new();
    write(
        db,
        WriteCtx::new(actor, "M5", AuditAction::Create, "saved_view", id.as_str())
            .at(now)
            .changes(changes_json(vec![("name", Value::Null, json!(name))])),
        'C',
        None,
        |tx| {
            tx.execute(
                "INSERT INTO saved_view (id, name, entity_type, owner_id, scope, filter_json, sort_json, columns_json, is_invalid, created_at, updated_at, created_by, updated_by)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,0,?9,?9,?10,?10)",
                params![id.as_str(), name, entity_type, actor.user_id.as_str(), scope.as_str(), serde_json::to_string(&filter)?, serde_json::to_string(&sort)?, serde_json::to_string(&columns)?, now, actor.user_id.as_str()],
            )?;
            Ok(())
        },
    )?;
    get_saved_view(db.conn(), &id)
}

fn extract_custom_filters(conn: &Connection, entity_type: &str, filter: &Value) -> Result<Vec<(bool, String)>> {
    let defs = list_custom_fields(conn, entity_type)?;
    let mut out = Vec::new();
    if let Some(arr) = filter.get("custom_fields").and_then(|v| v.as_array()) {
        for item in arr {
            let key = item.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let def = defs.iter().find(|d| d.field_key == key).ok_or_else(|| AppError::validation(format!("自定义字段 {key} 不存在，视图无效")))?;
            out.push((def.indexed, def.field_key.clone()));
        }
    }
    Ok(out)
}

fn validate_view_columns(conn: &Connection, entity_type: &str, columns: &Value) -> Result<Value> {
    let allowed: Vec<&str> = match entity_type {
        "account" => vec!["name", "industry", "level", "status", "owner_id", "phone", "email", "tax_no", "updated_at", "internal_note"],
        "opportunity" => vec!["code", "name", "stage", "amount_cents", "currency", "expected_close_date", "owner_id", "probability"],
        "contract" => vec!["contract_no", "title", "amount_cents", "currency", "sign_date", "status", "account_id"],
        _ => vec!["id"],
    };
    let defs = list_custom_fields(conn, entity_type)?;
    let mut out = Vec::new();
    if let Some(arr) = columns.as_array() {
        for col in arr {
            let name = col.as_str().unwrap_or("");
            if name == "internal_note" {
                continue; // 无权列自动剔除（R-016/BR-12）
            }
            if allowed.iter().any(|c| *c == name) || defs.iter().any(|d| d.field_key == name) {
                out.push(json!(name));
            }
        }
    }
    Ok(Value::Array(out))
}

pub fn get_saved_view(conn: &Connection, id: &Id) -> Result<SavedView> {
    conn.query_row(
        "SELECT id, name, entity_type, owner_id, scope, filter_json, sort_json, columns_json, is_invalid FROM saved_view WHERE id=?1",
        [id.as_str()],
        |row| {
            Ok(SavedView {
                id: id_from_str(&row.get::<_, String>(0)?).map_err(to_sql_err)?,
                name: row.get(1)?,
                entity_type: row.get(2)?,
                owner_id: id_from_str(&row.get::<_, String>(3)?).map_err(to_sql_err)?,
                scope: ViewScope::parse(&row.get::<_, String>(4)?).map_err(to_sql_err)?,
                filter: serde_json::from_str(&row.get::<_, String>(5)?).unwrap_or(json!({})),
                sort: serde_json::from_str(&row.get::<_, String>(6)?).unwrap_or(json!({})),
                columns: serde_json::from_str(&row.get::<_, String>(7)?).unwrap_or(json!([])),
                is_invalid: row.get::<_, i64>(8)? != 0,
            })
        },
    )
    .optional()?
    .ok_or_else(|| AppError::not_found("保存视图不存在"))
}

pub fn update_saved_view(db: &mut Db, actor: &Actor, now: &str, id: &Id, filter: Option<Value>, sort: Option<Value>, columns: Option<Value>) -> Result<SavedView> {
    let view = get_saved_view(db.conn(), id)?;
    if view.owner_id != actor.user_id && !actor.is_admin() {
        return Err(AppError::denied("只能修改自己的视图"));
    }
    let filter = filter.unwrap_or(view.filter.clone());
    let custom_filters = extract_custom_filters(db.conn(), &view.entity_type, &filter)?;
    rules::validate_custom_filters(&custom_filters)?;
    let columns = columns.map(|c| validate_view_columns(db.conn(), &view.entity_type, &c)).transpose()?.unwrap_or(view.columns.clone());
    write(
        db,
        WriteCtx::new(actor, "M5", AuditAction::Update, "saved_view", id.as_str())
            .at(now)
            .changes(changes_json(vec![("filter", view.filter.clone(), filter.clone())])),
        'U',
        None,
        |tx| {
            tx.execute(
                "UPDATE saved_view SET filter_json=?2, sort_json=?3, columns_json=?4, updated_at=?5, updated_by=?6 WHERE id=?1",
                params![id.as_str(), serde_json::to_string(&filter)?, serde_json::to_string(sort.as_ref().unwrap_or(&view.sort))?, serde_json::to_string(&columns)?, now, actor.user_id.as_str()],
            )?;
            Ok(())
        },
    )?;
    get_saved_view(db.conn(), id)
}

// ---------------------------------------------------------------------------
// 批量（BR-10）
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BatchAction {
    ChangeOwner { target_user: Id },
    AddTag { tag_id: Id },
    ChangeStatus { to: String, reason: Option<String> },
    SoftDelete,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BatchRowResult {
    pub id: String,
    pub ok: bool,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BatchOutcome {
    pub sync: bool,
    pub job_id: Option<String>,
    pub processed: usize,
    pub failed: usize,
    pub results: Vec<BatchRowResult>,
}

pub fn run_batch(db: &mut Db, actor: &Actor, now: &str, ids: &[Id], action: BatchAction) -> Result<BatchOutcome> {
    if ids.is_empty() {
        return Err(AppError::validation("批量操作至少选择 1 条记录"));
    }
    let mut forbidden = Vec::new();
    for id in ids {
        match get_account(db.conn(), id) {
            Ok(a) => {
                let path = team_path(db.conn(), &a.team_id)?;
                if !rules::scope_allows(actor, &a.owner_id, &path) {
                    forbidden.push(id.as_str().to_string());
                }
            }
            Err(_) => forbidden.push(id.as_str().to_string()),
        }
    }
    if !forbidden.is_empty() {
        return Err(AppError::denied("批次包含数据范围外记录，整批拒绝").with_details(json!({"forbidden_ids": forbidden})));
    }
    let sync = ids.len() <= 200;
    let job_id = if sync {
        None
    } else {
        let id = Id::new();
        db.conn().execute(
            "INSERT INTO background_job (id, kind, total, processed, failed, status, actor_id, created_at) VALUES (?1,'batch',?2,0,0,'running',?3,?4)",
            params![id.as_str(), ids.len() as i64, actor.user_id.as_str(), now],
        )?;
        Some(id)
    };
    let mut results = Vec::new();
    let mut failed = 0usize;
    for id in ids {
        let outcome = match &action {
            BatchAction::ChangeOwner { target_user } => transfer_account(db, actor, now, id, target_user, false).map(|_| "owner 已更新".to_string()),
            BatchAction::AddTag { tag_id } => add_tag_link(db, actor, now, tag_id, "account", id).map(|_| "标签已添加".to_string()),
            BatchAction::ChangeStatus { to, reason } => {
                let status = AccountStatus::parse(to)?;
                transition_account(db, actor, now, id, status, reason.clone()).map(|_| "状态已更新".to_string())
            }
            BatchAction::SoftDelete => {
                let open = get_i64(db.conn(), "SELECT COUNT(*) FROM opportunity WHERE account_id=?1 AND stage NOT IN ('W','L') AND deleted_at IS NULL", [id.as_str()])?;
                if open > 0 {
                    Err(AppError::validation(format!("被 {open} 个未终结商机引用，跳过软删")))
                } else {
                    delete_account(db, actor, now, id).map(|_| "已软删".to_string())
                }
            }
        };
        match outcome {
            Ok(msg) => results.push(BatchRowResult { id: id.as_str().to_string(), ok: true, message: msg }),
            Err(e) => {
                failed += 1;
                results.push(BatchRowResult { id: id.as_str().to_string(), ok: false, message: e.message });
            }
        }
    }
    if let Some(job) = &job_id {
        let errors: Vec<_> = results.iter().filter(|r| !r.ok).collect();
        db.conn().execute(
            "UPDATE background_job SET processed=?2, failed=?3, status='done', errors_json=?4, finished_at=?5 WHERE id=?1",
            params![job.as_str(), ids.len() as i64, failed as i64, serde_json::to_string(&errors)?, now],
        )?;
    }
    Ok(BatchOutcome { sync, job_id: job_id.map(|j| j.as_str().to_string()), processed: ids.len(), failed, results })
}

pub fn get_background_job(conn: &Connection, id: &Id) -> Result<Value> {
    conn.query_row(
        "SELECT id, kind, total, processed, failed, status, errors_json, created_at, finished_at FROM background_job WHERE id=?1",
        [id.as_str()],
        |r| Ok(json!({
            "id": r.get::<_, String>(0)?,
            "kind": r.get::<_, String>(1)?,
            "total": r.get::<_, i64>(2)?,
            "processed": r.get::<_, i64>(3)?,
            "failed": r.get::<_, i64>(4)?,
            "status": r.get::<_, String>(5)?,
            "errors": r.get::<_, Option<String>>(6)?.and_then(|s| serde_json::from_str::<Value>(&s).ok()),
            "created_at": r.get::<_, String>(7)?,
            "finished_at": r.get::<_, Option<String>>(8)?,
        })),
    )
    .optional()?
    .ok_or_else(|| AppError::not_found("后台作业不存在"))
}

pub fn add_tag_link(db: &mut Db, actor: &Actor, now: &str, tag_id: &Id, entity_type: &str, entity_id: &Id) -> Result<()> {
    let tag_exists = get_i64(db.conn(), "SELECT COUNT(*) FROM tag WHERE id=?1 AND deleted_at IS NULL", [tag_id.as_str()])?;
    if tag_exists == 0 {
        return Err(AppError::not_found("标签不存在"));
    }
    let id = Id::new();
    write(
        db,
        WriteCtx::new(actor, "M5", AuditAction::Update, "tag_link", id.as_str())
            .at(now)
            .changes(changes_json(vec![("tag_id", json!(null), json!(tag_id.as_str()))])),
        'U',
        None,
        |tx| {
            tx.execute(
                "INSERT INTO tag_link (id, tag_id, entity_type, entity_id, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                 VALUES (?1,?2,?3,?4,?5,?6,?5,?6,1,?7)",
                params![id.as_str(), tag_id.as_str(), entity_type, entity_id.as_str(), now, actor.user_id.as_str(), actor.device_id],
            )?;
            Ok(())
        },
    )
}

// ---------------------------------------------------------------------------
// 附件（BR-14 / R-013）
// ---------------------------------------------------------------------------

pub struct AttachmentMeta {
    pub id: Id,
    pub content_hash: String,
    pub storage_key: String,
    pub storage_kind: String,
    pub size_bytes: i64,
    pub ref_count: i64,
    pub is_internal: bool,
}

pub fn upload_attachment(
    db: &mut Db,
    files: &dyn Files,
    key: &MasterKey,
    actor: &Actor,
    now: &str,
    entity_type: &str,
    entity_id: &Id,
    file_name: &str,
    mime: &str,
    bytes: &[u8],
    is_internal: bool,
) -> Result<AttachmentMeta> {
    if bytes.len() > 200 * 1024 * 1024 {
        return Err(AppError::validation("附件单文件上限 200 MB"));
    }
    if file_name.contains('/') || file_name.contains('\\') {
        return Err(AppError::validation("文件名不得包含路径分隔符（K1）"));
    }
    crate::foundation::ensure_no_absolute_path(file_name)?;
    let hash = sha256_hex(bytes);
    let storage_key = crypto::storage_key_for(&hash);
    let existing: Option<(String, i64, i64)> = db
        .conn()
        .query_row("SELECT id, size_bytes, ref_count FROM attachment WHERE content_hash=?1 AND deleted_at IS NULL", [hash.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    if let Some((id, size, refs)) = existing {
        db.conn().execute("UPDATE attachment SET ref_count=ref_count+1, updated_at=?2, updated_by=?3 WHERE id=?1", params![id, now, actor.user_id.as_str()])?;
        return Ok(AttachmentMeta { id: Id::from_str_checked(&id)?, content_hash: hash, storage_key, storage_kind: "local_blob".into(), size_bytes: size, ref_count: refs + 1, is_internal });
    }
    let encrypted = crypto::encrypt_attachment(key, bytes, &hash)?;
    files.put_blob_at(&storage_key, &encrypted)?;
    let id = Id::new();
    db.conn().execute(
        "INSERT INTO attachment (id, entity_type, entity_id, file_name, mime, size_bytes, content_hash, storage_key, storage_kind, is_internal, ref_count, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'local_blob',?9,1,?10,?11,?10,?11,1,?12)",
        params![id.as_str(), entity_type, entity_id.as_str(), file_name, mime, bytes.len() as i64, hash, storage_key, is_internal as i64, now, actor.user_id.as_str(), actor.device_id],
    )?;
    db.conn().execute("UPDATE storage_usage SET bytes=bytes+?1 WHERE key='blob_total'", [bytes.len() as i64])?;
    Ok(AttachmentMeta { id, content_hash: hash, storage_key, storage_kind: "local_blob".into(), size_bytes: bytes.len() as i64, ref_count: 1, is_internal })
}

pub fn download_attachment(db: &Db, files: &dyn Files, key: &MasterKey, actor: &Actor, id: &Id) -> Result<Vec<u8>> {
    let (storage_key, hash, internal): (String, String, i64) = db
        .conn()
        .query_row("SELECT storage_key, content_hash, is_internal FROM attachment WHERE id=?1 AND deleted_at IS NULL", [id.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?
        .ok_or_else(|| AppError::not_found("附件不存在"))?;
    if internal != 0 && matches!(actor.role, RoleCode::Rep | RoleCode::Viewer) {
        return Err(AppError::denied("内部附件对 rep/viewer 不可见"));
    }
    let encrypted = files.read_blob(&storage_key)?;
    crypto::decrypt_attachment(key, &encrypted, &hash)
}
