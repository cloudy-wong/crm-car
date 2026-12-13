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

pub fn define_custom_field(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    input: NewCustomField,
) -> Result<CustomFieldDef> {
    if !["account", "contact", "opportunity", "contract", "activity"]
        .contains(&input.entity_type.as_str())
    {
        return Err(AppError::validation("entity_type 非法"));
    }
    let re = regex::Regex::new(r"^[a-z][a-z0-9_]{1,39}$").expect("field_key regex");
    if !re.is_match(&input.field_key) {
        return Err(AppError::validation(
            "field_key 必须匹配 ^[a-z][a-z0-9_]{1,39}$",
        ));
    }
    if input.data_type == CustomDataType::Enum
        && input.enum_options.as_deref().unwrap_or(&[]).is_empty()
    {
        return Err(AppError::validation("enum 类型必须提供 enum_options"));
    }
    let count = get_i64(
        db.conn(),
        "SELECT COUNT(*) FROM custom_field_def WHERE entity_type=?1 AND deleted_at IS NULL",
        &[&input.entity_type],
    )?;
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
    let visible = input
        .visible_roles
        .clone()
        .unwrap_or_else(|| vec!["admin".into()]);
    let editable = input
        .editable_roles
        .clone()
        .unwrap_or_else(|| vec!["admin".into()]);
    write(
        db,
        WriteCtx::new(
            actor,
            "M8",
            AuditAction::Create,
            "custom_field_def",
            id.as_str(),
        )
        .at(now)
        .changes(changes_json(vec![
            ("field_key", Value::Null, json!(input.field_key)),
            ("data_type", Value::Null, json!(input.data_type.as_str())),
        ])),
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
        enum_options: row
            .get::<_, Option<String>>(5)?
            .map(|s| serde_json::from_str(&s).unwrap_or_default()),
        required: row.get::<_, i64>(6)? != 0,
        default_value: row.get(7)?,
        max_len: row.get(8)?,
        min_value_cents: row.get(9)?,
        max_value_cents: row.get(10)?,
        visible_roles: row
            .get::<_, String>(11)?
            .parse::<Value>()
            .map(|v| serde_json::from_value(v).unwrap_or_default())
            .unwrap_or_default(),
        editable_roles: row
            .get::<_, String>(12)?
            .parse::<Value>()
            .map(|v| serde_json::from_value(v).unwrap_or_default())
            .unwrap_or_default(),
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

/// 删除自定义字段（软删）并把引用它的保存视图置 invalid（BR-12）。
pub fn delete_custom_field(db: &mut Db, actor: &Actor, now: &str, id: &Id) -> Result<()> {
    let def = get_custom_field(db.conn(), id)?;
    write(
        db,
        WriteCtx::new(
            actor,
            "M8",
            AuditAction::Delete,
            "custom_field_def",
            id.as_str(),
        )
        .at(now)
        .changes(changes_json(vec![("deleted_at", Value::Null, json!(now))])),
        'D',
        None,
        |tx| {
            tx.execute(
                "UPDATE custom_field_def SET deleted_at=?2, updated_at=?2, updated_by=?3, row_version=row_version+1 WHERE id=?1 AND deleted_at IS NULL",
                params![id.as_str(), now, actor.user_id.as_str()],
            )?;
            tx.execute(
                "UPDATE custom_field_value SET deleted_at=?2, updated_at=?2, updated_by=?3 WHERE field_def_id=?1 AND deleted_at IS NULL",
                params![id.as_str(), now, actor.user_id.as_str()],
            )?;
            // E18 允许改 filter/sort/columns 并记审计：引用字段删除后置 invalid。
            tx.execute(
                "UPDATE saved_view SET is_invalid=1, updated_at=?2, updated_by=?3 WHERE is_invalid=0 AND (filter_json LIKE ?4 OR columns_json LIKE ?4)",
                params![id.as_str(), now, actor.user_id.as_str(), format!("%{}%", def.field_key)],
            )?;
            Ok(())
        },
    )
}

pub fn set_custom_value(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    field_def_id: &Id,
    entity_id: &Id,
    raw: Value,
) -> Result<Value> {
    let def = get_custom_field(db.conn(), field_def_id)?;
    if !def.editable_roles.iter().any(|r| r == actor.role.as_str()) && !actor.is_admin() {
        return Err(AppError::denied("当前角色不可编辑该自定义字段"));
    }
    let value = rules::validate_custom_value(&def, &raw)?;
    match (&def.data_type, &value) {
        (CustomDataType::RefUser, rules::CustomValue::Text(uid)) => {
            let exists = get_i64(
                db.conn(),
                "SELECT COUNT(*) FROM user WHERE id=?1 AND status='active'",
                &[uid],
            )?;
            if exists == 0 {
                return Err(AppError::not_found(format!(
                    "引用的用户不存在或非 active：{uid}"
                )));
            }
        }
        (CustomDataType::RefAccount, rules::CustomValue::Text(aid)) => {
            let exists = get_i64(
                db.conn(),
                "SELECT COUNT(*) FROM account WHERE id=?1 AND deleted_at IS NULL",
                &[aid],
            )?;
            if exists == 0 {
                return Err(AppError::not_found(format!("引用的客户不存在：{aid}")));
            }
        }
        (
            CustomDataType::Number | CustomDataType::Decimal | CustomDataType::Percent,
            rules::CustomValue::Num(n),
        ) => {
            if let Some(min) = def.min_value_cents {
                if *n < min {
                    return Err(AppError::validation(format!(
                        "自定义字段 {} 小于最小值",
                        def.field_key
                    )));
                }
            }
            if let Some(max) = def.max_value_cents {
                if *n > max {
                    return Err(AppError::validation(format!(
                        "自定义字段 {} 超过最大值",
                        def.field_key
                    )));
                }
            }
        }
        _ => {}
    }
    let column = rules::custom_value_column(&def, &value)?;
    let exists: Option<String> =
        db.conn().query_row("SELECT id FROM custom_field_value WHERE field_def_id=?1 AND entity_id=?2 AND deleted_at IS NULL", params![field_def_id.as_str(), entity_id.as_str()], |r| r.get(0)).optional()?;
    let id = exists
        .as_deref()
        .and_then(|s| Id::from_str_checked(s).ok())
        .unwrap_or_else(Id::new);
    let (text, num, date, boolean): (Option<String>, Option<i64>, Option<String>, Option<i64>) =
        match &value {
            rules::CustomValue::Text(v) => (Some(v.clone()), None, None, None),
            rules::CustomValue::Num(v) => (None, Some(*v), None, None),
            rules::CustomValue::Date(v) => (None, None, Some(v.clone()), None),
            rules::CustomValue::Bool(v) => (None, None, None, Some(*v as i64)),
            rules::CustomValue::Empty => (None, None, None, None),
        };
    let _ = column;
    write(
        db,
        WriteCtx::new(
            actor,
            "M8",
            AuditAction::Update,
            "custom_field_value",
            id.as_str(),
        )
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
    let available = available_filter_fields(db.conn(), entity_type)?;
    let custom_filters = extract_custom_filters(db.conn(), entity_type, &filter)?;
    rules::validate_custom_filters(&custom_filters, &available)?;
    let columns = validate_view_columns(db.conn(), actor, entity_type, &columns)?;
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

fn extract_custom_filters(
    conn: &Connection,
    entity_type: &str,
    filter: &Value,
) -> Result<Vec<(bool, String)>> {
    let defs = list_custom_fields(conn, entity_type)?;
    let mut out = Vec::new();
    if let Some(arr) = filter.get("custom_fields").and_then(|v| v.as_array()) {
        for item in arr {
            let key = item.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let def = defs.iter().find(|d| d.field_key == key).ok_or_else(|| {
                AppError::validation(format!("自定义字段 {key} 不存在，视图无效"))
            })?;
            out.push((def.indexed, def.field_key.clone()));
        }
    }
    Ok(out)
}

fn available_filter_fields(conn: &Connection, entity_type: &str) -> Result<Vec<String>> {
    Ok(list_custom_fields(conn, entity_type)?
        .into_iter()
        .filter(|d| d.indexed)
        .map(|d| d.field_key)
        .collect())
}

fn can_view_custom(actor: &Actor, def: &CustomFieldDef) -> bool {
    def.visible_roles.is_empty()
        || def.visible_roles.iter().any(|r| r == actor.role.as_str())
        || actor.is_admin()
}

fn validate_view_columns(
    conn: &Connection,
    actor: &Actor,
    entity_type: &str,
    columns: &Value,
) -> Result<Value> {
    let allowed: Vec<&str> = match entity_type {
        "account" => vec![
            "name",
            "industry",
            "level",
            "status",
            "owner_id",
            "phone",
            "email",
            "tax_no",
            "updated_at",
            "internal_note",
        ],
        "opportunity" => vec![
            "code",
            "name",
            "stage",
            "amount_cents",
            "currency",
            "expected_close_date",
            "owner_id",
            "probability",
        ],
        "contract" => vec![
            "contract_no",
            "title",
            "amount_cents",
            "currency",
            "sign_date",
            "status",
            "account_id",
        ],
        _ => vec!["id"],
    };
    let defs = list_custom_fields(conn, entity_type)?;
    let mut out = Vec::new();
    if let Some(arr) = columns.as_array() {
        for col in arr {
            let name = col.as_str().unwrap_or("");
            if name == "internal_note"
                && !rules::can_view_field(actor, rules::Field::AccountInternalNote)
            {
                continue; // 无权列自动剔除（R-016/BR-12）
            }
            if name == "amount_cents"
                && entity_type == "opportunity"
                && !rules::can_view_field(actor, rules::Field::OpportunityAmount)
            {
                continue;
            }
            if name == "amount_cents"
                && entity_type == "contract"
                && !rules::can_view_field(actor, rules::Field::ContractAmount)
            {
                continue;
            }
            let custom = defs.iter().find(|d| d.field_key == name);
            if allowed.iter().any(|c| *c == name)
                || custom
                    .as_ref()
                    .map(|d| can_view_custom(actor, d))
                    .unwrap_or(false)
            {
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

pub fn list_saved_views(conn: &Connection, actor: &Actor) -> Result<Vec<SavedView>> {
    let mut stmt = conn.prepare(
        "SELECT v.id, v.name, v.entity_type, v.owner_id, v.scope, v.filter_json, v.sort_json, v.columns_json, v.is_invalid, u.team_id
         FROM saved_view v JOIN user u ON u.id=v.owner_id ORDER BY v.updated_at DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            SavedView {
                id: id_from_str(&row.get::<_, String>(0)?).map_err(to_sql_err)?,
                name: row.get(1)?,
                entity_type: row.get(2)?,
                owner_id: id_from_str(&row.get::<_, String>(3)?).map_err(to_sql_err)?,
                scope: ViewScope::parse(&row.get::<_, String>(4)?).map_err(to_sql_err)?,
                filter: serde_json::from_str(&row.get::<_, String>(5)?).unwrap_or(json!({})),
                sort: serde_json::from_str(&row.get::<_, String>(6)?).unwrap_or(json!({})),
                columns: serde_json::from_str(&row.get::<_, String>(7)?).unwrap_or(json!([])),
                is_invalid: row.get::<_, i64>(8)? != 0,
            },
            row.get::<_, String>(9)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (view, owner_team) = row?;
        if visible_view(conn, actor, &view, &owner_team)? {
            out.push(view);
        }
    }
    Ok(out)
}

fn visible_view(
    conn: &Connection,
    actor: &Actor,
    view: &SavedView,
    owner_team_id: &str,
) -> Result<bool> {
    match view.scope {
        ViewScope::Private => Ok(view.owner_id == actor.user_id),
        ViewScope::Team => {
            let path = team_path(conn, &Id::from_str_checked(owner_team_id)?)?;
            Ok(path == actor.team_path
                || (actor.scope == Scope::TeamTree && path.starts_with(&actor.team_path)))
        }
        ViewScope::All => Ok(true),
    }
}

pub fn get_visible_saved_view(conn: &Connection, actor: &Actor, id: &Id) -> Result<SavedView> {
    let view = get_saved_view(conn, id)?;
    let owner_team: String = conn
        .query_row(
            "SELECT team_id FROM user WHERE id=?1",
            [view.owner_id.as_str()],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("视图所有者不存在"))?;
    if visible_view(conn, actor, &view, &owner_team)? {
        Ok(view)
    } else {
        Err(AppError::denied("无权访问该保存视图"))
    }
}

pub fn update_saved_view(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    id: &Id,
    filter: Option<Value>,
    sort: Option<Value>,
    columns: Option<Value>,
) -> Result<SavedView> {
    let view = get_saved_view(db.conn(), id)?;
    if view.owner_id != actor.user_id && !actor.is_admin() {
        return Err(AppError::denied("只能修改自己的视图"));
    }
    let filter = filter.unwrap_or(view.filter.clone());
    let available = available_filter_fields(db.conn(), &view.entity_type)?;
    let custom_filters = extract_custom_filters(db.conn(), &view.entity_type, &filter)?;
    rules::validate_custom_filters(&custom_filters, &available)?;
    let columns = columns
        .map(|c| validate_view_columns(db.conn(), actor, &view.entity_type, &c))
        .transpose()?
        .unwrap_or(view.columns.clone());
    write(
        db,
        WriteCtx::new(actor, "M5", AuditAction::Update, "saved_view", id.as_str())
            .at(now)
            .changes(changes_json(vec![(
                "filter",
                view.filter.clone(),
                filter.clone(),
            )])),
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

pub fn run_batch(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    ids: &[Id],
    action: BatchAction,
) -> Result<BatchOutcome> {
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
        return Err(AppError::denied("批次包含数据范围外记录，整批拒绝")
            .with_details(json!({"forbidden_ids": forbidden})));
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
            BatchAction::ChangeOwner { target_user } => {
                transfer_account(db, actor, now, id, target_user, false)
                    .map(|_| "owner 已更新".to_string())
            }
            BatchAction::AddTag { tag_id } => add_tag_link(db, actor, now, tag_id, "account", id)
                .map(|_| "标签已添加".to_string()),
            BatchAction::ChangeStatus { to, reason } => {
                let status = AccountStatus::parse(to)?;
                transition_account(db, actor, now, id, status, reason.clone())
                    .map(|_| "状态已更新".to_string())
            }
            BatchAction::SoftDelete => {
                let open = get_i64(db.conn(), "SELECT COUNT(*) FROM opportunity WHERE account_id=?1 AND stage NOT IN ('W','L') AND deleted_at IS NULL", [id.as_str()])?;
                if open > 0 {
                    Err(AppError::validation(format!(
                        "被 {open} 个未终结商机引用，跳过软删"
                    )))
                } else {
                    delete_account(db, actor, now, id).map(|_| "已软删".to_string())
                }
            }
        };
        match outcome {
            Ok(msg) => results.push(BatchRowResult {
                id: id.as_str().to_string(),
                ok: true,
                message: msg,
            }),
            Err(e) => {
                failed += 1;
                results.push(BatchRowResult {
                    id: id.as_str().to_string(),
                    ok: false,
                    message: e.message,
                });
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
    Ok(BatchOutcome {
        sync,
        job_id: job_id.map(|j| j.as_str().to_string()),
        processed: ids.len(),
        failed,
        results,
    })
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

pub fn add_tag_link(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    tag_id: &Id,
    entity_type: &str,
    entity_id: &Id,
) -> Result<()> {
    let tag_exists = get_i64(
        db.conn(),
        "SELECT COUNT(*) FROM tag WHERE id=?1 AND deleted_at IS NULL",
        [tag_id.as_str()],
    )?;
    if tag_exists == 0 {
        return Err(AppError::not_found("标签不存在"));
    }
    let id = Id::new();
    write(
        db,
        WriteCtx::new(actor, "M5", AuditAction::Update, "tag_link", id.as_str())
            .at(now)
            .changes(changes_json(vec![(
                "tag_id",
                json!(null),
                json!(tag_id.as_str()),
            )])),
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

pub const ATTACHMENT_MAX_BYTES: usize = 200 * 1024 * 1024;

// S9.B2：E15 引用计数/墓碑只能经 store 写入（R-002 静态检查：跨模块禁 raw UPDATE）。
pub fn attachment_incref(conn: &Connection, id: &str, now: &str, by: &str) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE attachment SET ref_count=ref_count+1, updated_at=?2, updated_by=?3
         WHERE id=?1 AND deleted_at IS NULL",
        params![id, now, by],
    )?)
}

/// 减引用并返回剩余 live ref 数；计数异常返回 conflict（调用方事务回滚）。
pub fn attachment_decref(conn: &Connection, id: &str, now: &str, by: &str) -> Result<i64> {
    let changed = conn.execute(
        "UPDATE attachment SET ref_count=ref_count-1, updated_at=?2, updated_by=?3
         WHERE id=?1 AND ref_count>0",
        params![id, now, by],
    )?;
    if changed != 1 {
        return Err(AppError::conflict("附件引用计数异常"));
    }
    Ok(
        conn.query_row("SELECT ref_count FROM attachment WHERE id=?1", [id], |r| {
            r.get(0)
        })?,
    )
}

/// 最后一条 live ref 删除后墓碑 E15（内容元数据保留、审计不删）。
pub fn attachment_tombstone_if_zero(
    conn: &Connection,
    id: &str,
    now: &str,
    by: &str,
) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE attachment SET deleted_at=?2, updated_at=?2, updated_by=?3
         WHERE id=?1 AND deleted_at IS NULL AND ref_count<=0",
        params![id, now, by],
    )?)
}

pub fn check_attachment_size(size: usize) -> Result<()> {
    if size > ATTACHMENT_MAX_BYTES {
        return Err(AppError::validation("附件单文件上限 200 MB"));
    }
    Ok(())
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
    check_attachment_size(bytes.len())?;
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
        db.conn().execute(
            "UPDATE attachment SET ref_count=ref_count+1, updated_at=?2, updated_by=?3 WHERE id=?1",
            params![id, now, actor.user_id.as_str()],
        )?;
        return Ok(AttachmentMeta {
            id: Id::from_str_checked(&id)?,
            content_hash: hash,
            storage_key,
            storage_kind: "local_blob".into(),
            size_bytes: size,
            ref_count: refs + 1,
            is_internal,
        });
    }
    let encrypted = crypto::encrypt_attachment(key, bytes, &hash)?;
    files.put_blob_at(&storage_key, &encrypted)?;
    let id = Id::new();
    db.conn().execute(
        "INSERT INTO attachment (id, entity_type, entity_id, file_name, mime, size_bytes, content_hash, storage_key, storage_kind, is_internal, ref_count, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'local_blob',?9,1,?10,?11,?10,?11,1,?12)",
        params![id.as_str(), entity_type, entity_id.as_str(), file_name, mime, bytes.len() as i64, hash, storage_key, is_internal as i64, now, actor.user_id.as_str(), actor.device_id],
    )?;
    db.conn().execute(
        "UPDATE storage_usage SET bytes=bytes+?1 WHERE key='blob_total'",
        [bytes.len() as i64],
    )?;
    Ok(AttachmentMeta {
        id,
        content_hash: hash,
        storage_key,
        storage_kind: "local_blob".into(),
        size_bytes: bytes.len() as i64,
        ref_count: 1,
        is_internal,
    })
}

pub fn download_attachment(
    db: &Db,
    files: &dyn Files,
    key: &MasterKey,
    actor: &Actor,
    id: &Id,
) -> Result<Vec<u8>> {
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

/// 按实体列出附件元数据；内部附件对 rep/viewer 不返回（BR-14/§5.3）。
pub fn list_attachments(
    conn: &Connection,
    actor: &Actor,
    entity_type: &str,
    entity_id: &Id,
) -> Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, file_name, mime, size_bytes, content_hash, storage_key, storage_kind, is_internal, created_at
         FROM attachment WHERE entity_type=?1 AND entity_id=?2 AND deleted_at IS NULL ORDER BY created_at",
    )?;
    let rows = stmt.query_map(params![entity_type, entity_id.as_str()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, i64>(7)?,
            r.get::<_, String>(8)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, file_name, mime, size, hash, storage_key, storage_kind, internal, created_at) =
            row?;
        if internal != 0 && !rules::can_view_field(actor, rules::Field::InternalAttachment) {
            continue;
        }
        out.push(json!({
            "id": id, "file_name": file_name, "mime": mime, "size_bytes": size,
            "content_hash": hash, "storage_key": storage_key, "storage_kind": storage_kind,
            "is_internal": internal != 0, "created_at": created_at,
        }));
    }
    Ok(out)
}

/// BR-14：软删 7 天且引用计数为 0 才物理删除 blob 与记录。返回清理条数。
pub fn purge_attachments(
    db: &mut Db,
    files: &dyn Files,
    now: &str,
    keep_days: i64,
) -> Result<usize> {
    let cutoff = add_days(now, -keep_days)?;
    let mut stmt = db
        .conn()
        .prepare("SELECT id, storage_key, size_bytes FROM attachment WHERE deleted_at IS NOT NULL AND deleted_at<=?1 AND ref_count<=0")?;
    let rows = stmt
        .query_map([cutoff.as_str()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut purged = 0usize;
    for (id, storage_key, size) in rows {
        files.remove_blob(&storage_key)?;
        db.conn()
            .execute("DELETE FROM attachment WHERE id=?1", [id.as_str()])?;
        db.conn().execute(
            "UPDATE storage_usage SET bytes=MAX(0, bytes-?1) WHERE key='blob_total'",
            [size],
        )?;
        purged += 1;
    }
    Ok(purged)
}

/// 返回某实体对当前角色可见的自定义字段值（扁平 key → value），供列表与详情展示。
pub fn custom_values_for(
    conn: &Connection,
    actor: &Actor,
    entity_type: &str,
    entity_id: &Id,
) -> Result<Map<String, Value>> {
    let mut stmt = conn.prepare(
        "SELECT d.field_key, d.data_type, d.visible_roles, v.value_text, v.value_num, v.value_date, v.value_bool
         FROM custom_field_value v JOIN custom_field_def d ON d.id=v.field_def_id
         WHERE v.entity_type=?1 AND v.entity_id=?2 AND v.deleted_at IS NULL AND d.deleted_at IS NULL
         ORDER BY d.sort_order, d.field_key",
    )?;
    let rows = stmt.query_map(params![entity_type, entity_id.as_str()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<i64>>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<i64>>(6)?,
        ))
    })?;
    let mut out = Map::new();
    for row in rows {
        let (key, data_type, roles_json, text, num, date, boolean) = row?;
        let roles: Vec<String> = serde_json::from_str(&roles_json).unwrap_or_default();
        if !roles.is_empty() && !roles.iter().any(|r| r == actor.role.as_str()) && !actor.is_admin()
        {
            continue;
        }
        let value = match CustomDataType::parse(&data_type)? {
            CustomDataType::Bool => boolean.map(|v| json!(v != 0)).unwrap_or(Value::Null),
            CustomDataType::Number => num.map(|v| json!(v)).unwrap_or(Value::Null),
            CustomDataType::Decimal | CustomDataType::Percent => {
                num.map(|v| json!(v as f64 / 100.0)).unwrap_or(Value::Null)
            }
            CustomDataType::Date | CustomDataType::Datetime => {
                date.map(|v| json!(v)).unwrap_or(Value::Null)
            }
            _ => text.map(|v| json!(v)).unwrap_or(Value::Null),
        };
        out.insert(key, value);
    }
    Ok(out)
}
