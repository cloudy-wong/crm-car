//! S9.B2 附件协议验收：真实 TCP 上传/下载、断点续传、去重、Range、权限/审计、GC、同步裁剪。
//!
//! 设计依据 `s9/design/attachments.md` §3/§4/§5/§7。标准 413/416 未启用：
//! >200MB 与 Range 越界按 §3.3 映射到既有 422 + `details.reason`（ATT-02/18/52）。

mod common;

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use common::{Ctx, PASSWORD};
use crm_core::foundation::{sha256_hex, Id};
use crm_core::models::AccountStatus;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::collections::HashMap;
use tower::ServiceExt;

// ---------------------------------------------------------------------------
// 测试 HTTP 助手（oneshot，可读响应头）
// ---------------------------------------------------------------------------

async fn call_raw(
    ctx: &Ctx,
    method: Method,
    uri: &str,
    token: Option<&str>,
    headers: &[(String, String)],
    body: Vec<u8>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header("authorization", format!("Bearer {t}"));
    }
    for (k, v) in headers {
        builder = builder.header(k.as_str(), v.as_str());
    }
    let res = ctx
        .router
        .clone()
        .oneshot(builder.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, headers, bytes)
}

fn value_of(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or(Value::Null)
}

fn reason(v: &Value) -> &str {
    v["details"]["reason"].as_str().unwrap_or("")
}

async fn init_upload(
    ctx: &Ctx,
    token: &str,
    entity_type: &str,
    entity_id: &str,
    file_name: &str,
    bytes: &[u8],
    internal: bool,
    headers: &[(String, String)],
) -> (StatusCode, Value) {
    let body = json!({
        "content_hash": sha256_hex(bytes),
        "size_bytes": bytes.len(),
        "file_name": file_name,
        "mime": "application/octet-stream",
        "entity_type": entity_type,
        "entity_id": entity_id,
        "is_internal": internal,
    });
    let mut all = vec![("content-type".to_string(), "application/json".to_string())];
    all.extend_from_slice(headers);
    let (status, _, raw) = call_raw(
        ctx,
        Method::POST,
        "/blobs/init",
        Some(token),
        &all,
        serde_json::to_vec(&body).unwrap(),
    )
    .await;
    (status, value_of(&raw))
}

async fn put_chunk(
    ctx: &Ctx,
    token: &str,
    upload_id: &str,
    idx: u32,
    data: &[u8],
    chunk_size: i64,
    total: i64,
    sha_override: Option<&str>,
) -> (StatusCode, Value) {
    let start = idx as i64 * chunk_size;
    let end = if data.is_empty() {
        start
    } else {
        start + data.len() as i64 - 1
    };
    let headers = vec![
        (
            "content-range".to_string(),
            format!("bytes {start}-{end}/{total}"),
        ),
        (
            "x-chunk-sha256".to_string(),
            sha_override
                .map(str::to_string)
                .unwrap_or_else(|| sha256_hex(data)),
        ),
    ];
    let (status, _, raw) = call_raw(
        ctx,
        Method::PUT,
        &format!("/blobs/uploads/{upload_id}/chunks/{idx}"),
        Some(token),
        &headers,
        data.to_vec(),
    )
    .await;
    (status, value_of(&raw))
}

async fn complete_upload(ctx: &Ctx, token: &str, upload_id: &str) -> (StatusCode, Value) {
    let (status, _, raw) = call_raw(
        ctx,
        Method::POST,
        &format!("/blobs/uploads/{upload_id}/complete"),
        Some(token),
        &[],
        Vec::new(),
    )
    .await;
    (status, value_of(&raw))
}

/// 完整上传（顺序块）并断言 init/put/complete 全绿，返回 complete body。
async fn upload_full(
    ctx: &Ctx,
    token: &str,
    entity_type: &str,
    entity_id: &str,
    file_name: &str,
    bytes: &[u8],
    internal: bool,
) -> Value {
    let (status, init) = init_upload(
        ctx,
        token,
        entity_type,
        entity_id,
        file_name,
        bytes,
        internal,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "init: {init}");
    let upload_id = init["upload_id"].as_str().unwrap();
    let chunk_size = init["chunk_size"].as_i64().unwrap();
    let chunk_count = init["chunk_count"].as_i64().unwrap();
    for idx in 0..chunk_count {
        let start = idx as usize * chunk_size as usize;
        let end = (start + chunk_size as usize).min(bytes.len());
        let (status, body) = put_chunk(
            ctx,
            token,
            upload_id,
            idx as u32,
            &bytes[start..end],
            chunk_size,
            bytes.len() as i64,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "put {idx}: {body}");
    }
    let (status, done) = complete_upload(ctx, token, upload_id).await;
    assert_eq!(status, StatusCode::CREATED, "complete: {done}");
    done
}

async fn delete_attachment(ctx: &Ctx, token: &str, ref_id: &str) -> StatusCode {
    let (status, _, _) = call_raw(
        ctx,
        Method::DELETE,
        &format!("/attachments/{ref_id}"),
        Some(token),
        &[],
        Vec::new(),
    )
    .await;
    status
}

/// s7 同款 multipart 构造（旧 `/blob` 路由验收用）。
fn multipart(fields: &[(&str, &str)], file: (&str, &[u8])) -> (String, Vec<u8>) {
    let boundary = "----CRMCARLEGACYBOUNDARY";
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n",
            file.0
        )
        .as_bytes(),
    );
    body.extend_from_slice(file.1);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

/// 旧 `POST /blob`（v0/E15 单文件上传，B3 前保留）。
async fn legacy_upload(
    ctx: &Ctx,
    token: &str,
    entity_type: &str,
    entity_id: &str,
    file_name: &str,
    payload: &[u8],
    internal: bool,
    extra_headers: &[(String, String)],
) -> (StatusCode, Value) {
    let (content_type, body) = multipart(
        &[
            ("entity_type", entity_type),
            ("entity_id", entity_id),
            ("file_name", file_name),
            ("mime", "application/octet-stream"),
            ("is_internal", if internal { "1" } else { "0" }),
        ],
        ("file", payload),
    );
    let mut headers = vec![("content-type".to_string(), content_type)];
    headers.extend_from_slice(extra_headers);
    let (status, _, raw) = call_raw(ctx, Method::POST, "/blob", Some(token), &headers, body).await;
    (status, value_of(&raw))
}

async fn legacy_download(
    ctx: &Ctx,
    token: Option<&str>,
    attachment_id: &str,
    extra_headers: &[(String, String)],
) -> (StatusCode, HeaderMap, Vec<u8>) {
    call_raw(
        ctx,
        Method::GET,
        &format!("/blob/{attachment_id}"),
        token,
        extra_headers,
        Vec::new(),
    )
    .await
}

fn scalar_i64(ctx: &Ctx, sql: &str, params: &[&dyn rusqlite::ToSql]) -> i64 {
    let db = ctx.state.write().unwrap();
    db.conn()
        .query_row(sql, params, |r| r.get::<_, i64>(0))
        .unwrap_or(0)
}

fn exec(ctx: &Ctx, sql: &str, params: &[&dyn rusqlite::ToSql]) {
    let db = ctx.state.write().unwrap();
    db.conn().execute(sql, params).unwrap();
}

// ---------------------------------------------------------------------------
// 1. 真实 TCP：登录 → init → 1 块 → complete → GET，SHA/字节一致 + E19 success
// ---------------------------------------------------------------------------

async fn tcp_request(
    addr: &str,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> (u16, HashMap<String, String>, Vec<u8>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    stream.write_all(body).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    parse_http_response(&raw)
}

fn parse_http_response(raw: &[u8]) -> (u16, HashMap<String, String>, Vec<u8>) {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("http header terminator");
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
    }
    let body = raw[split + 4..].to_vec();
    let body = if headers
        .get("transfer-encoding")
        .map(|v| v.to_lowercase().contains("chunked"))
        .unwrap_or(false)
    {
        decode_chunked(&body)
    } else {
        body
    };
    (status, headers, body)
}

fn decode_chunked(mut raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(pos) = raw.windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_line = String::from_utf8_lossy(&raw[..pos]).to_string();
        let size = usize::from_str_radix(size_line.trim(), 16).unwrap_or(0);
        raw = &raw[pos + 2..];
        if size == 0 {
            break;
        }
        if raw.len() < size {
            break;
        }
        out.extend_from_slice(&raw[..size]);
        raw = &raw[size..];
        if raw.starts_with(b"\r\n") {
            raw = &raw[2..];
        }
    }
    out
}

