//! 导入：BR-08 三段（映射 → 预检 → 5000 行/块提交）、BR-09 错误回流。

use crate::foundation::{sha256_hex, AppError, Id, Result};
use crate::models::*;
use crate::rules;
use crate::store::{write, AuditResult, Db, WriteCtx};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct ImportPreview {
    pub batch_id: Id,
    pub total_rows: usize,
    pub ok_rows: usize,
    pub error_rows: usize,
    pub errors: Vec<Value>,
    pub reused_mapping: bool,
    pub aborted: bool,
    pub message: String,
}

fn parse_mapping(mapping: &Value) -> Result<Vec<(String, String)>> {
    let obj = mapping
        .get("columns")
        .and_then(|v| v.as_object())
        .or_else(|| mapping.as_object())
        .ok_or_else(|| AppError::validation("mapping_json 必须是 {字段: 列名} 或 {columns: {字段: 列名}}"))?;
    let mut out = Vec::new();
    for (field, header) in obj {
        if let Some(h) = header.as_str() {
            out.push((field.clone(), h.to_string()));
        }
    }
    if !out.iter().any(|(f, _)| f == "name" || f == "title" || f == "contract_no") {
        return Err(AppError::validation("导入映射至少需要 name 字段"));
    }
    Ok(out)
}

fn read_rows(csv_bytes: &[u8], mapping: &[(String, String)]) -> Result<Vec<Vec<(String, String)>>> {
    let mut reader = csv::ReaderBuilder::new().has_headers(true).flexible(true).from_reader(csv_bytes);
    let headers = reader.headers().map_err(|e| AppError::validation(format!("CSV 表头解析失败：{e}")))?.clone();
    let mut index = std::collections::HashMap::new();
    for (i, h) in headers.iter().enumerate() {
        index.insert(h.trim().to_string(), i);
    }
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|e| AppError::validation(format!("CSV 行解析失败：{e}")))?;
        let mut row = Vec::new();
        for (field, header) in mapping {
            let idx = index.get(header.trim()).copied();
            let value = idx.and_then(|i| record.get(i)).unwrap_or("").trim().to_string();
            row.push((field.clone(), value));
        }
        rows.push(row);
    }
    Ok(rows)
}

fn validate_row(row: &[(String, String)]) -> Vec<(ImportErrorCode, String, String)> {
    let mut errors = Vec::new();
    let get = |name: &str| row.iter().find(|(f, _)| f == name).map(|(_, v)| v.as_str()).unwrap_or("");
    if get("name").trim().is_empty() {
        errors.push((ImportErrorCode::Required, "name 不能为空".into(), "填写客户名称".into()));
    } else if get("name").chars().count() < 2 {
        errors.push((ImportErrorCode::Rule, "name 至少 2 个字符".into(), "补全客户名称".into()));
    }
    if let Some(tax) = row.iter().find(|(f, _)| f == "tax_no").map(|(_, v)| v.as_str()) {
        if !tax.is_empty() {
            let ok = (15..=20).contains(&tax.chars().count()) && tax.chars().all(|c| c.is_ascii_alphanumeric());
            if !ok {
                errors.push((ImportErrorCode::Rule, "tax_no 必须 15–20 位字母数字".into(), "核对统一社会信用代码".into()));
            }
        }
    }
    if let Some(email) = row.iter().find(|(f, _)| f == "email").map(|(_, v)| v.as_str()) {
        if !email.is_empty() && (!email.contains('@') || !email.contains('.')) {
            errors.push((ImportErrorCode::Type, format!("email 格式错误：{email}"), "修正邮箱".into()));
        }
    }
    errors
}

fn existing_batch_mapping(conn: &rusqlite::Connection, file_hash: &str, now: &str) -> Result<Option<String>> {
    let cutoff = crate::store::add_days(now, -1)?;
    conn.query_row(
        "SELECT mapping_json FROM import_batch WHERE file_hash=?1 AND created_at>?2 ORDER BY created_at DESC LIMIT 1",
        params![file_hash, cutoff],
        |r| r.get(0),
    )
    .optional()
    .map_err(AppError::from)
}

