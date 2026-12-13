use crate::error::{ApiError, ApiResult};
use crm_core::models::*;
use crm_core::rules;
use crm_core::store::{self, Db};
use rusqlite::params;
use serde_json::{json, Value};

/// BR-13 / R-008：viewer 不可导出；>5 万行要 admin 二次确认；服务层裁剪掩码。
pub fn check_export_guard(actor: &Actor, row_count: usize, confirmed: bool) -> ApiResult<()> {
    if !rules::role_can(actor.role, "M9", 'X') {
        return Err(ApiError::new(
            crm_core::ErrorCode::Denied,
            "当前角色不可导出",
        ));
    }
    if row_count > 50_000 {
        if !actor.is_admin() {
            return Err(ApiError::new(
                crm_core::ErrorCode::Denied,
                "超过 5 万行仅 admin 可导出",
            ));
        }
        if !confirmed {
            return Err(ApiError::new(
                crm_core::ErrorCode::Validation,
                "超过 5 万行需 admin 二次确认并写审计",
            ));
        }
    }
    Ok(())
}

fn filter_conditions(
    conn: &rusqlite::Connection,
    view: &SavedView,
) -> ApiResult<(String, Vec<rusqlite::types::Value>)> {
    let mut clauses = vec!["deleted_at IS NULL".to_string()];
    let mut values: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(conditions) = view.filter.get("conditions").and_then(|v| v.as_array()) {
        for cond in conditions {
            let field = cond.get("field").and_then(|v| v.as_str()).unwrap_or("");
            let op = cond.get("op").and_then(|v| v.as_str()).unwrap_or("eq");
            let value = cond.get("value").cloned().unwrap_or(Value::Null);
            let allowed = [
                "status", "level", "industry", "source", "owner_id", "name", "team_id",
            ];
            if !allowed.contains(&field) {
                continue;
            }
            match op {
                "eq" => {
                    clauses.push(format!("{field} = ?"));
                    values.push(sql_value(&value));
                }
                "contains" => {
                    clauses.push(format!("{field} LIKE ?"));
                    values.push(rusqlite::types::Value::Text(format!(
                        "%{}%",
                        value.as_str().unwrap_or("")
                    )));
                }
                _ => {
                    return Err(ApiError::new(
                        crm_core::ErrorCode::Validation,
                        format!("不支持的过滤 op：{op}"),
                    ))
                }
            }
        }
    }
    if let Some(custom) = view.filter.get("custom_fields").and_then(|v| v.as_array()) {
        for cond in custom {
            let key = cond.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let op = cond.get("op").and_then(|v| v.as_str()).unwrap_or("eq");
            let value = cond.get("value").cloned().unwrap_or(Value::Null);
            let (clause, mut bound_values) = custom_filter_clause(conn, key, op, &value)?;
            clauses.push(clause);
            values.append(&mut bound_values);
        }
    }
    Ok((clauses.join(" AND "), values))
}

fn custom_filter_clause(
    conn: &rusqlite::Connection,
    key: &str,
    op: &str,
    value: &Value,
) -> ApiResult<(String, Vec<rusqlite::types::Value>)> {
    let def = store::list_custom_fields(conn, "account")
        .map_err(ApiError::from)?
        .into_iter()
        .find(|d| d.field_key == key)
        .ok_or_else(|| {
            ApiError::new(
                crm_core::ErrorCode::Validation,
                format!("自定义字段 {key} 不存在"),
            )
        })?;
    let column = match def.data_type {
        CustomDataType::Text
        | CustomDataType::Multiline
        | CustomDataType::Enum
        | CustomDataType::Url
        | CustomDataType::RefUser
        | CustomDataType::RefAccount => "value_text",
        CustomDataType::Number | CustomDataType::Decimal | CustomDataType::Percent => "value_num",
        CustomDataType::Date | CustomDataType::Datetime => "value_date",
        CustomDataType::Bool => "value_bool",
    };
    let sql_op = match op {
        "eq" => "=",
        "contains" if column == "value_text" => "LIKE",
        "gte" => ">=",
        "lte" => "<=",
        other => {
            return Err(ApiError::new(
                crm_core::ErrorCode::Validation,
                format!("不支持的过滤 op：{other}"),
            ))
        }
    };
    let bound = if op == "contains" {
        rusqlite::types::Value::Text(format!("%{}%", value.as_str().unwrap_or("")))
    } else if column == "value_num" {
        let n = if let Some(i) = value.as_i64() {
            i
        } else if let Some(f) = value.as_f64() {
            (f * 100.0).round() as i64
        } else {
            value
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .map(|f| (f * 100.0).round() as i64)
                .unwrap_or(0)
        };
        rusqlite::types::Value::Integer(n)
    } else {
        sql_value(value)
    };
    Ok((
        format!(
            "EXISTS (SELECT 1 FROM custom_field_value v JOIN custom_field_def d ON d.id=v.field_def_id \
             WHERE v.entity_id=account.id AND v.entity_type='account' AND v.deleted_at IS NULL AND d.deleted_at IS NULL \
             AND d.field_key=? AND v.{column} {sql_op} ?)"
        ),
        vec![rusqlite::types::Value::Text(key.to_string()), bound],
    ))
}

