//! S8.1：XLSX 导入（calamine）与同一条预检/分块/回滚链路。
use crm_core::import::{commit_import, import_file_hash, preview_import};
use crm_core::models::*;
use crm_core::testkit::*;
use rust_xlsxwriter::Workbook;
use serde_json::json;

fn xlsx(rows: &[Vec<String>]) -> Vec<u8> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    for (r, row) in rows.iter().enumerate() {
        for (c, value) in row.iter().enumerate() {
            sheet.write_string(r as u32, c as u16, value).unwrap();
        }
    }
    workbook.save_to_buffer().unwrap()
}

fn mapping() -> serde_json::Value {
    json!({"columns": {"name": "name", "phone": "phone", "email": "email", "tax_no": "tax_no"}})
}

#[test]
fn test_s8_xlsx_import_preview_and_commit() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let bytes = xlsx(&[
        vec![
            "name".into(),
            "phone".into(),
            "email".into(),
            "tax_no".into(),
        ],
        vec![
            "XLSX客户甲".into(),
            "13800000001".into(),
            "a@example.com".into(),
            "91310000000000001X".into(),
        ],
        vec![
            "XLSX客户乙".into(),
            "13800000002".into(),
            "b@example.com".into(),
            "".into(),
        ],
    ]);
    let before: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get(0))
        .unwrap();
    let preview = preview_import(
        &mut fx.db,
        &admin,
        &now,
        "clients.xlsx",
        &import_file_hash(&bytes),
        "account",
        &bytes,
        &mapping(),
        DupStrategy::Skip,
    )
    .unwrap();
    assert_eq!(preview.total_rows, 2);
    assert_eq!(preview.ok_rows, 2);
    assert_eq!(preview.error_rows, 0);
    let after_preview: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get(0))
        .unwrap();
    assert_eq!(after_preview, before, "XLSX 预检不得写业务表");

    let out = commit_import(&mut fx.db, &admin, &now, &preview.batch_id, &bytes).unwrap();
    assert_eq!(out["status"], "committed");
    assert_eq!(out["created"], 2);
    let names: Vec<String> = {
        let mut stmt = fx
            .db
            .conn()
            .prepare("SELECT name FROM account WHERE name LIKE 'XLSX客户%' ORDER BY name")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap()
    };
    assert_eq!(names, vec!["XLSX客户乙", "XLSX客户甲"]);
}

#[test]
fn test_s8_xlsx_import_bad_file_and_row_limit() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let bad = b"this is not a zip/xlsx".to_vec();
    let err = preview_import(
        &mut fx.db,
        &admin,
        &now,
        "broken.xlsx",
        "h-bad",
        "account",
        &bad,
        &mapping(),
        DupStrategy::Skip,
    )
    .unwrap_err();
    assert_eq!(
        err.code,
        crm_core::ErrorCode::Validation,
        "坏 XLSX 应返回 Validation"
    );

    let mut rows = vec![vec![
        "name".into(),
        "phone".into(),
        "email".into(),
        "tax_no".into(),
    ]];
    for i in 0..50_001 {
        rows.push(vec![
            format!("限超客户{i:06}"),
            "13800000000".into(),
            "".into(),
            "".into(),
        ]);
    }
    let bytes = xlsx(&rows);
    let err = preview_import(
        &mut fx.db,
        &admin,
        &now,
        "too-many.xlsx",
        "h-limit",
        "account",
        &bytes,
        &mapping(),
        DupStrategy::Skip,
    )
    .unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Validation);
    assert!(err.message.contains("5 万"), "{}", err.message);
}

#[test]
fn test_s8_xlsx_import_block_failure_rolls_back_all() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let mut rows: Vec<Vec<String>> = vec![vec![
        "name".into(),
        "phone".into(),
        "email".into(),
        "tax_no".into(),
    ]];
    for i in 0..5_000 {
        rows.push(vec![
            format!("块客户{i:04}"),
            "13800000000".into(),
            "".into(),
            "".into(),
        ]);
    }
    // 第 2 块首行非法（name 只有 1 个字符），提交应回滚前 5000 行。
    rows.push(vec!["X".into(), "13800000001".into(), "".into(), "".into()]);
    let bytes = xlsx(&rows);
    let preview = preview_import(
        &mut fx.db,
        &admin,
        &now,
        "rollback.xlsx",
        &import_file_hash(&bytes),
        "account",
        &bytes,
        &mapping(),
        DupStrategy::Skip,
    )
    .unwrap();
    let before: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get(0))
        .unwrap();
    let err = commit_import(&mut fx.db, &admin, &now, &preview.batch_id, &bytes).unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Validation);
    let after: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get(0))
        .unwrap();
    assert_eq!(after, before, "任一块失败必须整批回滚");
    let status: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM import_batch WHERE id=?1",
            [preview.batch_id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "rolled_back");
}