#[tokio::test]
async fn s9_att2_upload_download_roundtrip() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "TCP附件客户", AccountStatus::Active);
    let payload = b"TCP-ROUNDTRIP-BLOB-CONTENT-0123456789".repeat(7);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let server_router = ctx.router.clone();
    let server = tokio::spawn(async move {
        axum::serve(listener, server_router).await.unwrap();
    });

    // 登录（真实 TCP）
    let (status, _, login_raw) = tcp_request(
        &addr,
        "POST",
        "/auth/login",
        &[("content-type".into(), "application/json".into())],
        serde_json::to_vec(&json!({"login": "admin", "password": PASSWORD}))
            .unwrap()
            .as_slice(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "login: {}",
        String::from_utf8_lossy(&login_raw)
    );
    let login: Value = serde_json::from_slice(&login_raw).unwrap();
    let token = login["access_token"].as_str().unwrap().to_string();
    let auth = vec![("authorization".to_string(), format!("Bearer {token}"))];

    // init
    let body = json!({
        "content_hash": sha256_hex(&payload),
        "size_bytes": payload.len(),
        "file_name": "tcp.pdf",
        "mime": "application/pdf",
        "entity_type": "account",
        "entity_id": account.as_str(),
        "is_internal": false,
    });
    let mut init_headers = auth.clone();
    init_headers.push(("content-type".into(), "application/json".into()));
    let (status, _, raw) = tcp_request(
        &addr,
        "POST",
        "/blobs/init",
        &init_headers,
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(status, 201, "init: {}", String::from_utf8_lossy(&raw));
    let init: Value = serde_json::from_slice(&raw).unwrap();
    let upload_id = init["upload_id"].as_str().unwrap();
    let chunk_size = init["chunk_size"].as_i64().unwrap();

    // 单块
    let mut put_headers = auth.clone();
    put_headers.push((
        "content-range".into(),
        format!("bytes 0-{}/{}", payload.len() - 1, payload.len()),
    ));
    put_headers.push(("x-chunk-sha256".into(), sha256_hex(&payload)));
    let (status, _, raw) = tcp_request(
        &addr,
        "PUT",
        &format!("/blobs/uploads/{upload_id}/chunks/0"),
        &put_headers,
        &payload,
    )
    .await;
    assert_eq!(status, 204, "put: {}", String::from_utf8_lossy(&raw));
    assert_eq!(payload.len() as i64 <= chunk_size, true);

    // complete
    let (status, _, raw) = tcp_request(
        &addr,
        "POST",
        &format!("/blobs/uploads/{upload_id}/complete"),
        &auth,
        &[],
    )
    .await;
    assert_eq!(status, 201, "complete: {}", String::from_utf8_lossy(&raw));
    let done: Value = serde_json::from_slice(&raw).unwrap();
    let ref_id = done["attachment"]["id"].as_str().unwrap();
    assert_eq!(done["attachment"]["content_hash"], sha256_hex(&payload));

    // 下载
    let (status, headers, downloaded) = tcp_request(
        &addr,
        "GET",
        &format!("/attachments/{ref_id}/content"),
        &auth,
        &[],
    )
    .await;
    assert_eq!(
        status,
        200,
        "download: {}",
        String::from_utf8_lossy(&downloaded)
    );
    assert_eq!(downloaded, payload, "字节必须与上传一致");
    assert_eq!(sha256_hex(&downloaded), sha256_hex(&payload));
    assert_eq!(
        headers.get("etag").map(String::as_str),
        Some(sha256_hex(&payload).as_str())
    );
    assert_eq!(
        headers.get("accept-ranges").map(String::as_str),
        Some("bytes")
    );

    // E19 success（action=export，entity=attachment）
    let audits = scalar_i64(
        &ctx,
        "SELECT COUNT(*) FROM audit_log WHERE action='export' AND entity_type='attachment'
           AND entity_id=?1 AND result='success'",
        &[&ref_id],
    );
    assert_eq!(audits, 1, "下载必须写 E19 success");

    server.abort();
}

// ---------------------------------------------------------------------------
// 2. 分块乱序 + 断点续传 + 幂等重放 + 冲突
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_chunked_resume() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "续传客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    // 3 块：4MiB + 4MiB + 1MiB
    let chunk = 4 * 1024 * 1024usize;
    let mut bytes = vec![0u8; chunk * 2 + 1024 * 1024];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = (i % 251) as u8;
    }
    let (status, init) = init_upload(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "resume.bin",
        &bytes,
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "init: {init}");
    let upload_id = init["upload_id"].as_str().unwrap();
    let chunk_size = init["chunk_size"].as_i64().unwrap();
    assert_eq!(init["chunk_count"], 3);

    // 乱序：先 0、2，缺 1
    let (s, _) = put_chunk(
        &ctx,
        &token,
        upload_id,
        0,
        &bytes[..chunk],
        chunk_size,
        bytes.len() as i64,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = put_chunk(
        &ctx,
        &token,
        upload_id,
        2,
        &bytes[chunk * 2..],
        chunk_size,
        bytes.len() as i64,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    let (status, _, raw) = call_raw(
        &ctx,
        Method::GET,
        &format!("/blobs/uploads/{upload_id}"),
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let state = value_of(&raw);
    assert_eq!(state["received"], json!([0, 2]));
    assert_eq!(state["missing"], json!([1]));
    assert_eq!(state["state"], "uploading");

    // 同块重放：204 no-op
    let (s, _) = put_chunk(
        &ctx,
        &token,
        upload_id,
        0,
        &bytes[..chunk],
        chunk_size,
        bytes.len() as i64,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    // 同 idx 不同内容：409 E_CHUNK_CONFLICT，原块不变
    let other = vec![0xAAu8; chunk];
    let other_sha = sha256_hex(&other);
    let (s, body) = put_chunk(
        &ctx,
        &token,
        upload_id,
        0,
        &other,
        chunk_size,
        bytes.len() as i64,
        Some(&other_sha),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(reason(&body), "E_CHUNK_CONFLICT");

    // 补传 1 后完成
    let (s, _) = put_chunk(
        &ctx,
        &token,
        upload_id,
        1,
        &bytes[chunk..chunk * 2],
        chunk_size,
        bytes.len() as i64,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (status, done) = complete_upload(&ctx, &token, upload_id).await;
    assert_eq!(status, StatusCode::CREATED, "complete: {done}");
    // complete 重放：返回同 ref
    let (status, replay) = complete_upload(&ctx, &token, upload_id).await;
    assert_eq!(status, StatusCode::OK, "replay: {replay}");
    assert_eq!(
        replay["attachment"]["id"], done["attachment"]["id"],
        "complete 重放必须返回首次 ref"
    );

    let ref_id = done["attachment"]["id"].as_str().unwrap();
    let (status, _, got) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{ref_id}/content"),
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(got, bytes);
}

// ---------------------------------------------------------------------------
// 3. 全量 hash 不符 → 422，不落 blob/ref；可重新 init 成功
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_hash_mismatch_reject() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "哈希不符客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let declared = b"DECLARED-CONTENT-0000000000000000".to_vec();
    let actual = b"ACTUAL---CONTENT-1111111111111111".to_vec();
    assert_eq!(declared.len(), actual.len());

    // 声明 declared 的 hash，实际上传 actual（块 hash 与 actual 一致）
    let body = json!({
        "content_hash": sha256_hex(&declared),
        "size_bytes": actual.len(),
        "file_name": "mismatch.bin",
        "mime": "application/octet-stream",
        "entity_type": "account",
        "entity_id": account.as_str(),
    });
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/blobs/init",
        Some(&token),
        &[("content-type".into(), "application/json".into())],
        serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&raw)
    );
    let init = value_of(&raw);
    let upload_id = init["upload_id"].as_str().unwrap();
    let chunk_size = init["chunk_size"].as_i64().unwrap();
    let (s, _) = put_chunk(
        &ctx,
        &token,
        upload_id,
        0,
        &actual,
        chunk_size,
        actual.len() as i64,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (status, err) = complete_upload(&ctx, &token, upload_id).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reason(&err), "E_HASH_MISMATCH");
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM blob WHERE content_hash=?1",
            &[&sha256_hex(&declared)]
        ),
        0,
        "hash 不符不得落 blob"
    );
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM attachment_ref WHERE file_name='mismatch.bin'",
            &[]
        ),
        0,
        "hash 不符不得落 ref"
    );

    // 重新 init + 正确内容上传成功
    let (status, init2) = init_upload(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "mismatch.bin",
        &actual,
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "re-init: {init2}");
    let upload_id2 = init2["upload_id"].as_str().unwrap();
    let (s, _) = put_chunk(
        &ctx,
        &token,
        upload_id2,
        0,
        &actual,
        chunk_size,
        actual.len() as i64,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (status, done) = complete_upload(&ctx, &token, upload_id2).await;
    assert_eq!(status, StatusCode::CREATED, "re-complete: {done}");
    assert_eq!(done["attachment"]["content_hash"], sha256_hex(&actual));
}

