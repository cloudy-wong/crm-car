mod common;

use axum::http::{Method, StatusCode};
use common::Ctx;
use crm_core::models::*;
use crm_core::store::{self, NewCustomField};
use serde_json::json;

fn b64(raw: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in raw.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn multipart(fields: &[(&str, &str)], file: (&str, &[u8])) -> (String, Vec<u8>) {
    let boundary = "----CRMCARBOUNDARY";
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
    }
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n", file.0).as_bytes());
    body.extend_from_slice(file.1);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
async fn test_s7_search_api_masks_and_filters_scope() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let foreign = ctx.actors.rep_b.clone();
    let own = ctx.account(&rep, "搜索本人客户", AccountStatus::Active);
    let other = ctx.account(&foreign, "搜索他人客户", AccountStatus::Active);
    {
        let db = ctx.state.db.lock().unwrap();
        db.conn().execute("UPDATE account SET tax_no='91310000123456789X', internal_note='内部备注' WHERE id=?1", [own.as_str()]).unwrap();
    }
    let token = ctx.token("rep").await;
    let (status, body) = ctx
        .json(Method::GET, "/search?q=%E6%90%9C%E7%B4%A2", &token, None)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "rep 只能搜到本人范围内客户：{body}");
    assert_eq!(items[0]["id"], own.as_str());
    assert!(items[0]["tax_no"].as_str().unwrap().ends_with("789X"));
    assert!(items[0].get("internal_note").is_none(), "内部备注不得下发");
    assert!(body["degraded"].as_bool().unwrap() == false);

    let (status, body) = ctx.json(Method::GET, "/search?q=zzzz", &token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["items"].as_array().unwrap().is_empty());
    assert!(body["hint"].as_str().unwrap_or("").contains("自定义字段"));
    let (status, _) = ctx.json(Method::GET, "/search?q=", &token, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "空关键词必须拒绝");
    let _ = other;
}

