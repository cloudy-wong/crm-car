//! 导入：BR-08 三段（映射 → 预检 → 5000 行/块提交）、BR-09 错误回流。

use crate::foundation::{sha256_hex, AppError, Id, Result};
use crate::models::*;
use crate::rules;
use crate::store::{AuditResult, Db};
use calamine::{Data, Reader, Xlsx};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::io::Cursor;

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
        .ok_or_else(|| {
            AppError::validation("mapping_json 必须是 {字段: 列名} 或 {columns: {字段: 列名}}")
        })?;
    let mut out = Vec::new();
    for (field, header) in obj {
        if let Some(h) = header.as_str() {
            out.push((field.clone(), h.to_string()));
        }
    }
    if !out
        .iter()
        .any(|(f, _)| f == "name" || f == "title" || f == "contract_no")
    {
        return Err(AppError::validation("导入映射至少需要 name 字段"));
    }
    Ok(out)
}

/// BR-08/BR-13：按文件头识别 XLSX/CSV；XLSX 用 calamine 读第一个工作表，后续预检/分块/回滚完全共用。
fn read_rows(
    file_name: &str,
    bytes: &[u8],
    mapping: &[(String, String)],
) -> Result<Vec<Vec<(String, String)>>> {
    let lower = file_name.to_ascii_lowercase();
    if bytes.starts_with(b"PK\x03\x04") || lower.ends_with(".xlsx") || lower.ends_with(".xlsm") {
        read_rows_xlsx(bytes, mapping)
    } else {
        read_rows_csv(bytes, mapping)
    }
}

fn read_rows_csv(
    csv_bytes: &[u8],
    mapping: &[(String, String)],
) -> Result<Vec<Vec<(String, String)>>> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(csv_bytes);
    let headers = reader
        .headers()
        .map_err(|e| AppError::validation(format!("CSV 表头解析失败：{e}")))?
        .clone();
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
            let value = idx
                .and_then(|i| record.get(i))
                .unwrap_or("")
                .trim()
                .to_string();
            row.push((field.clone(), value));
        }
        rows.push(row);
    }
    Ok(rows)
}

fn read_rows_xlsx(
    bytes: &[u8],
    mapping: &[(String, String)],
) -> Result<Vec<Vec<(String, String)>>> {
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(bytes))
        .map_err(|e| AppError::validation(format!("XLSX 解析失败：{e}")))?;
    let sheet = workbook
        .sheet_names()
        .first()
        .cloned()
        .ok_or_else(|| AppError::validation("XLSX 没有工作表"))?;
    let range = workbook
        .worksheet_range(&sheet)
        .map_err(|e| AppError::validation(format!("XLSX 工作表读取失败：{e}")))?;
    let mut iter = range.rows();
    let headers = iter
        .next()
        .ok_or_else(|| AppError::validation("XLSX 缺少表头行"))?;
    let index: std::collections::HashMap<String, usize> = headers
        .iter()
        .enumerate()
        .map(|(i, cell)| (cell_text(cell), i))
        .collect();
    let mut rows = Vec::new();
    for record in iter {
        if record.iter().all(|cell| matches!(cell, Data::Empty)) {
            continue;
        }
        let mut row = Vec::new();
        for (field, header) in mapping {
            let value = index
                .get(header.trim())
                .and_then(|i| record.get(*i))
                .map(cell_text)
                .unwrap_or_default();
            row.push((field.clone(), value));
        }
        rows.push(row);
    }
    Ok(rows)
}

fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) if f.fract() == 0.0 => format!("{}", *f as i64),
        Data::Float(f) => f.to_string(),
        Data::Bool(b) => b.to_string(),
        other => other.to_string().trim().to_string(),
    }
}

fn validate_row(row: &[(String, String)]) -> Vec<(ImportErrorCode, String, String)> {
    let mut errors = Vec::new();
    let get = |name: &str| {
        row.iter()
            .find(|(f, _)| f == name)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    };
    if get("name").trim().is_empty() {
        errors.push((
            ImportErrorCode::Required,
            "name 不能为空".into(),
            "填写客户名称".into(),
        ));
    } else if get("name").chars().count() < 2 {
        errors.push((
            ImportErrorCode::Rule,
            "name 至少 2 个字符".into(),
            "补全客户名称".into(),
        ));
    }
    if let Some(tax) = row
        .iter()
        .find(|(f, _)| f == "tax_no")
        .map(|(_, v)| v.as_str())
    {
        if !tax.is_empty() {
            let ok = (15..=20).contains(&tax.chars().count())
                && tax.chars().all(|c| c.is_ascii_alphanumeric());
            if !ok {
                errors.push((
                    ImportErrorCode::Rule,
                    "tax_no 必须 15–20 位字母数字".into(),
                    "核对统一社会信用代码".into(),
                ));
            }
        }
    }
    if let Some(email) = row
        .iter()
        .find(|(f, _)| f == "email")
        .map(|(_, v)| v.as_str())
    {
        if !email.is_empty() && (!email.contains('@') || !email.contains('.')) {
            errors.push((
                ImportErrorCode::Type,
                format!("email 格式错误：{email}"),
                "修正邮箱".into(),
            ));
        }
    }
    errors
}