// ---------------------------------------------------------------------------
// 4. 同内容两实体/文件名：1 E15 + 2 ref + 1 blob，deduplicated=true
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_dedup_same_hash() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let a1 = ctx.account(&admin, "去重客户A", AccountStatus::Active);
    let a2 = ctx.account(&admin, "去重客户B", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let payload = b"DEDUP-SAME-CONTENT-PAYLOAD-42".repeat(11);
    let hash = sha256_hex(&payload);

    let first = upload_full(
        &ctx,
        &token,
        "account",
        a1.as_str(),
        "one.pdf",
        &payload,
        false,
    )
    .await;
    assert_eq!(first["deduplicated"], false);
    // F4：新 blob 计入 storage_usage（非 dedup 才加）。
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT bytes FROM storage_usage WHERE key='blob_total'",
            &[]
        ),
        payload.len() as i64,
        "complete 新 blob 必须累加 blob_total"
    );
    let second = upload_full(
        &ctx,
        &token,
        "account",
        a2.as_str(),
        "two.pdf",
        &payload,
        false,
    )
    .await;
    assert_eq!(
        second["deduplicated"], true,
        "第二份同内容必须 deduplicated"
    );
    // F4：去重上传不得重复计量；计数 = live blob 字节总和。
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT bytes FROM storage_usage WHERE key='blob_total'",
            &[]
        ),
        payload.len() as i64,
        "dedup 不得重复累加 blob_total"
    );
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COALESCE(SUM(size_bytes),0) FROM blob WHERE purged_at IS NULL",
            &[]
        ),
        payload.len() as i64
    );
    assert_ne!(first["attachment"]["id"], second["attachment"]["id"]);
    assert_eq!(
        first["attachment"]["content_id"],
        second["attachment"]["content_id"]
    );

    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM attachment WHERE content_hash=?1 AND deleted_at IS NULL",
            &[&hash]
        ),
        1,
        "同 hash 只允许 1 行 E15"
    );
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM attachment_ref WHERE deleted_at IS NULL",
            &[]
        ),
        2,
        "两实体各一条 ref"
    );
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM blob WHERE content_hash=?1 AND purged_at IS NULL",
            &[&hash]
        ),
        1,
        "同内容只落 1 个 blob"
    );
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT ref_count FROM blob WHERE content_hash=?1 AND purged_at IS NULL",
            &[&hash]
        ),
        2
    );
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT ref_count FROM attachment WHERE content_hash=?1 AND deleted_at IS NULL",
            &[&hash]
        ),
        2
    );
    // 磁盘上只有 1 个 blob 文件
    let storage_key = first["attachment"]["storage_key"].as_str().unwrap();
    let path = crm_core::files::resolve_storage_path(&ctx.state.blob_root, storage_key).unwrap();
    assert!(path.is_file(), "blob 文件应存在：{}", path.display());
    let files = walk_files(&ctx.state.blob_root.join("blob"));
    assert_eq!(files, 1, "同内容只应有 1 个 blob 文件");
}

/// 0 字节附件：chunk_count=1 的空块仍带 GCM tag；下载必须是 200 + 0 字节。
#[tokio::test]
async fn s9_att2_zero_byte_blob() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "空文件客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let done = upload_full(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "empty.bin",
        b"",
        false,
    )
    .await;
    let ref_id = done["attachment"]["id"].as_str().unwrap();
    assert_eq!(done["blob"]["size_bytes"], 0);
    let (status, headers, body) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{ref_id}/content"),
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.is_empty());
    assert_eq!(
        headers.get("content-length").and_then(|v| v.to_str().ok()),
        Some("0")
    );
}

/// D5：同字节先 normal 后 internal → 1 E15、2 blob、2 ref（可见性去重域不互认）。
#[tokio::test]
async fn s9_att2_visibility_no_dedup() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let a1 = ctx.account(&admin, "可见性客户A", AccountStatus::Active);
    let a2 = ctx.account(&admin, "可见性客户B", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let payload = b"VISIBILITY-SAME-BYTES-DIFFERENT-DOMAIN".to_vec();
    let hash = sha256_hex(&payload);
    let normal = upload_full(
        &ctx,
        &token,
        "account",
        a1.as_str(),
        "normal.pdf",
        &payload,
        false,
    )
    .await;
    let internal = upload_full(
        &ctx,
        &token,
        "account",
        a2.as_str(),
        "internal.pdf",
        &payload,
        true,
    )
    .await;
    assert_eq!(
        internal["deduplicated"], false,
        "visibility 不同不得复用 blob"
    );
    assert_ne!(
        normal["attachment"]["storage_key"],
        internal["attachment"]["storage_key"]
    );
    assert!(internal["attachment"]["storage_key"]
        .as_str()
        .unwrap()
        .ends_with(".internal"));
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM blob WHERE content_hash=?1 AND purged_at IS NULL",
            &[&hash]
        ),
        2,
        "normal/internal 各一个 blob"
    );
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM attachment WHERE content_hash=?1 AND deleted_at IS NULL",
            &[&hash]
        ),
        1,
        "同内容仍共用 1 行 E15"
    );
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM attachment_ref WHERE deleted_at IS NULL",
            &[]
        ),
        2
    );
}

fn walk_files(dir: &std::path::Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut n = 0;
    for entry in entries.flatten() {
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            n += walk_files(&entry.path());
        } else {
            n += 1;
        }
    }
    n
}

// ---------------------------------------------------------------------------
// 5. Range：206 正确头；越界/多段 → 422 E_RANGE（标准 416 未启用）
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_range_206_416() {
    // 测试名保留 416 以对齐设计矩阵 ATT-17/18；按 design §3.3 实际返回 422，不启用标准 416。
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "Range客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let bytes: Vec<u8> = (0..3000u32).map(|i| (i % 256) as u8).collect();
    let done = upload_full(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "range.bin",
        &bytes,
        false,
    )
    .await;
    let ref_id = done["attachment"]["id"].as_str().unwrap();

    let (status, headers, body) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{ref_id}/content"),
        Some(&token),
        &[("range".into(), "bytes=100-199".into())],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        headers.get("content-range").and_then(|v| v.to_str().ok()),
        Some("bytes 100-199/3000")
    );
    assert_eq!(
        headers.get("content-length").and_then(|v| v.to_str().ok()),
        Some("100")
    );
    assert_eq!(body, bytes[100..=199].to_vec());

    // 开放结束
    let (status, headers, body) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{ref_id}/content"),
        Some(&token),
        &[("range".into(), "bytes=2999-".into())],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        headers.get("content-range").and_then(|v| v.to_str().ok()),
        Some("bytes 2999-2999/3000")
    );
    assert_eq!(body, vec![bytes[2999]]);

    for bad in [
        "bytes=999999999-",
        "bytes=0-1,5-6",
        "bytes=3000-",
        "items=0-1",
    ] {
        let (status, _, raw) = call_raw(
            &ctx,
            Method::GET,
            &format!("/attachments/{ref_id}/content"),
            Some(&token),
            &[("range".into(), bad.into())],
            Vec::new(),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "Range {bad} 必须 422，实际 body={}",
            String::from_utf8_lossy(&raw)
        );
        assert_eq!(reason(&value_of(&raw)), "E_RANGE");
    }
}

// ---------------------------------------------------------------------------
// 6. 200MB+1 → 422 E_FILE_TOO_LARGE（标准 413 未启用）
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_oversize_413() {
    // 设计 §3.3：既有 ErrorCode 无 413，统一映射 422 E_FILE_TOO_LARGE；标准 413 不启用。
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "超限客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let (status, body) = init_upload(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "big.bin",
        &vec![0u8; 0], // 占位，随后用 size_bytes 覆盖
        false,
        &[],
    )
    .await;
    // 上一行是 0 字节 init（合法）；真正的超限请求如下。
    assert_eq!(status, StatusCode::CREATED, "{body}");

    let body = json!({
        "content_hash": sha256_hex(b"x"),
        "size_bytes": 209_715_201i64,
        "file_name": "too-big.bin",
        "entity_type": "account",
        "entity_id": account.as_str(),
    });
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/blobs/init",
        Some(&token),
        &[("content-type".into(), "application/json".into())],
        serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "body={}",
        String::from_utf8_lossy(&raw)
    );
    assert_eq!(reason(&value_of(&raw)), "E_FILE_TOO_LARGE");
    assert_ne!(status.as_u16(), 413, "不得返回标准 413");
}

