//! S8.1：XLSX 导出（rust_xlsxwriter）沿用视图列/过滤/服务层掩码与导出守卫。
mod common;

use axum::http::{Method, StatusCode};
use calamine::{Reader, Xlsx};
use common::Ctx;
use crm_core::models::*;
use serde_json::json;
use std::io::Cursor;

fn parse_xlsx(bytes: &[u8]) -> Vec<Vec<String>> {
    assert!(bytes.starts_with(b"PK\x03\x04"), "XLSX 必须是 ZIP 容器");
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(bytes.to_vec())).unwrap();
    let range = workbook.worksheet_range_at(0).unwrap().unwrap();
    range
        .rows()
        .map(|row| row.iter().map(|cell| cell.to_string()).collect::<Vec<_>>())
        .collect()
}

#[tokio::test]
async fn test_s8_xlsx_export_columns_filter_and_mask() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let active = ctx.account(&rep, "XLSX导出客户A", AccountStatus::Active);
    ctx.account(&rep, "XLSX导出客户B", AccountStatus::Lead);
    {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .execute(
                "UPDATE account SET tax_no='91310000123456789X' WHERE id=?1",
                [active.as_str()],
            )
            .unwrap();
    }
    let view = ctx.view(
        &rep.user_id,
        ViewScope::Private,
        json!(["name", "status", "tax_no"]),
        json!({"conditions": [{"field": "status", "op": "eq", "value": "active"}]}),
    );
    let token = ctx.token("rep").await;
    let (status, bytes) = ctx
        .call(
            Method::GET,
            &format!("/export/accounts.xlsx?view_id={}", view.as_str()),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let rows = parse_xlsx(&bytes);
    assert_eq!(rows[0], vec!["name", "status", "tax_no"]);
    assert_eq!(rows.len(), 2, "只导出 active 且含表头");
    assert_eq!(rows[1][0], "XLSX导出客户A");
    assert_eq!(rows[1][2], "********789X", "rep 看税号只留后 4 位");
    assert!(
        !rows
            .iter()
            .flatten()
            .any(|v| v.contains("91310000123456789X")),
        "不得出现完整税号"
    );
    assert!(
        !rows.iter().flatten().any(|v| v.contains("XLSX导出客户B")),
        "必须按视图过滤"
    );
}

#[tokio::test]
async fn test_s8_xlsx_export_guard_and_invalid_view() {
    let ctx = Ctx::new();
    let view = ctx.view(
        &ctx.actors.admin.user_id,
        ViewScope::All,
        json!(["name"]),
        json!({}),
    );
    let viewer = ctx.token("viewer").await;
    let (status, _) = ctx
        .call(
            Method::GET,
            &format!("/export/accounts.xlsx?view_id={}", view.as_str()),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "viewer 不可导出 XLSX");

    {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .execute(
                "UPDATE saved_view SET is_invalid=1 WHERE id=?1",
                [view.as_str()],
            )
            .unwrap();
    }
    let admin = ctx.token("admin").await;
    let (status, body) = ctx
        .call(
            Method::GET,
            &format!("/export/accounts.xlsx?view_id={}", view.as_str()),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "失效视图应拒绝：{}",
        String::from_utf8_lossy(&body)
    );
}