#[tokio::test]
async fn test_s7_custom_values_api_visibility_and_delete_invalidates_view() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let rep = ctx.actors.rep.clone();
    let manager = ctx.actors.manager.clone();
    let account = ctx.account(&rep, "自定义字段API客户", AccountStatus::Active);
    let admin_only = {
        let mut db = ctx.state.db.lock().unwrap();
        store::define_custom_field(
            &mut db,
            &admin,
            &ctx.actors.now,
            NewCustomField {
                entity_type: "account".into(),
                field_key: "api_admin_only".into(),
                label: "仅管理员".into(),
                data_type: CustomDataType::Text,
                enum_options: None,
                required: false,
                max_len: None,
                visible_roles: Some(vec!["admin".into()]),
                editable_roles: Some(vec!["admin".into()]),
                indexed: true,
            },
        )
        .unwrap()
    };
    let rep_visible = {
        let mut db = ctx.state.db.lock().unwrap();
        store::define_custom_field(
            &mut db,
            &admin,
            &ctx.actors.now,
            NewCustomField {
                entity_type: "account".into(),
                field_key: "api_rep_visible".into(),
                label: "销售可见".into(),
                data_type: CustomDataType::Text,
                enum_options: None,
                required: false,
                max_len: None,
                visible_roles: Some(vec!["rep".into(), "admin".into()]),
                editable_roles: Some(vec!["rep".into(), "admin".into()]),
                indexed: true,
            },
        )
        .unwrap()
    };
    {
        let mut db = ctx.state.db.lock().unwrap();
        store::set_custom_value(
            &mut db,
            &admin,
            &ctx.actors.now,
            &admin_only.id,
            &account,
            json!("secret"),
        )
        .unwrap();
        store::set_custom_value(
            &mut db,
            &admin,
            &ctx.actors.now,
            &rep_visible.id,
            &account,
            json!("visible"),
        )
        .unwrap();
    }
    let rep_token = ctx.token("rep").await;
    let (status, body) = ctx
        .json(
            Method::GET,
            &format!("/accounts/{}", account.as_str()),
            &rep_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["api_rep_visible"], "visible");
    assert!(
        body.get("api_admin_only").is_none(),
        "rep 不得看到 admin-only 自定义字段"
    );

    // 视图引用自定义字段；字段删除后视图 invalid
    let manager_token = ctx.token("manager").await;
    let (status, view) = ctx
        .json(
            Method::POST,
            "/views",
            &manager_token,
            Some(json!({
                "name": "自定义字段团队视图",
                "entity_type": "account",
                "scope": "team",
                "filter": {"custom_fields": [{"key": "api_rep_visible", "op": "eq", "value": "visible"}]},
                "sort": {"field": "name", "direction": "asc"},
                "columns": ["name", "api_rep_visible"]
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    let view_id = view["id"].as_str().unwrap().to_string();
    let admin_token = ctx.token("admin").await;
    let (status, _) = ctx
        .json(
            Method::DELETE,
            &format!("/custom-fields/{}", rep_visible.id.as_str()),
            &admin_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, views) = ctx
        .json(Method::GET, "/views?entity_type=account", &rep_token, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let found = views["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == view_id.as_str())
        .expect("rep 应看到同团队共享视图");
    assert_eq!(found["is_invalid"], true, "引用字段删除后视图必须 invalid");
    let _ = manager;
}

#[tokio::test]
async fn test_s7_blob_api_dedupe_and_internal_denied() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "附件API客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let payload = b"BLOB-API-SAME-CONTENT";
    let mut uploaded = Vec::new();
    for name in ["a.pdf", "b.pdf"] {
        let (content_type, body) = multipart(
            &[
                ("entity_type", "account"),
                ("entity_id", account.as_str()),
                ("file_name", name),
                ("is_internal", "1"),
            ],
            ("file", payload),
        );
        let headers = vec![
            ("authorization".to_string(), format!("Bearer {token}")),
            ("content-type".to_string(), content_type),
        ];
        let (status, bytes) = ctx.call_bytes(Method::POST, "/blob", &headers, body).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        uploaded.push(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap());
    }
    assert_eq!(uploaded[0]["content_hash"], uploaded[1]["content_hash"]);
    assert_eq!(uploaded[0]["storage_key"], uploaded[1]["storage_key"]);
    assert_eq!(uploaded[1]["ref_count"], 2, "同 hash 只存一份，引用 +1");

    // 内部附件：rep 下载 403，admin 可下载且字节一致
    let id = uploaded[0]["id"].as_str().unwrap();
    let rep_token = ctx.token("rep").await;
    let (status, _) = ctx
        .call(Method::GET, &format!("/blob/{id}"), Some(&rep_token), None)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, bytes) = ctx
        .call(Method::GET, &format!("/blob/{id}"), Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, payload);
    let (status, list) = ctx
        .json(
            Method::GET,
            &format!(
                "/attachments?entity_type=account&entity_id={}",
                account.as_str()
            ),
            &rep_token,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        list["items"].as_array().unwrap().is_empty(),
        "rep 列表不得出现内部附件"
    );
}

#[tokio::test]
async fn test_s7_import_api_preview_commit_and_errors_csv() {
    let ctx = Ctx::new();
    let token = ctx.token("admin").await;
    let csv = "name,phone\nAPI导入客户,13800000001\n,13900000002\n";
    let mapping = json!({"columns": {"name": "name", "phone": "phone"}});
    let (status, preview) = ctx
        .json(
            Method::POST,
            "/import/preview",
            &token,
            Some(json!({
                "file_name": "api.csv",
                "file_hash": crm_core::import::import_file_hash(csv.as_bytes()),
                "entity_type": "account",
                "csv_base64": b64(csv.as_bytes()),
                "mapping": mapping,
                "dup_strategy": "skip"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["error_rows"], 1);
    let batch_id = preview["batch_id"].as_str().unwrap();
    {
        let db = ctx.state.db.lock().unwrap();
        let accounts: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM account", [], |r| r.get(0))
            .unwrap();
        assert_eq!(accounts, 0, "预检不得写业务表");
    }
    let (status, errors) = ctx
        .call(
            Method::GET,
            &format!("/import/{batch_id}/errors.csv"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(errors.starts_with(b"\xEF\xBB\xBF"));
    let text = String::from_utf8(errors[3..].to_vec()).unwrap();
    assert!(text.contains("E_REQUIRED"));
    assert!(text.contains("13900000002"));

    let fixed_csv = "name,phone\nAPI导入客户,13800000001\n";
    let (status, committed) = ctx
        .json(
            Method::POST,
            &format!("/import/{batch_id}/commit"),
            &token,
            Some(json!({"csv_base64": b64(fixed_csv.as_bytes())})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{committed}");
    assert_eq!(committed["created"], 1);
    let db = ctx.state.db.lock().unwrap();
    let accounts: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM account WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(accounts, 1);
}

#[tokio::test]
async fn test_s7_export_custom_filter_and_column() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let rep = ctx.actors.rep.clone();
    let keep = ctx.account(&rep, "导出命中客户", AccountStatus::Active);
    let drop = ctx.account(&rep, "导出未命中客户", AccountStatus::Active);
    let def = {
        let mut db = ctx.state.db.lock().unwrap();
        store::define_custom_field(
            &mut db,
            &admin,
            &ctx.actors.now,
            NewCustomField {
                entity_type: "account".into(),
                field_key: "export_tier".into(),
                label: "分层".into(),
                data_type: CustomDataType::Text,
                enum_options: None,
                required: false,
                max_len: None,
                visible_roles: Some(vec!["rep".into(), "admin".into()]),
                editable_roles: Some(vec!["rep".into(), "admin".into()]),
                indexed: true,
            },
        )
        .unwrap()
    };
    {
        let mut db = ctx.state.db.lock().unwrap();
        store::set_custom_value(&mut db, &admin, &ctx.actors.now, &def.id, &keep, json!("A"))
            .unwrap();
        store::set_custom_value(&mut db, &admin, &ctx.actors.now, &def.id, &drop, json!("B"))
            .unwrap();
        db.conn()
            .execute(
                "UPDATE account SET tax_no='91310000123456789X' WHERE id=?1",
                [keep.as_str()],
            )
            .unwrap();
    }
    let token = ctx.token("rep").await;
    let (status, view) = ctx
        .json(
            Method::POST,
            "/views",
            &token,
            Some(json!({
                "name": "导出分层A",
                "entity_type": "account",
                "scope": "private",
                "filter": {"custom_fields": [{"key": "export_tier", "op": "eq", "value": "A"}]},
                "sort": {},
                "columns": ["name", "tax_no", "export_tier"]
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    let view_id = view["id"].as_str().unwrap();
    let (status, bytes) = ctx
        .call(
            Method::GET,
            &format!("/export/accounts.csv?view_id={view_id}"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"\xEF\xBB\xBF"));
    let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
    let mut lines = text.lines();
    assert_eq!(lines.next().unwrap(), "name,tax_no,export_tier");
    let row = lines.next().unwrap();
    assert!(row.contains("导出命中客户"));
    assert!(row.contains(",A"), "自定义字段列必须导出：{row}");
    assert!(row.contains("********789X"), "税号必须服务层掩码：{row}");
    assert!(!row.contains("导出未命中客户"), "必须按自定义字段过滤");
    assert!(lines.next().is_none());
}