// ---------------------------------------------------------------------------
// 7. rep 越 scope：init/download 403 E_SCOPE + E19 denied（含 ip）
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_unauthorized_403_audit() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "越权客户", AccountStatus::Active);
    let admin_token = ctx.token("admin").await;
    let rep_token = ctx.token("rep").await;
    let payload = b"REP-MUST-NOT-SEE-THIS".to_vec();
    let done = upload_full(
        &ctx,
        &admin_token,
        "account",
        account.as_str(),
        "secret.pdf",
        &payload,
        false,
    )
    .await;
    let ref_id = done["attachment"]["id"].as_str().unwrap().to_string();

    let ip = "203.0.113.9";
    // init 越 scope
    let (status, err) = init_upload(
        &ctx,
        &rep_token,
        "account",
        account.as_str(),
        "evil.pdf",
        &payload,
        false,
        &[("x-forwarded-for".into(), ip.into())],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "init: {err}");
    assert_eq!(reason(&err), "E_SCOPE");

    // 下载越 scope
    let (status, _, raw) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{ref_id}/content"),
        Some(&rep_token),
        &[("x-forwarded-for".into(), ip.into())],
        Vec::new(),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "download: {}",
        String::from_utf8_lossy(&raw)
    );
    assert_eq!(reason(&value_of(&raw)), "E_SCOPE");
    assert!(
        !String::from_utf8_lossy(&raw).contains(&sha256_hex(&payload)),
        "403 不得泄露内容"
    );

    // E19 denied 含 ip
    let db = ctx.state.write().unwrap();
    let (ip_in_audit, count): (String, i64) = db
        .conn()
        .query_row(
            "SELECT COALESCE(json_extract(field_changes,'$.ip'),''), COUNT(*)
             FROM audit_log WHERE action='export' AND entity_type='attachment'
               AND entity_id=?1 AND result='denied'",
            [ref_id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!(count >= 1, "越权下载必须写 E19 denied");
    assert_eq!(ip_in_audit, ip);
    drop(db);
    // init 越权也必须有 denied 审计（entity_id=父实体 id）
    let init_denied = scalar_i64(
        &ctx,
        "SELECT COUNT(*) FROM audit_log WHERE action='create' AND entity_type='attachment'
           AND result='denied' AND entity_id=?1",
        &[&account.as_str().to_string()],
    );
    assert!(init_denied >= 1, "越权 init 必须写 denied 审计");
}

// ---------------------------------------------------------------------------
// 8. 内部附件 admin-only：非 admin 403 + 列表/sync 过滤；admin 流式成功且不含 CEK
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_internal_admin_only() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let rep = ctx.actors.rep.clone();
    let admin_account = ctx.account(&admin, "内部附件管理员客户", AccountStatus::Active);
    let rep_account = ctx.account(&rep, "内部附件代表客户", AccountStatus::Active);
    let admin_token = ctx.token("admin").await;
    let rep_token = ctx.token("rep").await;
    let payload = b"INTERNAL-ONLY-ADMIN-SECRET-BYTE-STREAM".repeat(5);

    // rep 上传内部附件 → 403
    let (status, err) = init_upload(
        &ctx,
        &rep_token,
        "account",
        rep_account.as_str(),
        "rep-internal.pdf",
        &payload,
        true,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(reason(&err), "E_INTERNAL_ATTACHMENT");

    // admin 上传内部附件（到 rep 客户的 scope 内，用于列表过滤）
    let internal = upload_full(
        &ctx,
        &admin_token,
        "account",
        rep_account.as_str(),
        "internal.pdf",
        &payload,
        true,
    )
    .await;
    let ref_id = internal["attachment"]["id"].as_str().unwrap().to_string();
    let normal_payload = b"NORMAL-ATTACHMENT-FOR-REP".to_vec();
    let normal = upload_full(
        &ctx,
        &admin_token,
        "account",
        rep_account.as_str(),
        "normal.pdf",
        &normal_payload,
        false,
    )
    .await;

    // rep 下载内部 → 403 + denied 审计
    let (status, _, raw) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{ref_id}/content"),
        Some(&rep_token),
        &[("x-forwarded-for".into(), "198.51.100.7".into())],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(reason(&value_of(&raw)), "E_INTERNAL_ATTACHMENT");
    let denied = scalar_i64(
        &ctx,
        "SELECT COUNT(*) FROM audit_log WHERE action='export' AND entity_type='attachment'
           AND entity_id=?1 AND result='denied'
           AND json_extract(field_changes,'$.ip')='198.51.100.7'",
        &[&ref_id],
    );
    assert!(denied >= 1);

    // admin 下载内部 → 200 字节一致
    let (status, headers, got) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{ref_id}/content"),
        Some(&admin_token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(got, payload);
    assert_eq!(
        headers.get("etag").and_then(|v| v.to_str().ok()),
        Some(sha256_hex(&payload).as_str())
    );
    // 响应头/正文不得含 CEK/wrapped CEK/key_id
    let mut headers_text = String::new();
    for (k, v) in headers.iter() {
        headers_text.push_str(&format!("{}:{}\n", k, v.to_str().unwrap_or("")));
    }
    assert!(!headers_text.to_lowercase().contains("cek"));
    let db = ctx.state.write().unwrap();
    let (key_id, cek_wrap): (String, Vec<u8>) = db
        .conn()
        .query_row(
            "SELECT b.key_id, b.cek_wrap FROM blob b WHERE b.content_hash=?1 AND b.purged_at IS NULL",
            [sha256_hex(&payload)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    drop(db);
    let body_text = String::from_utf8_lossy(&got);
    assert!(!body_text.contains(&key_id));
    assert!(!body_text.contains(&hex::encode(&cek_wrap)));

    // rep 列表：internal 不出现、normal 出现
    let (status, _, raw) = call_raw(
        &ctx,
        Method::GET,
        &format!(
            "/attachments?entity_type=account&entity_id={}",
            rep_account.as_str()
        ),
        Some(&rep_token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let list = value_of(&raw);
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "rep 列表只应看到普通附件：{list}");
    assert_eq!(items[0]["id"], normal["attachment"]["id"]);
    assert!(!items.iter().any(|v| v["is_internal"] == true));

    // admin 列表包含 internal
    let (status, _, raw) = call_raw(
        &ctx,
        Method::GET,
        &format!(
            "/attachments?entity_type=account&entity_id={}",
            rep_account.as_str()
        ),
        Some(&admin_token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let list = value_of(&raw);
    assert_eq!(list["items"].as_array().unwrap().len(), 2);
    assert!(list["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["is_internal"] == true));
    let _ = admin_account;
}

// ---------------------------------------------------------------------------
// 9. GC：dry_run 不删；引用中不 purge；无引用+墓碑 7d+epoch≤backup 才 purge
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_gc_keeps_referenced() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let a1 = ctx.account(&admin, "GC客户1", AccountStatus::Active);
    let a2 = ctx.account(&admin, "GC客户2", AccountStatus::Active);
    let a3 = ctx.account(&admin, "GC客户3", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let payload = b"GC-UNREFERENCED-CONTENT-PAYLOAD".repeat(9);
    let hash = sha256_hex(&payload);

    let first = upload_full(
        &ctx,
        &token,
        "account",
        a1.as_str(),
        "gc1.bin",
        &payload,
        false,
    )
    .await;
    let second = upload_full(
        &ctx,
        &token,
        "account",
        a2.as_str(),
        "gc2.bin",
        &payload,
        false,
    )
    .await;
    assert_eq!(second["deduplicated"], true);
    let r1 = first["attachment"]["id"].as_str().unwrap().to_string();
    let r2 = second["attachment"]["id"].as_str().unwrap().to_string();
    let storage_key = first["attachment"]["storage_key"]
        .as_str()
        .unwrap()
        .to_string();
    let blob_path =
        crm_core::files::resolve_storage_path(&ctx.state.blob_root, &storage_key).unwrap();
    assert!(blob_path.is_file());

    // 另一个仍被引用的独立内容，用于断言「引用中不 purge 且仍可下载」
    let live_payload = b"GC-LIVE-REFERENCED-CONTENT".to_vec();
    let live = upload_full(
        &ctx,
        &token,
        "account",
        a1.as_str(),
        "live.bin",
        &live_payload,
        false,
    )
    .await;
    let live_ref = live["attachment"]["id"].as_str().unwrap().to_string();

    assert_eq!(
        delete_attachment(&ctx, &token, &r1).await,
        StatusCode::NO_CONTENT
    );
    let old = "2026-01-01T00:00:00Z";
    exec(
        &ctx,
        "UPDATE attachment_ref SET deleted_at=?2 WHERE id=?1",
        &[&r1, &old],
    );
    let last_epoch = scalar_i64(&ctx, "SELECT COALESCE(MAX(epoch),0) FROM blob", &[]);
    exec(
        &ctx,
        "UPDATE blob_meta SET value=?1 WHERE key='last_backup_epoch'",
        &[&last_epoch],
    );

    // 引用中的到期 blob（ref_count=1）不是候选
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/admin/blobs/gc?dry_run=1",
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&raw));
    let dry = value_of(&raw);
    assert_eq!(dry["candidates"], 0, "ref_count>0 不得进候选：{dry}");
    assert_eq!(dry["purged"], 0);
    assert!(blob_path.is_file());

    // 删除最后一条 ref；dry_run 仍不删
    assert_eq!(
        delete_attachment(&ctx, &token, &r2).await,
        StatusCode::NO_CONTENT
    );
    exec(
        &ctx,
        "UPDATE attachment_ref SET deleted_at=?2 WHERE id=?1",
        &[&r2, &old],
    );
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/admin/blobs/gc?dry_run=1",
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let dry = value_of(&raw);
    assert_eq!(dry["candidates"], 1, "无引用+墓碑过 7d 应进候选：{dry}");
    assert_eq!(dry["purged"], 0);
    assert!(blob_path.is_file(), "dry_run 不得删文件");

    // 真跑
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/admin/blobs/gc",
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&raw));
    let real = value_of(&raw);
    assert_eq!(real["purged"], 1, "{real}");
    assert!(!blob_path.exists(), "purge 必须删文件");
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM blob WHERE content_hash=?1 AND state='purged'",
            &[&hash]
        ),
        1
    );
    assert_eq!(
        scalar_i64(&ctx, "SELECT COUNT(*) FROM attachment_ref WHERE blob_id=(SELECT id FROM blob WHERE content_hash=?1 AND state='purged')", &[&hash]),
        2,
        "ref 墓碑行不得删除"
    );
    assert!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM audit_log WHERE entity_type='attachment'",
            &[]
        ) > 0,
        "审计不得删除"
    );

    // 引用中的 blob 仍可下载
    let (status, _, got) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{live_ref}/content"),
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "GC 不得影响其他引用");
    assert_eq!(got, live_payload);

    // purge 后同 hash 重传成功，旧行保留
    let again = upload_full(
        &ctx,
        &token,
        "account",
        a3.as_str(),
        "gc3.bin",
        &payload,
        false,
    )
    .await;
    assert_eq!(again["deduplicated"], false, "purged 后必须新建 live blob");
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM blob WHERE content_hash=?1",
            &[&hash]
        ),
        2,
        "旧 purged 行 + 新 live 行"
    );
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM blob WHERE content_hash=?1 AND purged_at IS NULL",
            &[&hash]
        ),
        1
    );
    // F4 + F3：GC 递减后计数仍等于 live blob 字节总和（purged 行不计）。
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT bytes FROM storage_usage WHERE key='blob_total'",
            &[]
        ),
        scalar_i64(
            &ctx,
            "SELECT COALESCE(SUM(size_bytes),0) FROM blob WHERE purged_at IS NULL",
            &[]
        ),
        "storage_usage.blob_total 必须等于 SUM(live blob.size_bytes)"
    );

    // 过期上传会话清理
    let (status, init) = init_upload(
        &ctx,
        &token,
        "account",
        a1.as_str(),
        "expired.bin",
        b"expired-session",
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{init}");
    let expired_upload = init["upload_id"].as_str().unwrap().to_string();
    exec(
        &ctx,
        "UPDATE blob_upload SET expires_at='2026-01-02T00:00:00Z' WHERE id=?1",
        &[&expired_upload],
    );
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/admin/blobs/gc",
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(value_of(&raw)["expired_sessions"].as_i64().unwrap() >= 1);
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM blob_upload WHERE id=?1 AND state='expired'",
            &[&expired_upload]
        ),
        1
    );
    // F3：过期会话清理必须留 E19（entity=blob_upload / action=delete / reason=expired）。
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM audit_log WHERE entity_type='blob_upload' AND entity_id=?1
               AND action='delete' AND result='success' AND reason='expired'",
            &[&expired_upload]
        ),
        1,
        "过期会话清理必须写审计"
    );
}