pub fn preview_import(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    file_name: &str,
    file_hash: &str,
    entity_type: &str,
    csv_bytes: &[u8],
    mapping_json: &Value,
    dup_strategy: DupStrategy,
) -> Result<ImportPreview> {
    let mapping = parse_mapping(mapping_json)?;
    let reused = existing_batch_mapping(db.conn(), file_hash, now)?.is_some();
    let rows = read_rows(csv_bytes, &mapping)?;
    if rows.len() > 50_000 {
        return Err(AppError::validation("单文件最多 5 万行"));
    }
    let batch_id = Id::new();
    let mut errors: Vec<Value> = Vec::new();
    let mut ok = 0usize;
    for (idx, row) in rows.iter().enumerate() {
        let row_errors = validate_row(row);
        if row_errors.is_empty() {
            ok += 1;
        } else {
            for (code, message, suggestion) in row_errors {
                let raw: serde_json::Map<String, Value> = row.iter().cloned().map(|(k, v)| (k, json!(v))).collect();
                db.conn().execute(
                    "INSERT INTO import_row_error (id, batch_id, row_no, raw_json, error_code, message, suggestion, resolution, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,'pending',?8,?9,?8,?9,1,?10)",
                    params![Id::new().as_str(), batch_id.as_str(), (idx + 2) as i64, serde_json::to_string(&raw)?, code.as_str(), message, suggestion, now, actor.user_id.as_str(), actor.device_id],
                )?;
                errors.push(json!({"row": idx + 2, "error_code": code.as_str(), "message": message, "suggestion": suggestion}));
            }
        }
    }
    let error_rows = rows.len() - ok;
    let aborted = rows.len() > 0 && error_rows * 2 > rows.len();
    let status = if aborted { ImportStatus::Failed } else { ImportStatus::Pending };
    db.conn().execute(
        "INSERT INTO import_batch (id, file_name, file_hash, entity_type, mapping_json, dup_strategy, total_rows, ok_rows, error_rows, status, dry_run, operator_id, started_at, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,1,?11,?12,?12,?13,?12,?13,1,?14)",
        params![
            batch_id.as_str(), file_name, file_hash, entity_type, serde_json::to_string(mapping_json)?, dup_strategy.as_str(),
            rows.len() as i64, ok as i64, error_rows as i64, status.as_str(), actor.user_id.as_str(), now, actor.user_id.as_str(), actor.device_id
        ],
    )?;
    crate::store::audit_event(db.conn_mut(), actor, AuditAction::Import, Some("import_batch"), Some(batch_id.as_str()), json!({"dry_run": true, "rows": rows.len(), "errors": error_rows}), AuditResult::Success, Some("import preview"))?;
    Ok(ImportPreview {
        batch_id,
        total_rows: rows.len(),
        ok_rows: ok,
        error_rows,
        errors,
        reused_mapping: reused,
        aborted,
        message: if aborted {
            "错误行超过 50%，已中止且未写库；请检查映射".into()
        } else {
            "预检完成，未写业务表".into()
        },
    })
}