fn sql_value(v: &Value) -> rusqlite::types::Value {
    match v {
        Value::Null => rusqlite::types::Value::Null,
        Value::Bool(b) => rusqlite::types::Value::Integer(*b as i64),
        Value::Number(n) => rusqlite::types::Value::Integer(n.as_i64().unwrap_or(0)),
        Value::String(s) => rusqlite::types::Value::Text(s.clone()),
        other => rusqlite::types::Value::Text(other.to_string()),
    }
}

struct ExportData {
    view: SavedView,
    header: Vec<String>,
    rows: Vec<Vec<String>>,
}

fn build_export_data(
    db: &mut Db,
    actor: &Actor,
    view_id: &crm_core::Id,
    confirmed: bool,
    include_attachments: bool,
) -> ApiResult<ExportData> {
    let view = store::get_saved_view(db.conn(), view_id)?;
    if view.is_invalid {
        return Err(ApiError::new(
            crm_core::ErrorCode::Validation,
            "视图已失效，请重建后再导出",
        ));
    }
    if view.entity_type != "account" {
        return Err(ApiError::new(
            crm_core::ErrorCode::Validation,
            "当前只支持客户视图导出",
        ));
    }
    if view.scope == ViewScope::Private && view.owner_id != actor.user_id {
        return Err(ApiError::new(
            crm_core::ErrorCode::Denied,
            "私有视图仅本人可导出",
        ));
    }
    if view.scope != ViewScope::Private
        && !matches!(
            actor.role,
            RoleCode::Admin | RoleCode::Director | RoleCode::Manager
        )
    {
        return Err(ApiError::new(
            crm_core::ErrorCode::Denied,
            "共享视图仅 manager 及以上可导出",
        ));
    }
    let (where_sql, values) = filter_conditions(db.conn(), &view)?;
    let count: i64 = {
        let sql = format!("SELECT COUNT(*) FROM account WHERE {where_sql}");
        let refs: Vec<&dyn rusqlite::ToSql> =
            values.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
        db.conn().query_row(&sql, refs.as_slice(), |r| r.get(0))?
    };
    check_export_guard(actor, count as usize, confirmed)?;

    let columns: Vec<String> = view
        .columns
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .filter(|v: &Vec<String>| !v.is_empty())
        .unwrap_or_else(|| vec!["name".into(), "status".into(), "owner_id".into()]);
    let mut header = columns.clone();
    if include_attachments {
        header.push("attachment_storage_keys".into());
    }

    let sql = format!("SELECT id FROM account WHERE {where_sql} ORDER BY updated_at DESC");
    let refs: Vec<&dyn rusqlite::ToSql> =
        values.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
    let account_ids: Vec<String> = {
        let mut stmt = db.conn().prepare(&sql)?;
        let mut rows = stmt.query(refs.as_slice())?;
        let mut ids = Vec::new();
        while let Some(row) = rows.next()? {
            ids.push(row.get::<_, String>(0)?);
        }
        ids
    };
    let mut out_rows: Vec<Vec<String>> = Vec::new();
    for account_id in account_ids {
        let account = store::get_account(db.conn(), &crm_core::Id::from_str_checked(&account_id)?)?;
        let path = store::team_path(db.conn(), &account.team_id).unwrap_or_else(|_| "/".into());
        let masked = rules::mask_entity_json(
            "account",
            serde_json::to_value(&account).unwrap_or(json!({})),
            actor,
            &account.owner_id,
            &path,
        );
        let custom =
            store::custom_values_for(db.conn(), actor, "account", &account.id).unwrap_or_default();
        let mut record = Vec::new();
        for col in columns.iter() {
            if col == "primary_contact_mobile" {
                let mobile: Option<String> = db
                    .conn()
                    .query_row("SELECT mobile FROM contact WHERE account_id=?1 AND is_primary=1 AND deleted_at IS NULL", [account_id.as_str()], |r| r.get(0))
                    .ok();
                let masked_mobile = match mobile {
                    Some(m) if actor.role == RoleCode::Viewer => "********".to_string(),
                    Some(m) if actor.role == RoleCode::Rep && account.owner_id != actor.user_id => {
                        rules::mask_tail4(&m)
                    }
                    Some(m) => m,
                    None => String::new(),
                };
                record.push(masked_mobile);
                continue;
            }
            let value = custom
                .get(col)
                .cloned()
                .or_else(|| masked.get(col).cloned())
                .unwrap_or(Value::Null);
            record.push(match value {
                Value::Null => String::new(),
                Value::String(s) => s,
                other => other.to_string(),
            });
        }
        if include_attachments {
            let mut stmt2 = db.conn().prepare("SELECT storage_key FROM attachment WHERE entity_type='account' AND entity_id=?1 AND deleted_at IS NULL ORDER BY created_at")?;
            let keys: Vec<String> = stmt2
                .query_map([account_id.as_str()], |r| r.get(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            record.push(keys.join(";"));
        }
        out_rows.push(record);
    }
    Ok(ExportData {
        view,
        header,
        rows: out_rows,
    })
}

fn audit_export(
    db: &mut Db,
    actor: &Actor,
    data: &ExportData,
    include_attachments: bool,
    reason: &str,
) -> ApiResult<()> {
    let keep = if include_attachments {
        data.header.len().saturating_sub(1)
    } else {
        data.header.len()
    };
    let columns = data.header.iter().take(keep).cloned().collect::<Vec<_>>();
    store::audit_event(
        db.conn_mut(),
        actor,
        AuditAction::Export,
        Some("account"),
        None,
        json!({"view_id": data.view.id.as_str(), "rows": data.rows.len(), "columns": columns, "include_attachments": include_attachments}),
        AuditResult::Success,
        Some(reason),
    )
    .map_err(ApiError::from)
}

pub fn export_accounts_csv(
    db: &mut Db,
    actor: &Actor,
    view_id: &crm_core::Id,
    confirmed: bool,
    include_attachments: bool,
) -> ApiResult<String> {
    let data = build_export_data(db, actor, view_id, confirmed, include_attachments)?;
    let mut buf: Vec<u8> = Vec::new();
    buf.extend_from_slice("\u{feff}".as_bytes());
    {
        let mut writer = csv::Writer::from_writer(&mut buf);
        writer
            .write_record(&data.header)
            .map_err(|e| ApiError::new(crm_core::ErrorCode::Internal, e.to_string()))?;
        for record in &data.rows {
            writer
                .write_record(record)
                .map_err(|e| ApiError::new(crm_core::ErrorCode::Internal, e.to_string()))?;
        }
        writer
            .flush()
            .map_err(|e| ApiError::new(crm_core::ErrorCode::Internal, e.to_string()))?;
    }
    audit_export(db, actor, &data, include_attachments, "export accounts csv")?;
    String::from_utf8(buf).map_err(|e| ApiError::new(crm_core::ErrorCode::Internal, e.to_string()))
}

/// BR-13：XLSX 导出沿用同一视图列/过滤/服务层掩码与审计。
pub fn export_accounts_xlsx(
    db: &mut Db,
    actor: &Actor,
    view_id: &crm_core::Id,
    confirmed: bool,
    include_attachments: bool,
) -> ApiResult<Vec<u8>> {
    let data = build_export_data(db, actor, view_id, confirmed, include_attachments)?;
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let sheet = workbook.add_worksheet();
    for (col, title) in data.header.iter().enumerate() {
        sheet.write_string(0, col as u16, title).map_err(|e| {
            ApiError::new(
                crm_core::ErrorCode::Internal,
                format!("XLSX 表头写入失败：{e}"),
            )
        })?;
    }
    for (row_idx, row) in data.rows.iter().enumerate() {
        for (col, value) in row.iter().enumerate() {
            sheet
                .write_string((row_idx + 1) as u32, col as u16, value)
                .map_err(|e| {
                    ApiError::new(
                        crm_core::ErrorCode::Internal,
                        format!("XLSX 单元格写入失败：{e}"),
                    )
                })?;
        }
    }
    let buf = workbook
        .save_to_buffer()
        .map_err(|e| ApiError::new(crm_core::ErrorCode::Internal, format!("XLSX 生成失败：{e}")))?;
    audit_export(
        db,
        actor,
        &data,
        include_attachments,
        "export accounts xlsx",
    )?;
    Ok(buf)
}