// ---------------------------------------------------------------------------
// 10. 审计失败 fail-closed：500 E_AUDIT_UNAVAILABLE 且不返回文件字节
// ---------------------------------------------------------------------------

/// ATT-15/28：ref 在会话期间被墓碑后 complete 必须 409 E_TOMBSTONED，不产生新 ref/blob 计数。
#[tokio::test]
async fn s9_att2_complete_after_tombstone() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "墓碑竞态客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let first = upload_full(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "tomb.bin",
        b"FIRST-CONTENT",
        false,
    )
    .await;
    let ref_id = first["attachment"]["id"].as_str().unwrap().to_string();

    // 在途会话：同实体/同名、不同内容
    let pending = b"SECOND-CONTENT-DIFFERENT".to_vec();
    let (status, init) = init_upload(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "tomb.bin",
        &pending,
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{init}");
    let upload_id = init["upload_id"].as_str().unwrap().to_string();
    let chunk_size = init["chunk_size"].as_i64().unwrap();
    let (status, _) = put_chunk(
        &ctx,
        &token,
        &upload_id,
        0,
        &pending,
        chunk_size,
        pending.len() as i64,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        delete_attachment(&ctx, &token, &ref_id).await,
        StatusCode::NO_CONTENT
    );
    // 固定时钟不前进：把会话 created_at 调到墓碑之前，构造「墓碑晚于 init」。
    exec(
        &ctx,
        "UPDATE blob_upload SET created_at='2026-01-01T00:00:00Z' WHERE id=?1",
        &[&upload_id],
    );
    let (status, err) = complete_upload(&ctx, &token, &upload_id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{err}");
    assert_eq!(reason(&err), "E_TOMBSTONED");
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM attachment WHERE content_hash=?1",
            &[&sha256_hex(&pending)]
        ),
        0,
        "墓碑后 complete 不得落内容行"
    );
}

#[tokio::test]
async fn s9_att2_audit_fail_closed() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "审计失败客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let payload = b"AUDIT-FAIL-CLOSED-CONTENT".to_vec();
    let done = upload_full(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "audit.bin",
        &payload,
        false,
    )
    .await;
    let ref_id = done["attachment"]["id"].as_str().unwrap().to_string();

    exec(
        &ctx,
        "CREATE TRIGGER fail_audit BEFORE INSERT ON audit_log BEGIN SELECT RAISE(ABORT,'inject'); END",
        &[],
    );
    let (status, _, raw) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{ref_id}/content"),
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    let err = value_of(&raw);
    assert_eq!(reason(&err), "E_AUDIT_UNAVAILABLE");
    assert_ne!(raw, payload, "审计失败不得返回任何文件字节");
    assert!(!raw.windows(payload.len()).any(|w| w == payload.as_slice()));

    exec(&ctx, "DROP TRIGGER fail_audit", &[]);
    let (status, _, got) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{ref_id}/content"),
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "触发器移除后应恢复");
    assert_eq!(got, payload);
}

// ---------------------------------------------------------------------------
// 11. 错误映射：只用既有 ErrorCode，不新增 413/416/429/507
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_error_mapping() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "错误映射客户", AccountStatus::Active);
    let token = ctx.token("admin").await;

    // hash 格式
    let (status, body) = init_upload(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "x.bin",
        b"x",
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let body = json!({
        "content_hash": "zz",
        "size_bytes": 1,
        "file_name": "bad.bin",
        "entity_type": "account",
        "entity_id": account.as_str(),
    });
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/blobs/init",
        Some(&token),
        &[("content-type".into(), "application/json".into())],
        serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reason(&value_of(&raw)), "E_HASH_FORMAT");

    // 负 size
    let body = json!({
        "content_hash": sha256_hex(b"x"),
        "size_bytes": -1,
        "file_name": "neg.bin",
        "entity_type": "account",
        "entity_id": account.as_str(),
    });
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/blobs/init",
        Some(&token),
        &[("content-type".into(), "application/json".into())],
        serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reason(&value_of(&raw)), "E_SIZE");

    // 父实体不存在
    let ghost = Id::new();
    let body = json!({
        "content_hash": sha256_hex(b"x"),
        "size_bytes": 1,
        "file_name": "ghost.bin",
        "entity_type": "account",
        "entity_id": ghost.as_str(),
    });
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/blobs/init",
        Some(&token),
        &[("content-type".into(), "application/json".into())],
        serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reason(&value_of(&raw)), "E_ENTITY");

    // 块序号越界
    let payload = b"chunk-index-check".to_vec();
    let (status, init) = init_upload(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "idx.bin",
        &payload,
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let upload_id = init["upload_id"].as_str().unwrap();
    let (status, body) = put_chunk(
        &ctx,
        &token,
        upload_id,
        9,
        &payload,
        4194304,
        payload.len() as i64,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reason(&body), "E_CHUNK_INDEX");

    // 配额满：409 E_QUOTA_EXCEEDED（非 507）
    exec(
        &ctx,
        "UPDATE blob_meta SET value=0 WHERE key='user_quota_bytes'",
        &[],
    );
    let (status, body) = init_upload(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "quota.bin",
        b"quota",
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(reason(&body), "E_QUOTA_EXCEEDED");
    assert_ne!(status.as_u16(), 507);
    exec(
        &ctx,
        "UPDATE blob_meta SET value=21474836480 WHERE key='user_quota_bytes'",
        &[],
    );

    // 超限：422（非 413）
    let body = json!({
        "content_hash": sha256_hex(b"x"),
        "size_bytes": 209715201i64,
        "file_name": "big.bin",
        "entity_type": "account",
        "entity_id": account.as_str(),
    });
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/blobs/init",
        Some(&token),
        &[("content-type".into(), "application/json".into())],
        serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reason(&value_of(&raw)), "E_FILE_TOO_LARGE");
    assert_ne!(status.as_u16(), 413);
}

