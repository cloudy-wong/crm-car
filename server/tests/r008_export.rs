mod common;

use axum::http::{Method, StatusCode};
use common::Ctx;
use crm_core::models::*;
use crm_core::rules;
use crm_server::export::check_export_guard;
use serde_json::json;

#[tokio::test]
async fn test_r008_viewer_export_denied() {
    let ctx = Ctx::new();
    let view = ctx.view(
        &ctx.actors.admin.user_id,
        ViewScope::All,
        json!(["name"]),
        json!({}),
    );
    let viewer = ctx.token("viewer").await;
    let (status, body) = ctx
        .call(
            Method::GET,
            &format!("/export/accounts.csv?view_id={}", view.as_str()),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "{}",
        String::from_utf8_lossy(&body)
    );

    let direct = check_export_guard(&ctx.actors.viewer, 1, false).unwrap_err();
    assert_eq!(direct.0.code, crm_core::ErrorCode::Denied);
}

#[tokio::test]
async fn test_r008_csv_bom_and_mask() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let active = ctx.account(&rep, "导出客户A", AccountStatus::Active);
    let inactive = ctx.account(&rep, "导出客户B", AccountStatus::Lead);
    {
        let db = ctx.state.db.lock().unwrap();
        db.conn()
            .execute(
                "UPDATE account SET tax_no='91310000123456789X' WHERE id=?1",
                [active.as_str()],
            )
            .unwrap();
        db.conn()
            .execute(
                "UPDATE account SET tax_no='91310000987654321X' WHERE id=?1",
                [inactive.as_str()],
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
            &format!("/export/accounts.csv?view_id={}", view.as_str()),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"\xEF\xBB\xBF"), "CSV 必须 UTF-8 BOM");
    let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
    let mut lines = text.lines();
    assert_eq!(lines.next().unwrap(), "name,status,tax_no");
    let row = lines.next().unwrap();
    assert!(row.contains("导出客户A"));
    assert!(row.contains("********789X"), "rep 看税号只留后 4 位：{row}");
    assert!(!text.contains("91310000123456789X"), "不得出现完整税号");
    assert!(!text.contains("导出客户B"), "必须按视图过滤");
    assert!(lines.next().is_none());
    let _ = rules::role_can(RoleCode::Rep, "M9", 'X');
}

#[tokio::test]
async fn test_r008_large_export_confirmation() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let rep = ctx.actors.rep.clone();
    assert!(check_export_guard(&rep, 50_001, false).is_err());
    assert!(
        check_export_guard(&admin.clone(), 50_001, false).is_err(),
        "未确认应拒绝"
    );
    assert!(
        check_export_guard(&admin, 50_001, true).is_ok(),
        "admin 确认后放行"
    );

    let view = ctx.view(
        &ctx.actors.admin.user_id,
        ViewScope::All,
        json!(["name"]),
        json!({}),
    );
    let token = ctx.token("admin").await;
    let (status, _) = ctx
        .call(
            Method::GET,
            &format!("/export/accounts.csv?view_id={}", view.as_str()),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let db = ctx.state.db.lock().unwrap();
    let audit: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM audit_log WHERE action='export' AND result='success'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit, 1, "导出必须写审计");
}

#[tokio::test]
async fn test_r008_export_no_blob_binary() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "附件导出客户", AccountStatus::Active);
    let payload = b"BINARY-PDF-CONTENT-SHOULD-NOT-APPEAR";
    let storage_key = {
        let mut db = ctx.state.db.lock().unwrap();
        let meta = crm_core::store::upload_attachment(
            &mut db,
            ctx.state.files.as_ref(),
            &ctx.state.key,
            &admin,
            &ctx.actors.now,
            "account",
            &account,
            "contract.pdf",
            "application/pdf",
            payload,
            false,
        )
        .unwrap();
        meta.storage_key
    };
    assert!(storage_key.starts_with("blob/"));
    let view = ctx.view(
        &ctx.actors.admin.user_id,
        ViewScope::All,
        json!(["name"]),
        json!({}),
    );
    let token = ctx.token("admin").await;
    let (status, bytes) = ctx
        .call(
            Method::GET,
            &format!(
                "/export/accounts.csv?view_id={}&include_attachments=1",
                view.as_str()
            ),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("attachment_storage_keys"));
    assert!(text.contains(&storage_key), "导出只带 storage_key");
    assert!(
        !text.contains("BINARY-PDF-CONTENT"),
        "导出不得包含附件二进制"
    );
}