fn existing_batch_mapping(
    conn: &rusqlite::Connection,
    file_hash: &str,
    now: &str,
) -> Result<Option<String>> {
    let cutoff = crate::store::add_days(now, -1)?;
    conn.query_row(
        "SELECT mapping_json FROM import_batch WHERE file_hash=?1 AND created_at>?2 ORDER BY created_at DESC LIMIT 1",
        params![file_hash, cutoff],
        |r| r.get(0),
    )
    .optional()
    .map_err(AppError::from)
}

/// BR-01/BR-08：导入判重与新建同口径（norm_name / domain / tax_no / phone+相似度）。
fn find_duplicate_account(
    conn: &rusqlite::Connection,
    row: &[(String, String)],
) -> Result<Option<String>> {
    let get = |name: &str| {
        row.iter()
            .find(|(f, _)| f == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let input = rules::dedupe_input(
        &get("name"),
        Some(&get("domain")),
        Some(&get("tax_no")),
        Some(&get("phone")),
    );
    // 四类键分别走索引再合并：单条 OR 查询在 10 万客户上会退化为全表扫描。
    let mut candidates: Vec<(
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let lookups = [
        ("SELECT id, name, norm_name, domain, tax_no, phone FROM account WHERE deleted_at IS NULL AND status<>'merged' AND norm_name=?1 LIMIT 10", input.norm_name.clone()),
        ("SELECT id, name, norm_name, domain, tax_no, phone FROM account WHERE deleted_at IS NULL AND status<>'merged' AND domain IS NOT NULL AND domain<>'' AND domain=?1 LIMIT 10", input.domain.clone().unwrap_or_default()),
        ("SELECT id, name, norm_name, domain, tax_no, phone FROM account WHERE deleted_at IS NULL AND status<>'merged' AND tax_no IS NOT NULL AND tax_no<>'' AND tax_no=?1 LIMIT 10", input.tax_no.clone().unwrap_or_default()),
        ("SELECT id, name, norm_name, domain, tax_no, phone FROM account WHERE deleted_at IS NULL AND status<>'merged' AND phone IS NOT NULL AND phone<>'' AND phone=?1 LIMIT 10", input.phone.clone().unwrap_or_default()),
    ];
    for (sql, value) in lookups {
        if value.is_empty() {
            continue;
        }
        let mut stmt = conn.prepare_cached(sql)?;
        let rows = stmt.query_map(params![value], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })?;
        for row in rows {
            let row = row?;
            if seen.insert(row.0.clone()) {
                candidates.push(row);
            }
        }
    }
    for (id, name, norm, domain, tax, phone) in candidates {
        let hits = rules::dedupe_hit_keys(
            &input,
            &name,
            &norm,
            domain.as_deref(),
            tax.as_deref(),
            phone.as_deref(),
        );
        if !hits.is_empty() {
            return Ok(Some(id));
        }
    }
    Ok(None)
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
    let rows = read_rows(file_name, csv_bytes, &mapping)?;
    if rows.len() > 50_000 {
        return Err(AppError::validation("单文件最多 5 万行"));
    }
    let batch_id = Id::new();
    let mut errors: Vec<Value> = Vec::new();
    let mut ok = 0usize;
    // 先建 E20 批次，再写 E21 错误行（FK 要求）；计数在预检结束后回填。
    db.conn().execute(
        "INSERT INTO import_batch (id, file_name, file_hash, entity_type, mapping_json, dup_strategy, total_rows, ok_rows, error_rows, status, dry_run, operator_id, started_at, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
         VALUES (?1,?2,?3,?4,?5,?6,0,0,0,'pending',1,?7,?8,?8,?9,?8,?9,1,?10)",
        params![
            batch_id.as_str(), file_name, file_hash, entity_type, serde_json::to_string(mapping_json)?, dup_strategy.as_str(),
            actor.user_id.as_str(), now, actor.user_id.as_str(), actor.device_id
        ],
    )?;
    for (idx, row) in rows.iter().enumerate() {
        let row_errors = validate_row(row);
        if row_errors.is_empty() {
            ok += 1;
        } else {
            for (code, message, suggestion) in row_errors {
                let raw: serde_json::Map<String, Value> =
                    row.iter().cloned().map(|(k, v)| (k, json!(v))).collect();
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
    let status = if aborted {
        ImportStatus::Failed
    } else {
        ImportStatus::Pending
    };
    db.conn().execute(
        "UPDATE import_batch SET total_rows=?2, ok_rows=?3, error_rows=?4, status=?5, finished_at=?6, updated_at=?7, updated_by=?8 WHERE id=?1",
        params![
            batch_id.as_str(), rows.len() as i64, ok as i64, error_rows as i64, status.as_str(),
            if aborted { Some(now) } else { None }, now, actor.user_id.as_str()
        ],
    )?;
    crate::store::audit_event(
        db.conn_mut(),
        actor,
        AuditAction::Import,
        Some("import_batch"),
        Some(batch_id.as_str()),
        json!({"dry_run": true, "rows": rows.len(), "errors": error_rows}),
        AuditResult::Success,
        Some("import preview"),
    )?;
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
pub fn commit_import(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    batch_id: &Id,
    csv_bytes: &[u8],
) -> Result<Value> {
    let (mapping_json, dup_strategy_raw, status, file_name): (String, String, String, String) = db
        .conn()
        .query_row(
            "SELECT mapping_json, dup_strategy, status, file_name FROM import_batch WHERE id=?1",
            [batch_id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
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
    let rows = read_rows(&file_name, csv_bytes, &mapping)?;

    db.conn().execute("UPDATE import_batch SET status='running', started_at=?2, updated_at=?2, updated_by=?3 WHERE id=?1", params![batch_id.as_str(), now, actor.user_id.as_str()])?;

    let mut created = 0usize;
    let mut updated = 0usize;
    let mut skipped = 0usize;
    let chunk_size = 5000;
    // BR-08：5000 行/块单事务 + 任一块失败整批回滚。外层事务保证后块失败时前块也不落库。
    db.conn().execute_batch("BEGIN IMMEDIATE")?;
    let mut failure: Option<AppError> = None;
    for chunk in rows.chunks(chunk_size) {
        db.conn().execute_batch("SAVEPOINT import_block")?;
        let result: Result<()> = (|| {
            for row in chunk {
                let row_errors = validate_row(row);
                if !row_errors.is_empty() {
                    let (code, message, _) =
                        row_errors.into_iter().next().expect("at least one error");
                    return Err(AppError::validation(format!(
                        "导入块校验失败（{}：{}），整批已回滚",
                        code.as_str(),
                        message
                    )));
                }
                let get = |name: &str| {
                    row.iter()
                        .find(|(f, _)| f == name)
                        .map(|(_, v)| v.clone())
                        .unwrap_or_default()
                };
                let name = get("name");
                let norm = rules::normalize_name(&name);
                let existing = find_duplicate_account(db.conn(), row)?;
                match (dup_strategy, existing) {
                    (DupStrategy::Skip, Some(_)) => {
                        skipped += 1;
                    }
                    (DupStrategy::Update, Some(id)) => {
                        // 只覆盖映射中的字段；永不覆盖 owner_id/status/created_at。
                        db.conn().execute(
                            "UPDATE account SET
                               name=CASE WHEN ?2<>'' THEN ?2 ELSE name END,
                               norm_name=CASE WHEN ?2<>'' THEN ?3 ELSE norm_name END,
                               phone=CASE WHEN ?4<>'' THEN ?4 ELSE phone END,
                               email=CASE WHEN ?5<>'' THEN ?5 ELSE email END,
                               domain=CASE WHEN ?6<>'' THEN ?6 ELSE domain END,
                               tax_no=CASE WHEN ?7<>'' THEN ?7 ELSE tax_no END,
                               industry=CASE WHEN ?8<>'' THEN ?8 ELSE industry END,
                               updated_at=?9, updated_by=?10, row_version=row_version+1
                             WHERE id=?1",
                            params![
                                id,
                                name,
                                norm,
                                get("phone"),
                                get("email"),
                                rules::normalize_domain(&get("domain")),
                                rules::normalize_tax_no(&get("tax_no")),
                                get("industry"),
                                now,
                                actor.user_id.as_str()
                            ],
                        )?;
                        updated += 1;
                    }
                    _ => {
                        let account_id = Id::new();
                        let owner = actor.user_id.clone();
                        let team = crate::store::load_user(db.conn(), &owner)?.team_id;
                        let industry = match get("industry").as_str() {
                            "" => "其他".to_string(),
                            other => other.to_string(),
                        };
                        db.conn().execute(
                            "INSERT INTO account (id, name, norm_name, short_name, domain, tax_no, industry, scale, province, city, phone, email, address, source, level, status, owner_id, team_id, depth, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                             VALUES (?1,?2,?3,NULL,NULLIF(?4,''),NULLIF(?5,''),?6,NULL,NULL,NULL,NULLIF(?7,''),NULLIF(?8,''),NULL,'Excel导入','C','lead',?9,?10,1,?11,?12,?11,?12,1,?13)",
                            params![
                                account_id.as_str(),
                                name,
                                norm,
                                get("domain"),
                                get("tax_no"),
                                industry,
                                get("phone"),
                                get("email"),
                                owner.as_str(),
                                team.as_str(),
                                now,
                                actor.user_id.as_str(),
                                actor.device_id
                            ],
                        )?;
                        created += 1;
                    }
                }
            }
            Ok(())
        })();
        match result {
            Ok(()) => db.conn().execute_batch("RELEASE import_block")?,
            Err(e) => {
                db.conn().execute_batch("ROLLBACK TO import_block")?;
                db.conn().execute_batch("RELEASE import_block")?;
                failure = Some(e);
                break;
            }
        }
    }
    if let Some(e) = failure {
        db.conn().execute_batch("ROLLBACK")?;
        db.conn().execute(
            "UPDATE import_batch SET status='rolled_back', finished_at=?2, updated_at=?2, ok_rows=0, error_rows=?3 WHERE id=?1",
            params![batch_id.as_str(), now, rows.len() as i64],
        )?;
        return Err(AppError::validation(format!(
            "导入块写入失败，整批已回滚：{}",
            e.message
        )));
    }
    let finalize: Result<()> = (|| {
        db.conn().execute(
            "UPDATE import_batch SET status='committed', finished_at=?2, updated_at=?2, ok_rows=?3, error_rows=?4 WHERE id=?1",
            params![batch_id.as_str(), now, (created + updated + skipped) as i64, 0i64],
        )?;
        let ctx = crate::store::WriteCtx::new(
            actor,
            "M10",
            AuditAction::Import,
            "import_batch",
            batch_id.as_str(),
        )
        .at(now)
        .changes(json!({"created": created, "updated": updated, "skipped": skipped}))
        .reason(Some("import commit".into()));
        crate::store::insert_audit(db.conn(), &ctx, AuditResult::Success)?;
        Ok(())
    })();
    if let Err(e) = finalize {
        let _ = db.conn().execute_batch("ROLLBACK");
        let _ = db.conn().execute(
            "UPDATE import_batch SET status='rolled_back', finished_at=?2, updated_at=?2, ok_rows=0, error_rows=?3 WHERE id=?1",
            params![batch_id.as_str(), now, rows.len() as i64],
        );
        return Err(e);
    }
    db.conn().execute_batch("COMMIT")?;
    Ok(
        json!({"batch_id": batch_id.as_str(), "status": "committed", "created": created, "updated": updated, "skipped": skipped}),
    )
}

/// BR-09：错误回流 CSV（原始行 + error_code + message + 建议值）。
pub fn errors_csv(db: &Db, batch_id: &Id) -> Result<Vec<u8>> {
    let mut stmt = db.conn().prepare("SELECT row_no, raw_json, error_code, message, suggestion FROM import_row_error WHERE batch_id=?1 ORDER BY row_no")?;
    let rows = stmt.query_map([batch_id.as_str()], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    {
        let mut w = csv::Writer::from_writer(&mut out);
        w.write_record(["row_no", "raw_json", "error_code", "message", "suggestion"])
            .map_err(|e| AppError::internal(e.to_string()))?;
        for row in rows {
            let (no, raw, code, msg, sug) = row?;
            w.write_record([no.to_string(), raw, code, msg, sug.unwrap_or_default()])
                .map_err(|e| AppError::internal(e.to_string()))?;
        }
        w.flush().map_err(|e| AppError::internal(e.to_string()))?;
    }
    Ok(out)
}

pub fn import_file_hash(csv_bytes: &[u8]) -> String {
    sha256_hex(csv_bytes)
}