// ---------------------------------------------------------------------------
// 12. 同步元数据只下行：按父 scope 与内部策略逐行裁剪
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_sync_filter() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let rep = ctx.actors.rep.clone();
    let admin_account = ctx.account(&admin, "同步管理员客户", AccountStatus::Active);
    let rep_account = ctx.account(&rep, "同步代表客户", AccountStatus::Active);
    let admin_token = ctx.token("admin").await;
    let rep_token = ctx.token("rep").await;

    // admin 客户：normal + internal；rep 客户：normal
    upload_full(
        &ctx,
        &admin_token,
        "account",
        admin_account.as_str(),
        "a-normal.bin",
        b"a-normal",
        false,
    )
    .await;
    upload_full(
        &ctx,
        &admin_token,
        "account",
        admin_account.as_str(),
        "a-internal.bin",
        b"a-internal",
        true,
    )
    .await;
    upload_full(
        &ctx,
        &admin_token,
        "account",
        rep_account.as_str(),
        "r-normal.bin",
        b"r-normal",
        false,
    )
    .await;

    let (status, _, raw) = call_raw(
        &ctx,
        Method::GET,
        "/sync/attachments?since=0",
        Some(&rep_token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let page = value_of(&raw);
    let changes = page["changes"].as_array().unwrap();
    assert_eq!(
        changes.len(),
        1,
        "rep 只应看到自己 scope 的普通附件：{page}"
    );
    assert_eq!(changes[0]["payload"]["file_name"], "r-normal.bin");
    assert!(page["next_since"].as_i64().unwrap() > 0);
    assert_eq!(page["has_more"], false);
    assert!(page["epoch"].as_i64().unwrap() >= 0);
    // 游标推进后无变更
    let since = page["next_since"].as_i64().unwrap();
    let (status, _, raw) = call_raw(
        &ctx,
        Method::GET,
        &format!("/sync/attachments?since={since}"),
        Some(&rep_token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(value_of(&raw)["changes"].as_array().unwrap().is_empty());

    let (status, _, raw) = call_raw(
        &ctx,
        Method::GET,
        "/sync/attachments?since=0",
        Some(&admin_token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let admin_changes = value_of(&raw);
    assert_eq!(
        admin_changes["changes"].as_array().unwrap().len(),
        3,
        "admin scope=all 且白名单内部附件：{admin_changes}"
    );
}

// ---------------------------------------------------------------------------
// 13. F1：旧 `/blob` 与 `/attachments` 同判（scope + M6 + internal admin-only + E19）
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_legacy_gate() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let rep = ctx.actors.rep.clone();
    let admin_account = ctx.account(&admin, "旧路由管理员客户", AccountStatus::Active);
    let rep_account = ctx.account(&rep, "旧路由代表客户", AccountStatus::Active);
    let admin_token = ctx.token("admin").await;
    let rep_token = ctx.token("rep").await;
    let manager_token = ctx.token("manager").await;
    let director_token = ctx.token("director").await;
    let ip = "203.0.113.55";

    // (1) rep 上传 internal → 403，且不落 E15 / 不写文件 / 写 denied 审计
    let payload = b"LEGACY-INTERNAL-SECRET".to_vec();
    let files_before = walk_files(&ctx.state.blob_root.join("blob"));
    let (status, err) = legacy_upload(
        &ctx,
        &rep_token,
        "account",
        rep_account.as_str(),
        "rep-internal.pdf",
        &payload,
        true,
        &[("x-forwarded-for".into(), ip.into())],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{err}");
    assert_eq!(reason(&err), "E_INTERNAL_ATTACHMENT");
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM attachment WHERE content_hash=?1",
            &[&sha256_hex(&payload)]
        ),
        0,
        "被拒上传不得落 E15"
    );
    assert_eq!(
        walk_files(&ctx.state.blob_root.join("blob")),
        files_before,
        "被拒上传不得写 blob 文件"
    );
    assert!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM audit_log WHERE entity_type='attachment' AND result='denied'
               AND action='create' AND entity_id=?1 AND json_extract(field_changes,'$.ip')=?2",
            &[&rep_account.as_str().to_string(), &ip]
        ) >= 1,
        "被拒上传必须写 E19 denied（含 ip）"
    );

    // (2) admin 上传 internal → 200 + E19 create（entity_id=E15 id）
    let (status, created) = legacy_upload(
        &ctx,
        &admin_token,
        "account",
        admin_account.as_str(),
        "admin-internal.pdf",
        &payload,
        true,
        &[("x-forwarded-for".into(), ip.into())],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let internal_id = created["id"].as_str().unwrap().to_string();
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM audit_log WHERE action='create' AND entity_type='attachment'
               AND entity_id=?1 AND result='success'
               AND json_extract(field_changes,'$.content_hash')=?2",
            &[&internal_id, &sha256_hex(&payload)]
        ),
        1,
        "旧上传成功必须写 E19 create"
    );

    // (3) manager/director 读 internal → 403（新口径 admin-only）+ denied 审计
    for token in [&manager_token, &director_token] {
        let (status, _, raw) = legacy_download(
            &ctx,
            Some(token),
            &internal_id,
            &[("x-forwarded-for".into(), ip.into())],
        )
        .await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "manager/director 必须 403: {}",
            String::from_utf8_lossy(&raw)
        );
        assert_eq!(reason(&value_of(&raw)), "E_INTERNAL_ATTACHMENT");
    }
    assert!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM audit_log WHERE action='export' AND entity_type='attachment'
               AND entity_id=?1 AND result='denied'",
            &[&internal_id]
        ) >= 2
    );

    // (4) admin 读 internal → 200 + E19 export success（bytes/content_hash/storage_key/ip）
    let (status, _, got) = legacy_download(&ctx, Some(&admin_token), &internal_id, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(got, payload);
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM audit_log WHERE action='export' AND entity_type='attachment'
               AND entity_id=?1 AND result='success'
               AND json_extract(field_changes,'$.bytes')=?2
               AND json_extract(field_changes,'$.content_hash')=?3",
            &[&internal_id, &(payload.len() as i64), &sha256_hex(&payload)]
        ),
        1,
        "旧下载成功必须写 E19 export"
    );

    // (5) rep 读他人普通附件 → 403 E_SCOPE；admin 可读
    let other_payload = b"LEGACY-OTHER-NORMAL".to_vec();
    let (status, other) = legacy_upload(
        &ctx,
        &admin_token,
        "account",
        admin_account.as_str(),
        "other-normal.bin",
        &other_payload,
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{other}");
    let other_id = other["id"].as_str().unwrap().to_string();
    let (status, _, raw) = legacy_download(
        &ctx,
        Some(&rep_token),
        &other_id,
        &[("x-forwarded-for".into(), ip.into())],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(reason(&value_of(&raw)), "E_SCOPE");
    assert!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM audit_log WHERE action='export' AND entity_type='attachment'
               AND entity_id=?1 AND result='denied'",
            &[&other_id]
        ) >= 1,
        "越 scope 旧下载必须写 E19 denied"
    );
    let (status, _, got) = legacy_download(&ctx, Some(&admin_token), &other_id, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(got, other_payload);

    // (6) rep 读本人普通附件 → 200
    let own_payload = b"LEGACY-REP-OWN-NORMAL".to_vec();
    let (status, own) = legacy_upload(
        &ctx,
        &rep_token,
        "account",
        rep_account.as_str(),
        "own-normal.bin",
        &own_payload,
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{own}");
    let own_id = own["id"].as_str().unwrap().to_string();
    let (status, _, got) = legacy_download(&ctx, Some(&rep_token), &own_id, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(got, own_payload);
}

// ---------------------------------------------------------------------------
// 14. F2：complete 审计失败 reason 必须是 E_AUDIT_UNAVAILABLE
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_complete_audit_fail_closed() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "完成审计失败客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let payload = b"COMPLETE-AUDIT-FAIL-CLOSED".to_vec();
    let (status, init) = init_upload(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "complete-audit.bin",
        &payload,
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{init}");
    let upload_id = init["upload_id"].as_str().unwrap().to_string();
    let chunk_size = init["chunk_size"].as_i64().unwrap();
    let (status, _) = put_chunk(
        &ctx,
        &token,
        &upload_id,
        0,
        &payload,
        chunk_size,
        payload.len() as i64,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    exec(
        &ctx,
        "CREATE TRIGGER fail_audit_complete BEFORE INSERT ON audit_log
         BEGIN SELECT RAISE(ABORT,'inject'); END",
        &[],
    );
    let (status, err) = complete_upload(&ctx, &token, &upload_id).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{err}");
    assert_eq!(
        reason(&err),
        "E_AUDIT_UNAVAILABLE",
        "complete 审计失败 reason 不得被 E_SESSION_STATE 覆盖：{err}"
    );
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM attachment WHERE content_hash=?1",
            &[&sha256_hex(&payload)]
        ),
        0,
        "审计失败必须回滚内容行"
    );
    exec(&ctx, "DROP TRIGGER fail_audit_complete", &[]);

    // 失败后 blob 文件已清理、分块保留，重试可成功。
    let (status, done) = complete_upload(&ctx, &token, &upload_id).await;
    assert_eq!(status, StatusCode::CREATED, "{done}");
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM audit_log WHERE action='create' AND entity_type='attachment'
               AND entity_id=?1 AND result='success'",
            &[&done["attachment"]["id"].as_str().unwrap().to_string()]
        ),
        1
    );
}