/// 提交：按 5000 行/块单事务写入；任一块失败整批 rolled_back。
pub fn commit_import(db: &mut Db, actor: &Actor, now: &str, batch_id: &Id, csv_bytes: &[u8]) -> Result<Value> {
    let (mapping_json, dup_strategy_raw, status): (String, String, String) = db
        .conn()
        .query_row("SELECT mapping_json, dup_strategy, status FROM import_batch WHERE id=?1", [batch_id.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?
        .ok_or_else(|| AppError::not_found("导入批次不存在"))?;
    let status = ImportStatus::parse(&status)?;
    if status == ImportStatus::Failed {
        return Err(AppError::validation("预检已中止（错误行 >50%），不能提交"));
    }
    if status == ImportStatus::Committed {
        return Err(AppError::validation("该批次已提交"));
    }
    let mapping: Value = serde_json::from_str(&mapping_json)?;
    let mapping = parse_mapping(&mapping)?;
    let dup_strategy = DupStrategy::parse(&dup_strategy_raw)?;
    let rows = read_rows(csv_bytes, &mapping)?;

    db.conn().execute("UPDATE import_batch SET status='running', started_at=?2, updated_at=?2, updated_by=?3 WHERE id=?1", params![batch_id.as_str(), now, actor.user_id.as_str()])?;

    let mut created = 0usize;
    let mut updated = 0usize;
    let mut skipped = 0usize;
    let chunk_size = 5000;
    for chunk in rows.chunks(chunk_size) {
        let tx = db.conn_mut().transaction()?;
        let mut ok = 0usize;
        let result: Result<()> = (|| {
            for row in chunk {
                let get = |name: &str| row.iter().find(|(f, _)| f == name).map(|(_, v)| v.clone()).unwrap_or_default();
                let name = get("name");
                let norm = rules::normalize_name(&name);
                let existing: Option<String> = tx
                    .query_row("SELECT id FROM account WHERE norm_name=?1 AND deleted_at IS NULL", [norm.as_str()], |r| r.get(0))
                    .optional()?;
                match (dup_strategy, existing) {
                    (DupStrategy::Skip, Some(_)) => {
                        skipped += 1;
                        ok += 1;
                    }
                    (DupStrategy::Update, Some(id)) => {
                        // 只覆盖映射中的字段；永不覆盖 owner_id/status/created_at。
                        tx.execute(
                            "UPDATE account SET phone=COALESCE(NULLIF(?2,''),phone), email=COALESCE(NULLIF(?3,''),email), domain=COALESCE(NULLIF(?4,''),domain), tax_no=COALESCE(NULLIF(?5,''),tax_no), updated_at=?6, updated_by=?7, row_version=row_version+1 WHERE id=?1",
                            params![id, get("phone"), get("email"), rules::normalize_domain(&get("domain")), rules::normalize_tax_no(&get("tax_no")), now, actor.user_id.as_str()],
                        )?;
                        updated += 1;
                        ok += 1;
                    }
                    (DupStrategy::Create, Some(_)) | (DupStrategy::Skip, None) | (DupStrategy::Update, None) | (DupStrategy::Create, None) => {
                        let account_id = Id::new();
                        let owner = actor.user_id.clone();
                        let team = crate::store::load_user(&tx, &owner)?.team_id;
                        tx.execute(
                            "INSERT INTO account (id, name, norm_name, short_name, domain, tax_no, industry, scale, province, city, phone, email, address, source, level, status, owner_id, team_id, depth, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                             VALUES (?1,?2,?3,NULL,NULLIF(?4,''),NULLIF(?5,''),'其他',NULL,NULL,NULL,NULLIF(?6,''),NULLIF(?7,''),NULL,'Excel导入','C','lead',?8,?9,1,?10,?11,?10,?11,1,?12)",
                            params![account_id.as_str(), name, norm, get("domain"), get("tax_no"), get("phone"), get("email"), owner.as_str(), team.as_str(), now, actor.user_id.as_str(), actor.device_id],
                        )?;
                        created += 1;
                        ok += 1;
                    }
                }
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                tx.commit()?;
            }
            Err(e) => {
                drop(tx);
                db.conn().execute("UPDATE import_batch SET status='rolled_back', finished_at=?2, updated_at=?2, ok_rows=?3, error_rows=?4 WHERE id=?1", params![batch_id.as_str(), now, ok as i64, (chunk.len() - ok) as i64])?;
                return Err(AppError::validation(format!("导入块写入失败，整批已回滚：{}", e.message)));
            }
        }
    }
    db.conn().execute(
        "UPDATE import_batch SET status='committed', finished_at=?2, updated_at=?2, ok_rows=?3, error_rows=?4 WHERE id=?1",
        params![batch_id.as_str(), now, (created + updated + skipped) as i64, 0i64],
    )?;
    crate::store::audit_event(db.conn_mut(), actor, AuditAction::Import, Some("import_batch"), Some(batch_id.as_str()), json!({"created": created, "updated": updated, "skipped": skipped}), AuditResult::Success, Some("import commit"))?;
    Ok(json!({"batch_id": batch_id.as_str(), "status": "committed", "created": created, "updated": updated, "skipped": skipped}))
}

/// BR-09：错误回流 CSV（原始行 + error_code + message + 建议值）。
pub fn errors_csv(db: &Db, batch_id: &Id) -> Result<Vec<u8>> {
    let mut stmt = db.conn().prepare("SELECT row_no, raw_json, error_code, message, suggestion FROM import_row_error WHERE batch_id=?1 ORDER BY row_no")?;
    let rows = stmt.query_map([batch_id.as_str()], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?))
    })?;
    let mut out = Vec::new();
    {
        let mut w = csv::Writer::from_writer(&mut out);
        w.write_record(["row_no", "raw_json", "error_code", "message", "suggestion"]).map_err(|e| AppError::internal(e.to_string()))?;
        for row in rows {
            let (no, raw, code, msg, sug) = row?;
            w.write_record([no.to_string(), raw, code, msg, sug.unwrap_or_default()]).map_err(|e| AppError::internal(e.to_string()))?;
        }
        w.flush().map_err(|e| AppError::internal(e.to_string()))?;
    }
    Ok(out)
}

pub fn import_file_hash(csv_bytes: &[u8]) -> String {
    sha256_hex(csv_bytes)
}