// ---------------------------------------------------------------------------
// 15. F5：多块 Range（>4MiB）跨块边界与跨块末段
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_range_multi_chunk() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "多块Range客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    // 4MiB + 5000 → 两块（第二块只有 5000B）。
    let payload: Vec<u8> = (0..(4 * 1024 * 1024 + 5000))
        .map(|i| (i % 251) as u8)
        .collect();
    let total = payload.len() as u64;
    let done = upload_full(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "multi-range.bin",
        &payload,
        false,
    )
    .await;
    let ref_id = done["attachment"]["id"].as_str().unwrap();

    // 跨块边界：start 在第 1 块末 4 字节，end 在第 2 块。
    let range_header = vec![("range".to_string(), "bytes=4194300-4194400".to_string())];
    let (status, headers, body) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{ref_id}/content"),
        Some(&token),
        &range_header,
        Vec::new(),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::PARTIAL_CONTENT,
        "{}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(
        headers.get("content-range").and_then(|v| v.to_str().ok()),
        Some(format!("bytes 4194300-4194400/{total}").as_str())
    );
    assert_eq!(
        headers.get("content-length").and_then(|v| v.to_str().ok()),
        Some("101")
    );
    assert_eq!(body, payload[4194300..=4194400].to_vec());

    // 精确从第 2 块起点开始。
    let range_header = vec![("range".to_string(), "bytes=4194304-".to_string())];
    let (status, headers, body) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{ref_id}/content"),
        Some(&token),
        &range_header,
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        headers.get("content-range").and_then(|v| v.to_str().ok()),
        Some(format!("bytes 4194304-{}/{total}", total - 1).as_str())
    );
    assert_eq!(
        headers.get("content-length").and_then(|v| v.to_str().ok()),
        Some("5000")
    );
    assert_eq!(body, payload[4194304..].to_vec());

    // 跨块末段：start 在第 1 块内，end 到文件末尾。
    let range_header = vec![("range".to_string(), "bytes=4194290-".to_string())];
    let (status, headers, body) = call_raw(
        &ctx,
        Method::GET,
        &format!("/attachments/{ref_id}/content"),
        Some(&token),
        &range_header,
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        headers.get("content-range").and_then(|v| v.to_str().ok()),
        Some(format!("bytes 4194290-{}/{total}", total - 1).as_str())
    );
    assert_eq!(
        headers.get("content-length").and_then(|v| v.to_str().ok()),
        Some("5014")
    );
    assert_eq!(body, payload[4194290..].to_vec());
}

// ---------------------------------------------------------------------------
// 16. F8：块 body 超 DefaultBodyLimit → 422（非 axum 413），正常块仍 204
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_chunk_body_limit_422() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "块上限客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let payload = b"chunk-limit".to_vec();
    let (status, init) = init_upload(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "chunk-limit.bin",
        &payload,
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{init}");
    let upload_id = init["upload_id"].as_str().unwrap().to_string();

    let big = vec![7u8; 5 * 1024 * 1024];
    let headers = vec![
        ("content-range".to_string(), "bytes 0-0/11".to_string()),
        ("x-chunk-sha256".to_string(), sha256_hex(b"x")),
    ];
    let (status, _, raw) = call_raw(
        &ctx,
        Method::PUT,
        &format!("/blobs/uploads/{upload_id}/chunks/0"),
        Some(&token),
        &headers,
        big,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "超限块必须 422 而非 413: {}",
        String::from_utf8_lossy(&raw)
    );
    assert_eq!(reason(&value_of(&raw)), "E_FILE_TOO_LARGE");
    assert_ne!(status.as_u16(), 413);

    // 正常块仍 204。
    let chunk_size = init["chunk_size"].as_i64().unwrap();
    let (status, body) = put_chunk(
        &ctx,
        &token,
        &upload_id,
        0,
        &payload,
        chunk_size,
        payload.len() as i64,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

// ---------------------------------------------------------------------------
// 17. F6：无/坏 Bearer → 401（新旧下载 + init）
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_unauthenticated_401() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "未认证客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let done = upload_full(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "auth.bin",
        b"AUTH-REQUIRED",
        false,
    )
    .await;
    let ref_id = done["attachment"]["id"].as_str().unwrap().to_string();
    let e15_id = done["attachment"]["content_id"]
        .as_str()
        .unwrap()
        .to_string();
    let init_body = serde_json::to_vec(&json!({
        "content_hash": sha256_hex(b"x"),
        "size_bytes": 1,
        "file_name": "x.bin",
        "entity_type": "account",
        "entity_id": account.as_str(),
    }))
    .unwrap();
    let json_headers = vec![("content-type".to_string(), "application/json".to_string())];

    for token in [None, Some("not-a-real-token")] {
        let (status, _, _) = call_raw(
            &ctx,
            Method::GET,
            &format!("/attachments/{ref_id}/content"),
            token,
            &[],
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "新下载 {token:?}");

        let (status, _, _) = legacy_download(&ctx, token, &e15_id, &[]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "旧下载 {token:?}");

        let (status, _, _) = call_raw(
            &ctx,
            Method::POST,
            "/blobs/init",
            token,
            &json_headers,
            init_body.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "init {token:?}");
    }
}

// ---------------------------------------------------------------------------
// 18. F6：过期会话 PUT / complete → 404 E_NO_SESSION
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_session_expired() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "会话过期客户", AccountStatus::Active);
    let token = ctx.token("admin").await;

    // PUT 过期
    let payload = b"EXPIRED-PUT".to_vec();
    let (status, init) = init_upload(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "expired-put.bin",
        &payload,
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{init}");
    let upload_id = init["upload_id"].as_str().unwrap().to_string();
    let chunk_size = init["chunk_size"].as_i64().unwrap();
    exec(
        &ctx,
        "UPDATE blob_upload SET expires_at='2026-01-02T00:00:00Z' WHERE id=?1",
        &[&upload_id],
    );
    let (status, err) = put_chunk(
        &ctx,
        &token,
        &upload_id,
        0,
        &payload,
        chunk_size,
        payload.len() as i64,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{err}");
    assert_eq!(reason(&err), "E_NO_SESSION");
    assert_eq!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM blob_upload WHERE id=?1 AND state='expired'",
            &[&upload_id]
        ),
        1
    );

    // complete 过期
    let payload = b"EXPIRED-COMPLETE".to_vec();
    let (status, init) = init_upload(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "expired-complete.bin",
        &payload,
        false,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{init}");
    let upload_id = init["upload_id"].as_str().unwrap().to_string();
    let chunk_size = init["chunk_size"].as_i64().unwrap();
    let (status, _) = put_chunk(
        &ctx,
        &token,
        &upload_id,
        0,
        &payload,
        chunk_size,
        payload.len() as i64,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    exec(
        &ctx,
        "UPDATE blob_upload SET expires_at='2026-01-02T00:00:00Z' WHERE id=?1",
        &[&upload_id],
    );
    let (status, err) = complete_upload(&ctx, &token, &upload_id).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{err}");
    assert_eq!(reason(&err), "E_NO_SESSION");
}

// ---------------------------------------------------------------------------
// 19. F6：manager 团队外下载 → 403 E_SCOPE；团队内 → 200
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_manager_scope() {
    let ctx = Ctx::new();
    let rep = ctx.actors.rep.clone();
    let rep_b = ctx.actors.rep_b.clone();
    let own_account = ctx.account(&rep, "经理团队内客户", AccountStatus::Active);
    let foreign_account = ctx.account(&rep_b, "经理团队外客户", AccountStatus::Active);
    let admin_token = ctx.token("admin").await;
    let manager_token = ctx.token("manager").await;

    let foreign_payload = b"MANAGER-FOREIGN-NORMAL".to_vec();
    let foreign = upload_full(
        &ctx,
        &admin_token,
        "account",
        foreign_account.as_str(),
        "foreign.bin",
        &foreign_payload,
        false,
    )
    .await;
    let own_payload = b"MANAGER-OWN-TEAM-NORMAL".to_vec();
    let own = upload_full(
        &ctx,
        &admin_token,
        "account",
        own_account.as_str(),
        "own-team.bin",
        &own_payload,
        false,
    )
    .await;

    let (status, _, raw) = call_raw(
        &ctx,
        Method::GET,
        &format!(
            "/attachments/{}/content",
            foreign["attachment"]["id"].as_str().unwrap()
        ),
        Some(&manager_token),
        &[("x-forwarded-for".into(), "198.51.100.44".into())],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(reason(&value_of(&raw)), "E_SCOPE");
    assert!(
        scalar_i64(
            &ctx,
            "SELECT COUNT(*) FROM audit_log WHERE action='export' AND entity_type='attachment'
               AND entity_id=?1 AND result='denied'
               AND json_extract(field_changes,'$.ip')='198.51.100.44'",
            &[&foreign["attachment"]["id"].as_str().unwrap().to_string()]
        ) >= 1
    );

    let (status, _, got) = call_raw(
        &ctx,
        Method::GET,
        &format!(
            "/attachments/{}/content",
            own["attachment"]["id"].as_str().unwrap()
        ),
        Some(&manager_token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(got, own_payload);
}

// ---------------------------------------------------------------------------
// 20. F6：新 epoch > last_backup_epoch 不得 purge；水位追平后才 purge
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_epoch_window() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "epoch窗口客户", AccountStatus::Active);
    let token = ctx.token("admin").await;
    let payload = b"EPOCH-WINDOW-CONTENT".to_vec();
    let hash = sha256_hex(&payload);
    let done = upload_full(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "epoch.bin",
        &payload,
        false,
    )
    .await;
    let ref_id = done["attachment"]["id"].as_str().unwrap().to_string();
    let storage_key = done["attachment"]["storage_key"]
        .as_str()
        .unwrap()
        .to_string();
    let blob_path =
        crm_core::files::resolve_storage_path(&ctx.state.blob_root, &storage_key).unwrap();
    assert_eq!(
        delete_attachment(&ctx, &token, &ref_id).await,
        StatusCode::NO_CONTENT
    );
    let old = "2026-01-01T00:00:00Z";
    exec(
        &ctx,
        "UPDATE attachment_ref SET deleted_at=?2 WHERE id=?1",
        &[&ref_id, &old],
    );
    let last_epoch = scalar_i64(&ctx, "SELECT COALESCE(MAX(epoch),0) FROM blob", &[]);
    exec(
        &ctx,
        "UPDATE blob_meta SET value=?1 WHERE key='last_backup_epoch'",
        &[&last_epoch],
    );
    // 新 epoch 高于备份水位 → 不 purge
    exec(
        &ctx,
        "UPDATE blob SET epoch=?2 WHERE content_hash=?1",
        &[&hash, &(last_epoch + 1)],
    );
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/admin/blobs/gc?dry_run=1",
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value_of(&raw)["candidates"], 0, "新 epoch 不得进候选");
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/admin/blobs/gc",
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value_of(&raw)["purged"], 0);
    assert!(blob_path.is_file());

    // 水位追平 → 可 purge
    exec(
        &ctx,
        "UPDATE blob SET epoch=?2 WHERE content_hash=?1",
        &[&hash, &last_epoch],
    );
    let (status, _, raw) = call_raw(
        &ctx,
        Method::POST,
        "/admin/blobs/gc",
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value_of(&raw)["purged"], 1, "{raw:?}");
    assert!(!blob_path.exists());
}

// ---------------------------------------------------------------------------
// 21. F7：since=0 全量快照覆盖迁移前存量（无 change_log 的 ref），游标后不重复
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s9_att2_sync_snapshot_since_zero() {
    let ctx = Ctx::new();
    let admin = ctx.actors.admin.clone();
    let account = ctx.account(&admin, "快照存量客户", AccountStatus::Active);
    let token = ctx.token("admin").await;

    // 先做一次 v1 上传，保证 change_log 有 seq>0（游标可推进）。
    let live = upload_full(
        &ctx,
        &token,
        "account",
        account.as_str(),
        "live.bin",
        b"LIVE-V1-CONTENT",
        false,
    )
    .await;
    let live_ref = live["attachment"]["id"].as_str().unwrap().to_string();

    // 手工插入「迁移前 v0 存量」：E15 + blob + ref，且不写 change_log。
    let legacy_hash = sha256_hex(b"LEGACY-V0-CONTENT");
    let legacy_att = Id::new();
    let legacy_blob = format!("v0-{}", legacy_hash);
    let legacy_key = crm_core::crypto::storage_key_for(&legacy_hash);
    let now = ctx.actors.now.clone();
    exec(
        &ctx,
        "INSERT INTO blob (id,tenant_id,visibility,content_hash,size_bytes,chunk_size,
            chunk_count,storage_key,storage_kind,encryption,key_id,cek_wrap,cek_nonce,kek_id,
            state,ref_count,epoch,created_at,completed_at)
         VALUES (?1,'default','normal',?2,17,4194304,1,?3,'local_blob',
            'aes-256-gcm-v0','legacy',NULL,NULL,NULL,'complete',1,0,?4,?4)",
        &[&legacy_blob, &legacy_hash, &legacy_key, &now],
    );
    exec(
        &ctx,
        "INSERT INTO attachment (id,entity_type,entity_id,file_name,mime,size_bytes,
            content_hash,storage_key,storage_kind,is_internal,ref_count,created_at,created_by,
            updated_at,updated_by,row_version,origin_device_id,tenant_id,blob_id,upload_state)
         VALUES (?1,'account',?2,'legacy-v0.bin','application/octet-stream',17,?3,?4,
            'local_blob',0,1,?5,?6,?5,?6,1,'legacy-dev','default',?7,'complete')",
        &[
            &legacy_att.as_str().to_string(),
            &account.as_str().to_string(),
            &legacy_hash,
            &legacy_key,
            &now,
            &admin.user_id.as_str().to_string(),
            &legacy_blob,
        ],
    );
    exec(
        &ctx,
        "INSERT INTO attachment_ref (id,attachment_id,blob_id,entity_type,entity_id,file_name,
            mime,is_internal,created_at,created_by,updated_at,updated_by,row_version,
            origin_device_id,deleted_at)
         VALUES (?1,?1,?2,'account',?3,'legacy-v0.bin','application/octet-stream',0,?4,?5,?4,?5,1,'legacy-dev',NULL)",
        &[
            &legacy_att.as_str().to_string(),
            &legacy_blob,
            &account.as_str().to_string(),
            &now,
            &admin.user_id.as_str().to_string(),
        ],
    );

    // since=0：全量快照必须同时包含 v1 live 与迁移前存量。
    let (status, _, raw) = call_raw(
        &ctx,
        Method::GET,
        "/sync/attachments?since=0",
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let page = value_of(&raw);
    let changes = page["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2, "快照应含 2 条 live ref：{page}");
    let ids: Vec<&str> = changes
        .iter()
        .map(|c| c["entity_id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&live_ref.as_str()));
    assert!(
        ids.contains(&legacy_att.as_str()),
        "迁移前存量必须出现在 since=0 快照：{page}"
    );
    let cursor = page["next_since"].as_i64().unwrap();
    assert!(cursor > 0);

    // since=新游标：不重复下发。
    let (status, _, raw) = call_raw(
        &ctx,
        Method::GET,
        &format!("/sync/attachments?since={cursor}"),
        Some(&token),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        value_of(&raw)["changes"].as_array().unwrap().is_empty(),
        "游标推进后不得重复快照"
    );
}
