//! S9.B2 附件协议（服务端权威裁决）。
//!
//! 设计依据：`s9/design/attachments.md` §3.1–§3.4 / §4 / §5 / §6。
//! - 分块 v1：header + 每块 AES-256-GCM；CEK 每 blob 随机、KEK 包裹后只存 server DB；
//! - 去重域 `(tenant_id, visibility, content_hash)`；E15 为内容元数据、`attachment_ref` 为实体引用；
//! - 授权只看 ref 的父实体 scope + M6 模块权限；内部附件仅 admin（D7）；
//! - 下载审计复用 E19 `action=export`，审计失败 fail-closed（不返回字节）。
use crate::auth::{self, AuthContext};
use crate::error::{ApiError, ApiResult};
use crate::state::ServerState;
use axum::body::{Body, Bytes};
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use crm_core::crypto::{self, BlobHeader, MasterKey};
use crm_core::files;
use crm_core::foundation::{iso, sha256_hex, AppError, ErrorCode, Id};
use crm_core::models::{Actor, AuditAction, AuditResult, ChangeOp};
use crm_core::rules;
use crm_core::store::{self, Db, WriteCtx};
use futures_util::Stream;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context as TaskContext, Poll};

const TENANT: &str = "default";
const UPLOAD_TTL_SECS: i64 = 24 * 3600;
const GC_GRACE_DAYS: i64 = 7;
const SYNC_PAGE: i64 = 200;
const DISK_RESERVE_BYTES: u64 = 1024 * 1024 * 1024;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

// ---------------------------------------------------------------------------
// 错误与审计助手
// ---------------------------------------------------------------------------

fn api_err(code: ErrorCode, message: impl Into<String>, reason: &'static str) -> ApiError {
    let mut err = ApiError::new(code, message);
    err.0.details = Some(json!({ "reason": reason }));
    err
}

fn app_reason(err: AppError, reason: &'static str) -> ApiError {
    let mut out = ApiError(err);
    if out.0.details.is_none() {
        out.0.details = Some(json!({ "reason": reason }));
    }
    out
}

fn now_plus(state: &ServerState, secs: i64) -> String {
    iso(state.clock.now() + chrono::Duration::seconds(secs))
}

fn client_ip(headers: &HeaderMap) -> String {
    // 说明：axum router 未接 ConnectInfo；审计记录优先取反代头，仅作追溯字段，不参与授权。
    for name in ["x-forwarded-for", "x-real-ip"] {
        if let Some(raw) = headers.get(name).and_then(|v| v.to_str().ok()) {
            let first = raw.split(',').next().unwrap_or("").trim();
            if !first.is_empty() {
                return first.to_string();
            }
        }
    }
    "unknown".into()
}

fn auth_required(state: &ServerState, headers: &HeaderMap) -> ApiResult<AuthContext> {
    let ctx = auth::authenticate(state, headers)?;
    ctx.require_ready()?;
    Ok(ctx)
}

fn write_audit(
    state: &ServerState,
    actor: &Actor,
    action: AuditAction,
    ref_id: &str,
    changes: Value,
    result: AuditResult,
    reason: Option<&str>,
) -> crm_core::foundation::Result<()> {
    let db = state.write().map_err(|e| e.0)?;
    let mut ctx = WriteCtx::new(actor, "M10", action, "attachment", ref_id)
        .at(&state.now())
        .changes(changes);
    ctx.reason = reason.map(str::to_string);
    store::insert_audit(db.conn(), &ctx, result)
}

fn audit_denied_best_effort(
    state: &ServerState,
    actor: &Actor,
    ref_or_entity: &str,
    reason: &str,
    ip: &str,
) {
    let _ = write_audit(
        state,
        actor,
        AuditAction::Create,
        ref_or_entity,
        json!({ "reason": reason, "ip": ip }),
        AuditResult::Denied,
        Some(reason),
    );
}

// ---------------------------------------------------------------------------
// 父实体 scope 解析
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Parent {
    owner_id: Id,
    team_path: String,
}

fn normalize_entity_type(raw: &str) -> ApiResult<&'static str> {
    match raw {
        "account" => Ok("account"),
        "contact" => Ok("contact"),
        "opportunity" => Ok("opportunity"),
        "contract" => Ok("contract"),
        "activity" => Ok("activity"),
        _ => Err(api_err(
            ErrorCode::Validation,
            "E_ENTITY：不支持的附件父实体类型",
            "E_ENTITY",
        )),
    }
}

fn owner_team_of_account(
    conn: &Connection,
    account_id: &str,
) -> crm_core::foundation::Result<Option<(Id, Id)>> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT owner_id, team_id FROM account WHERE id=?1 AND deleted_at IS NULL",
            [account_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match row {
        Some((owner, team)) => Ok(Some((
            Id::from_str_checked(&owner)?,
            Id::from_str_checked(&team)?,
        ))),
        None => Ok(None),
    }
}

fn parent_for(
    conn: &Connection,
    entity_type: &str,
    entity_id: &Id,
) -> crm_core::foundation::Result<Option<Parent>> {
    let (owner_id, team_id) = match entity_type {
        "account" => match owner_team_of_account(conn, entity_id.as_str())? {
            Some(v) => v,
            None => return Ok(None),
        },
        "opportunity" => {
            let row: Option<(String, String)> = conn
                .query_row(
                    "SELECT owner_id, team_id FROM opportunity WHERE id=?1 AND deleted_at IS NULL",
                    [entity_id.as_str()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            match row {
                Some((owner, team)) => {
                    (Id::from_str_checked(&owner)?, Id::from_str_checked(&team)?)
                }
                None => return Ok(None),
            }
        }
        "contact" | "contract" | "activity" => {
            let table = entity_type;
            let account_id: Option<String> = conn
                .query_row(
                    &format!("SELECT account_id FROM {table} WHERE id=?1 AND deleted_at IS NULL"),
                    [entity_id.as_str()],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(account_id) = account_id else {
                return Ok(None);
            };
            match owner_team_of_account(conn, &account_id)? {
                Some(v) => v,
                None => return Ok(None),
            }
        }
        _ => {
            return Err(AppError::validation("E_ENTITY：不支持的附件父实体类型"));
        }
    };
    let team_path = store::team_path(conn, &team_id)?;
    Ok(Some(Parent {
        owner_id,
        team_path,
    }))
}

fn require_module(actor: &Actor, op: char) -> ApiResult<()> {
    if !rules::role_can(actor.role, "M6", op) {
        return Err(api_err(
            ErrorCode::Denied,
            "E_MODULE：角色无附件模块权限",
            "E_MODULE",
        ));
    }
    Ok(())
}

fn internal_allowed(actor: &Actor) -> bool {
    actor.is_admin()
}

fn require_internal(actor: &Actor, is_internal: bool) -> ApiResult<()> {
    if is_internal && !internal_allowed(actor) {
        return Err(api_err(
            ErrorCode::Denied,
            "E_INTERNAL_ATTACHMENT：内部附件仅 admin 可见",
            "E_INTERNAL_ATTACHMENT",
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 旧 `/blob` 路由门禁（B2 起与 `/attachments/:id/content` 同判，B3 后整段 410）
// ---------------------------------------------------------------------------

/// 对外暴露审计用客户端 IP（`http.rs` 旧路由复用同一口径）。
pub fn audit_ip(headers: &HeaderMap) -> String {
    client_ip(headers)
}

pub struct LegacyDownloadMeta {
    pub content_hash: String,
    pub storage_key: String,
    pub size_bytes: i64,
    pub is_internal: bool,
}

/// 旧路由的父实体门禁：内部附件 admin-only + M6 模块位 + 父实体 scope。
///
/// 失败统一 403（`E_INTERNAL_ATTACHMENT` / `E_MODULE` / `E_SCOPE`）；父实体不可解析
/// 也按 scope 拒绝，避免旧路由成为实体存在性探测面。
async fn legacy_authorize(
    state: &ServerState,
    actor: &Actor,
    entity_type: &str,
    entity_id: &Id,
    is_internal: bool,
    op: char,
) -> ApiResult<()> {
    require_internal(actor, is_internal)?;
    require_module(actor, op)?;
    let db = state.read().await?;
    let parent = parent_for(db.conn(), entity_type, entity_id)
        .map_err(|_| api_err(ErrorCode::Denied, "E_SCOPE：父实体不可解析", "E_SCOPE"))?
        .ok_or_else(|| {
            api_err(
                ErrorCode::Denied,
                "E_SCOPE：父实体不存在或不可见",
                "E_SCOPE",
            )
        })?;
    if !rules::scope_allows(actor, &parent.owner_id, &parent.team_path) {
        return Err(api_err(
            ErrorCode::Denied,
            "E_SCOPE：父实体不在当前用户数据范围内",
            "E_SCOPE",
        ));
    }
    Ok(())
}

fn legacy_denied(
    state: &ServerState,
    actor: &Actor,
    action: AuditAction,
    audit_entity_id: &str,
    err: &ApiError,
    ip: &str,
) {
    let reason = err
        .0
        .details
        .as_ref()
        .and_then(|d| d.get("reason"))
        .and_then(|v| v.as_str())
        .unwrap_or("E_SCOPE")
        .to_string();
    let _ = write_audit(
        state,
        actor,
        action,
        audit_entity_id,
        json!({ "ip": ip, "reason": reason }),
        AuditResult::Denied,
        Some(&reason),
    );
}

/// 旧 `POST /blob` 上传前门禁；被拒时写 E19 denied（entity_id=父实体 id）。
pub async fn legacy_gate_upload(
    state: &ServerState,
    actor: &Actor,
    entity_type: &str,
    entity_id: &Id,
    is_internal: bool,
    ip: &str,
) -> ApiResult<()> {
    match legacy_authorize(state, actor, entity_type, entity_id, is_internal, 'C').await {
        Ok(()) => Ok(()),
        Err(err) => {
            legacy_denied(
                state,
                actor,
                AuditAction::Create,
                entity_id.as_str(),
                &err,
                ip,
            );
            Err(err)
        }
    }
}

/// 旧 `GET /blob/:id` 下载门禁：读 E15 的 `entity_type/entity_id` 后按父实体同判。
/// 被拒写 E19 denied（entity_id=E15 id，action=export）。
pub async fn legacy_gate_download(
    state: &ServerState,
    actor: &Actor,
    attachment_id: &Id,
    ip: &str,
) -> ApiResult<LegacyDownloadMeta> {
    let row = {
        let db = state.read().await?;
        db.conn()
            .query_row(
                "SELECT entity_type, entity_id, is_internal, content_hash, storage_key, size_bytes
                 FROM attachment WHERE id=?1 AND deleted_at IS NULL",
                [attachment_id.as_str()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                },
            )
            .optional()?
    };
    let Some((entity_type, entity_id, internal, content_hash, storage_key, size_bytes)) = row
    else {
        return Err(api_err(
            ErrorCode::NotFound,
            "E_NO_ATTACHMENT：附件不存在",
            "E_NO_ATTACHMENT",
        ));
    };
    let parent_id = Id::from_str_checked(&entity_id);
    let authorized: ApiResult<()> = match parent_id {
        Ok(parent_id) => {
            legacy_authorize(state, actor, &entity_type, &parent_id, internal != 0, 'R').await
        }
        Err(_) => Err(api_err(
            ErrorCode::Denied,
            "E_SCOPE：父实体 id 非法",
            "E_SCOPE",
        )),
    };
    if let Err(err) = authorized {
        legacy_denied(
            state,
            actor,
            AuditAction::Export,
            attachment_id.as_str(),
            &err,
            ip,
        );
        return Err(err);
    }
    Ok(LegacyDownloadMeta {
        content_hash,
        storage_key,
        size_bytes,
        is_internal: internal != 0,
    })
}

/// 旧上传成功后的 E19 create（entity_id=E15 id）。
pub fn legacy_audit_created(
    state: &ServerState,
    actor: &Actor,
    attachment_id: &Id,
    content_hash: &str,
    storage_key: &str,
    size_bytes: i64,
    is_internal: bool,
    ip: &str,
) -> ApiResult<()> {
    write_audit(
        state,
        actor,
        AuditAction::Create,
        attachment_id.as_str(),
        json!({
            "content_hash": content_hash,
            "storage_key": storage_key,
            "size": size_bytes,
            "size_bytes": size_bytes,
            "is_internal": is_internal,
            "ip": ip,
        }),
        AuditResult::Success,
        None,
    )
    .map_err(|e| {
        api_err(
            ErrorCode::Internal,
            format!("E_AUDIT_UNAVAILABLE：{}", e.message),
            "E_AUDIT_UNAVAILABLE",
        )
    })
}

/// 旧下载成功后的 E19 export（fail-closed：调用方必须先写审计再取字节）。
pub fn legacy_audit_export(
    state: &ServerState,
    actor: &Actor,
    attachment_id: &Id,
    meta: &LegacyDownloadMeta,
    ip: &str,
) -> ApiResult<()> {
    write_audit(
        state,
        actor,
        AuditAction::Export,
        attachment_id.as_str(),
        json!({
            "content_hash": meta.content_hash,
            "storage_key": meta.storage_key,
            "bytes": meta.size_bytes,
            "is_internal": meta.is_internal,
            "ip": ip,
        }),
        AuditResult::Success,
        None,
    )
    .map_err(|e| {
        api_err(
            ErrorCode::Internal,
            format!("E_AUDIT_UNAVAILABLE：{}", e.message),
            "E_AUDIT_UNAVAILABLE",
        )
    })
}

// ---------------------------------------------------------------------------
// 密钥（KEK / CEK）
// ---------------------------------------------------------------------------

fn ensure_active_kek(
    conn: &Connection,
    master: &MasterKey,
    now: &str,
) -> crm_core::foundation::Result<(String, [u8; 32])> {
    let row: Option<(String, Vec<u8>, Vec<u8>)> = conn
        .query_row(
            "SELECT id, wrap_nonce, wrapped_by_master FROM blob_kek WHERE state='active'
             ORDER BY created_at DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if let Some((id, nonce, wrapped)) = row {
        let kek = crypto::open_key(&master.0, &nonce, &wrapped, &crypto::kek_wrap_aad(&id))
            .map_err(|e| app_reason(e, "E_KEY_UNAVAILABLE").0)?;
        return Ok((id, kek));
    }
    let id = Id::new().to_string();
    let kek = crypto::generate_kek();
    let (wrapped, nonce) = crypto::seal_key(&master.0, &kek, &crypto::kek_wrap_aad(&id))?;
    conn.execute(
        "INSERT INTO blob_kek (id, wrap_nonce, wrapped_by_master, state, created_at)
         VALUES (?1, ?2, ?3, 'active', ?4)",
        params![id, nonce.to_vec(), wrapped, now],
    )?;
    Ok((id, kek))
}

fn load_kek(
    conn: &Connection,
    master: &MasterKey,
    kek_id: &str,
) -> crm_core::foundation::Result<[u8; 32]> {
    let row: Option<(Vec<u8>, Vec<u8>)> = conn
        .query_row(
            "SELECT wrap_nonce, wrapped_by_master FROM blob_kek WHERE id=?1",
            [kek_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (nonce, wrapped) =
        row.ok_or_else(|| AppError::internal("E_KEY_UNAVAILABLE：KEK 不存在或已丢失"))?;
    crypto::open_key(&master.0, &nonce, &wrapped, &crypto::kek_wrap_aad(kek_id))
        .map_err(|_| AppError::internal("E_KEY_UNAVAILABLE：KEK 解包失败"))
}

// ---------------------------------------------------------------------------
// 磁盘 / 配额
// ---------------------------------------------------------------------------

#[cfg(unix)]
fn disk_free_bytes(path: &Path) -> Option<u64> {
    let out = std::process::Command::new("df")
        .arg("-kP")
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().nth(1)?;
    let fields: Vec<&str> = line.split_whitespace().collect();
    fields.get(3)?.parse::<u64>().ok().map(|k| k * 1024)
}

#[cfg(not(unix))]
fn disk_free_bytes(_path: &Path) -> Option<u64> {
    None
}

fn check_quota(
    conn: &Connection,
    state: &ServerState,
    actor: &Actor,
    size: i64,
) -> crm_core::foundation::Result<()> {
    let tenant_quota = store::get_i64(
        conn,
        "SELECT value FROM blob_meta WHERE key='tenant_quota_bytes'",
        [],
    )?;
    let user_quota = store::get_i64(
        conn,
        "SELECT value FROM blob_meta WHERE key='user_quota_bytes'",
        [],
    )?;
    let live_blob_bytes = store::get_i64(
        conn,
        "SELECT COALESCE(SUM(size_bytes),0) FROM blob WHERE purged_at IS NULL",
        [],
    )?;
    let reserved = store::get_i64(
        conn,
        "SELECT COALESCE(SUM(size_bytes),0) FROM blob_upload
         WHERE state IN ('pending','uploading','verifying','hash_mismatch')",
        [],
    )?;
    if live_blob_bytes + reserved + size > tenant_quota {
        return Err(AppError::conflict("E_QUOTA_EXCEEDED：租户附件配额不足"));
    }
    let user_blob_bytes = store::get_i64(
        conn,
        "SELECT COALESCE(SUM(b.size_bytes),0) FROM blob b WHERE b.purged_at IS NULL
           AND EXISTS (SELECT 1 FROM attachment_ref r WHERE r.blob_id=b.id
                       AND r.created_by=?1 AND r.deleted_at IS NULL)",
        [actor.user_id.as_str()],
    )?;
    let user_reserved = store::get_i64(
        conn,
        "SELECT COALESCE(SUM(size_bytes),0) FROM blob_upload
         WHERE actor_id=?1 AND state IN ('pending','uploading','verifying','hash_mismatch')",
        [actor.user_id.as_str()],
    )?;
    if user_blob_bytes + user_reserved + size > user_quota {
        return Err(AppError::conflict("E_QUOTA_EXCEEDED：用户附件配额不足"));
    }
    if let Some(free) = disk_free_bytes(&state.blob_root) {
        if free < size as u64 + DISK_RESERVE_BYTES {
            return Err(AppError::conflict("E_DISK_FULL：磁盘空间不足"));
        }
    }
    Ok(())
}

fn is_safe_file_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 255
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.contains('\0')
        && !Path::new(trimmed).is_absolute()
}

// ---------------------------------------------------------------------------
// 文件 I/O
// ---------------------------------------------------------------------------

fn write_key_atomic(
    root: &Path,
    storage_key: &str,
    bytes: &[u8],
) -> crm_core::foundation::Result<()> {
    let path = files::resolve_storage_path(root, storage_key)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::internal(format!("创建附件目录失败：{e}")))?;
    }
    let tmp = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        TMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, &path)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(AppError::internal(format!("写入附件失败：{e}")));
    }
    Ok(())
}

fn remove_key(root: &Path, storage_key: &str) -> crm_core::foundation::Result<()> {
    let path = files::resolve_storage_path(root, storage_key)?;
    match fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(AppError::internal(format!("删除附件失败：{e}"))),
    }
    Ok(())
}

fn remove_dir_if_exists(root: &Path, storage_key: &str) {
    if let Ok(path) = files::resolve_storage_path(root, storage_key) {
        let _ = fs::remove_dir_all(path);
    }
}

// ---------------------------------------------------------------------------
// 上传会话
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct InitRequest {
    pub content_hash: String,
    pub size_bytes: i64,
    pub file_name: String,
    #[serde(default)]
    pub mime: Option<String>,
    pub entity_type: String,
    pub entity_id: String,
    #[serde(default)]
    pub is_internal: bool,
}

fn chunk_count_for(size: i64) -> i64 {
    if size <= 0 {
        1
    } else {
        (size + crypto::BLOB_CHUNK_SIZE as i64 - 1) / crypto::BLOB_CHUNK_SIZE as i64
    }
}

struct UploadRow {
    id: String,
    actor_id: String,
    tenant_id: String,
    visibility: String,
    content_hash: String,
    size_bytes: i64,
    chunk_size: i64,
    chunk_count: i64,
    key_id: String,
    cek_wrap: Vec<u8>,
    cek_nonce: Vec<u8>,
    kek_id: String,
    entity_type: String,
    entity_id: String,
    file_name: String,
    mime: String,
    is_internal: i64,
    state: String,
    expires_at: String,
    created_at: String,
    blob_id: Option<String>,
}

fn load_upload(
    conn: &Connection,
    upload_id: &str,
) -> crm_core::foundation::Result<Option<UploadRow>> {
    Ok(conn
        .query_row(
            "SELECT id, actor_id, tenant_id, visibility, content_hash, size_bytes, chunk_size,
                    chunk_count, key_id, cek_wrap, cek_nonce, kek_id, entity_type, entity_id,
                    file_name, mime, is_internal, state, expires_at, created_at, blob_id
             FROM blob_upload WHERE id=?1",
            [upload_id],
            |r| {
                Ok(UploadRow {
                    id: r.get(0)?,
                    actor_id: r.get(1)?,
                    tenant_id: r.get(2)?,
                    visibility: r.get(3)?,
                    content_hash: r.get(4)?,
                    size_bytes: r.get(5)?,
                    chunk_size: r.get(6)?,
                    chunk_count: r.get(7)?,
                    key_id: r.get(8)?,
                    cek_wrap: r.get(9)?,
                    cek_nonce: r.get(10)?,
                    kek_id: r.get(11)?,
                    entity_type: r.get(12)?,
                    entity_id: r.get(13)?,
                    file_name: r.get(14)?,
                    mime: r.get(15)?,
                    is_internal: r.get(16)?,
                    state: r.get(17)?,
                    expires_at: r.get(18)?,
                    created_at: r.get(19)?,
                    blob_id: r.get(20)?,
                })
            },
        )
        .optional()?)
}

fn upload_header(upload: &UploadRow) -> crm_core::foundation::Result<BlobHeader> {
    BlobHeader::new(
        &upload.visibility,
        upload.chunk_size as u32,
        upload.chunk_count as u32,
        upload.size_bytes as u64,
        crypto::blob_id_bytes(&upload.id)?,
        crypto::key_id_bytes(&upload.key_id)?,
        crypto::nonce_prefix_for(&upload.id),
        crypto::content_hash_bytes(&upload.content_hash)?,
    )
}

fn upload_cek(
    conn: &Connection,
    state: &ServerState,
    upload: &UploadRow,
) -> crm_core::foundation::Result<[u8; 32]> {
    let kek = load_kek(conn, &state.key, &upload.kek_id)?;
    crypto::unwrap_cek(
        &kek,
        &upload.cek_wrap,
        &upload.cek_nonce,
        &upload.id,
        &upload.tenant_id,
        &upload.visibility,
        &upload.content_hash,
    )
    .map_err(|_| AppError::internal("E_KEY_UNAVAILABLE：CEK 解包失败"))
}

fn received_chunks(conn: &Connection, upload_id: &str) -> crm_core::foundation::Result<Vec<u32>> {
    let mut stmt = conn.prepare("SELECT idx FROM blob_chunk WHERE upload_id=?1 ORDER BY idx")?;
    let rows = stmt.query_map([upload_id], |r| r.get::<_, i64>(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row? as u32);
    }
    Ok(out)
}

fn upload_status_json(
    conn: &Connection,
    upload: &UploadRow,
) -> crm_core::foundation::Result<Value> {
    let received = received_chunks(conn, &upload.id)?;
    let missing: Vec<u32> = (0..upload.chunk_count as u32)
        .filter(|idx| !received.contains(idx))
        .collect();
    Ok(json!({
        "upload_id": upload.id,
        "received": received,
        "missing": missing,
        "expires_at": upload.expires_at,
        "state": upload.state,
        "chunk_size": upload.chunk_size,
        "chunk_count": upload.chunk_count,
        "size_bytes": upload.size_bytes,
        "content_hash": upload.content_hash,
    }))
}

fn expire_upload(
    conn: &Connection,
    upload: &UploadRow,
    now: &str,
) -> crm_core::foundation::Result<()> {
    conn.execute(
        "UPDATE blob_upload SET state='expired', updated_at=?2, last_error='expired' WHERE id=?1",
        params![upload.id, now],
    )?;
    conn.execute("DELETE FROM blob_chunk WHERE upload_id=?1", [&upload.id])?;
    Ok(())
}

// ---------------------------------------------------------------------------
// POST /blobs/init
// ---------------------------------------------------------------------------

pub async fn init(
    State(state): State<ServerState>,
    headers: HeaderMap,
    axum::Json(req): axum::Json<InitRequest>,
) -> ApiResult<(StatusCode, axum::Json<Value>)> {
    let ctx = auth_required(&state, &headers)?;
    let actor = ctx.actor.clone();
    let ip = client_ip(&headers);

    let hash = req.content_hash.trim().to_lowercase();
    if crypto::content_hash_bytes(&hash).is_err() {
        return Err(api_err(
            ErrorCode::Validation,
            "E_HASH_FORMAT：content_hash 必须是 64 位 hex",
            "E_HASH_FORMAT",
        ));
    }
    let size = req.size_bytes;
    if size < 0 {
        return Err(api_err(
            ErrorCode::Validation,
            "E_SIZE：size_bytes 不能为负",
            "E_SIZE",
        ));
    }
    if size as u64 > crypto::BLOB_MAX_BYTES {
        return Err(api_err(
            ErrorCode::Validation,
            "E_FILE_TOO_LARGE：单文件上限 200 MB",
            "E_FILE_TOO_LARGE",
        ));
    }
    if !is_safe_file_name(&req.file_name) {
        return Err(api_err(
            ErrorCode::Validation,
            "E_ENTITY：文件名非法（K1 禁止路径）",
            "E_ENTITY",
        ));
    }
    let entity_type = normalize_entity_type(req.entity_type.trim())?;
    let entity_id = Id::from_str_checked(req.entity_id.trim()).map_err(|_| {
        api_err(
            ErrorCode::Validation,
            "E_ENTITY：entity_id 非法",
            "E_ENTITY",
        )
    })?;
    let mime = req
        .mime
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| "application/octet-stream".into());
    let is_internal = req.is_internal;
    if is_internal && !internal_allowed(&actor) {
        audit_denied_best_effort(
            &state,
            &actor,
            entity_id.as_str(),
            "E_INTERNAL_ATTACHMENT",
            &ip,
        );
        return Err(api_err(
            ErrorCode::Denied,
            "E_INTERNAL_ATTACHMENT：内部附件仅 admin 可上传",
            "E_INTERNAL_ATTACHMENT",
        ));
    }

    let now = state.now();
    let mut db = state.write()?;
    if let Err(err) = require_module(&actor, 'C') {
        drop(db);
        audit_denied_best_effort(&state, &actor, entity_id.as_str(), "E_MODULE", &ip);
        return Err(err);
    }
    let parent = match parent_for(db.conn(), entity_type, &entity_id) {
        Ok(Some(p)) => p,
        Ok(None) => {
            return Err(api_err(
                ErrorCode::Validation,
                "E_ENTITY：父实体不存在",
                "E_ENTITY",
            ))
        }
        Err(e) => return Err(app_reason(e, "E_ENTITY")),
    };
    if !rules::scope_allows(&actor, &parent.owner_id, &parent.team_path) {
        drop(db);
        audit_denied_best_effort(&state, &actor, entity_id.as_str(), "E_SCOPE", &ip);
        return Err(api_err(
            ErrorCode::Denied,
            "E_SCOPE：父实体不在当前用户数据范围内",
            "E_SCOPE",
        ));
    }

    // 幂等：完全相同的活跃会话直接复用。
    let existing: Option<(String, i64, i64, String)> = db
        .conn()
        .query_row(
            "SELECT id, chunk_size, chunk_count, expires_at FROM blob_upload
             WHERE actor_id=?1 AND entity_type=?2 AND entity_id=?3 AND file_name=?4
               AND mime=?5 AND size_bytes=?6 AND visibility=?7 AND content_hash=?8
               AND state IN ('pending','uploading','verifying') AND expires_at > ?9
             ORDER BY created_at DESC LIMIT 1",
            params![
                actor.user_id.as_str(),
                entity_type,
                entity_id.as_str(),
                req.file_name.trim(),
                mime,
                size,
                if is_internal { "internal" } else { "normal" },
                hash,
                now
            ],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    if let Some((upload_id, chunk_size, chunk_count, expires_at)) = existing {
        return Ok((
            StatusCode::CREATED,
            axum::Json(json!({
                "upload_id": upload_id,
                "chunk_size": chunk_size,
                "chunk_count": chunk_count,
                "expires_at": expires_at,
                "received": received_chunks(db.conn(), &{
                    let id = upload_id.clone();
                    id
                })?,
            })),
        ));
    }

    if let Err(e) = check_quota(db.conn(), &state, &actor, size) {
        return Err(app_reason(e, "E_QUOTA_EXCEEDED"));
    }

    let (kek_id, kek) = ensure_active_kek(db.conn(), &state.key, &now)?;
    let upload_id = Id::new();
    let cek = crypto::generate_cek();
    let (key_id_raw, key_id_hex) = crypto::generate_key_id();
    let visibility = if is_internal { "internal" } else { "normal" };
    let (cek_wrap, cek_nonce) =
        crypto::wrap_cek(&kek, &cek, upload_id.as_str(), TENANT, visibility, &hash)?;
    let _ = key_id_raw;
    let chunk_size = crypto::BLOB_CHUNK_SIZE as i64;
    let chunk_count = chunk_count_for(size);
    let expires_at = now_plus(&state, UPLOAD_TTL_SECS);
    db.conn().execute(
        "INSERT INTO blob_upload (id, blob_id, tenant_id, actor_id, visibility, content_hash,
            size_bytes, chunk_size, chunk_count, received_chunks, received_bytes, key_id,
            cek_wrap, cek_nonce, kek_id, entity_type, entity_id, file_name, mime, is_internal,
            state, expires_at, created_at, updated_at)
         VALUES (?1, NULL, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 0, ?9, ?10, ?11, ?12,
                 ?13, ?14, ?15, ?16, ?17, 'pending', ?18, ?19, ?19)",
        params![
            upload_id.as_str(),
            TENANT,
            actor.user_id.as_str(),
            visibility,
            hash,
            size,
            chunk_size,
            chunk_count,
            key_id_hex,
            cek_wrap,
            cek_nonce.to_vec(),
            kek_id,
            entity_type,
            entity_id.as_str(),
            req.file_name.trim(),
            mime,
            is_internal as i64,
            expires_at,
            now
        ],
    )?;
    Ok((
        StatusCode::CREATED,
        axum::Json(json!({
            "upload_id": upload_id.as_str(),
            "chunk_size": chunk_size,
            "chunk_count": chunk_count,
            "expires_at": expires_at,
            "received": [],
        })),
    ))
}

// ---------------------------------------------------------------------------
// GET /blobs/uploads/:id , DELETE /blobs/uploads/:id
// ---------------------------------------------------------------------------

pub async fn upload_status(
    State(state): State<ServerState>,
    headers: HeaderMap,
    UrlPath(upload_id): UrlPath<String>,
) -> ApiResult<axum::Json<Value>> {
    let ctx = auth_required(&state, &headers)?;
    let now = state.now();
    let mut db = state.write()?;
    let upload = load_upload(db.conn(), &upload_id)?.ok_or_else(|| {
        api_err(
            ErrorCode::NotFound,
            "E_NO_SESSION：上传会话不存在",
            "E_NO_SESSION",
        )
    })?;
    if upload.actor_id != ctx.actor.user_id.as_str() {
        return Err(api_err(
            ErrorCode::Denied,
            "E_SCOPE：上传会话不属于当前用户",
            "E_SCOPE",
        ));
    }
    if upload.expires_at <= now
        && !matches!(upload.state.as_str(), "complete" | "aborted" | "expired")
    {
        expire_upload(db.conn(), &upload, &now)?;
        remove_dir_if_exists(&state.blob_root, &files::session_dir_key(&upload.id));
        return Err(api_err(
            ErrorCode::NotFound,
            "E_NO_SESSION：上传会话已过期",
            "E_NO_SESSION",
        ));
    }
    Ok(axum::Json(upload_status_json(db.conn(), &upload)?))
}

pub async fn cancel_upload(
    State(state): State<ServerState>,
    headers: HeaderMap,
    UrlPath(upload_id): UrlPath<String>,
) -> ApiResult<StatusCode> {
    let ctx = auth_required(&state, &headers)?;
    let now = state.now();
    let mut db = state.write()?;
    let upload = load_upload(db.conn(), &upload_id)?.ok_or_else(|| {
        api_err(
            ErrorCode::NotFound,
            "E_NO_SESSION：上传会话不存在",
            "E_NO_SESSION",
        )
    })?;
    if upload.actor_id != ctx.actor.user_id.as_str() {
        return Err(api_err(
            ErrorCode::Denied,
            "E_SCOPE：上传会话不属于当前用户",
            "E_SCOPE",
        ));
    }
    if upload.state == "complete" {
        return Err(api_err(
            ErrorCode::Conflict,
            "E_SESSION_STATE：会话已完成，不能取消",
            "E_SESSION_STATE",
        ));
    }
    db.conn().execute(
        "UPDATE blob_upload SET state='aborted', updated_at=?2, last_error='aborted' WHERE id=?1",
        params![upload.id, now],
    )?;
    db.conn()
        .execute("DELETE FROM blob_chunk WHERE upload_id=?1", [&upload.id])?;
    remove_dir_if_exists(&state.blob_root, &files::session_dir_key(&upload.id));
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// PUT /blobs/uploads/:id/chunks/:idx
// ---------------------------------------------------------------------------

fn parse_content_range(raw: &str) -> Option<(u64, u64, u64)> {
    let rest = raw.trim().strip_prefix("bytes ")?;
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start = start.trim().parse::<u64>().ok()?;
    let end = end.trim().parse::<u64>().ok()?;
    let total = total.trim().parse::<u64>().ok()?;
    Some((start, end, total))
}

pub async fn put_chunk(
    State(state): State<ServerState>,
    headers: HeaderMap,
    UrlPath((upload_id, idx_raw)): UrlPath<(String, String)>,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<StatusCode> {
    // F8：超过 `DefaultBodyLimit` 时 axum 默认直接 413；这里捕获 rejection 并映射到
    // 既有 422 错误码（ATT-52：不新增顶层状态码）。
    let body = body.map_err(|_| {
        api_err(
            ErrorCode::Validation,
            "E_FILE_TOO_LARGE：单块请求体超过 4 MiB 上限",
            "E_FILE_TOO_LARGE",
        )
    })?;
    let ctx = auth_required(&state, &headers)?;
    let actor = ctx.actor.clone();
    let now = state.now();
    let mut db = state.write()?;
    let upload = load_upload(db.conn(), &upload_id)?.ok_or_else(|| {
        api_err(
            ErrorCode::NotFound,
            "E_NO_SESSION：上传会话不存在",
            "E_NO_SESSION",
        )
    })?;
    if upload.actor_id != actor.user_id.as_str() {
        return Err(api_err(
            ErrorCode::Denied,
            "E_SCOPE：上传会话不属于当前用户",
            "E_SCOPE",
        ));
    }
    if upload.expires_at <= now
        && !matches!(upload.state.as_str(), "complete" | "aborted" | "expired")
    {
        expire_upload(db.conn(), &upload, &now)?;
        remove_dir_if_exists(&state.blob_root, &files::session_dir_key(&upload.id));
        return Err(api_err(
            ErrorCode::NotFound,
            "E_NO_SESSION：上传会话已过期",
            "E_NO_SESSION",
        ));
    }
    if upload.state == "complete" {
        return Err(api_err(
            ErrorCode::Conflict,
            "E_SESSION_STATE：会话已完成",
            "E_SESSION_STATE",
        ));
    }
    if matches!(upload.state.as_str(), "aborted" | "expired") {
        return Err(api_err(
            ErrorCode::NotFound,
            "E_NO_SESSION：会话已结束",
            "E_NO_SESSION",
        ));
    }
    let idx: u32 = idx_raw.parse().map_err(|_| {
        api_err(
            ErrorCode::Validation,
            "E_CHUNK_INDEX：块序号非法",
            "E_CHUNK_INDEX",
        )
    })?;
    if idx as i64 >= upload.chunk_count {
        return Err(api_err(
            ErrorCode::Validation,
            "E_CHUNK_INDEX：块序号越界",
            "E_CHUNK_INDEX",
        ));
    }
    let offset = idx as i64 * upload.chunk_size;
    let expected_len = (upload.size_bytes - offset).min(upload.chunk_size).max(0);
    let range_raw = headers
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| {
            api_err(
                ErrorCode::Validation,
                "E_CHUNK_INDEX：缺少 Content-Range",
                "E_CHUNK_INDEX",
            )
        })?;
    let (start, end, total) = parse_content_range(range_raw).ok_or_else(|| {
        api_err(
            ErrorCode::Validation,
            "E_CHUNK_INDEX：Content-Range 格式错误",
            "E_CHUNK_INDEX",
        )
    })?;
    let expected_end = if expected_len == 0 {
        0
    } else {
        (offset + expected_len - 1) as u64
    };
    if total != upload.size_bytes as u64
        || start != offset as u64
        || end != expected_end
        || body.len() as i64 != expected_len
    {
        return Err(api_err(
            ErrorCode::Validation,
            "E_CHUNK_INDEX：Content-Range / 块长度不匹配",
            "E_CHUNK_INDEX",
        ));
    }
    let declared_sha = headers
        .get("x-chunk-sha256")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_lowercase())
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| {
            api_err(
                ErrorCode::Validation,
                "E_CHUNK_INDEX：缺少/非法 X-Chunk-SHA256",
                "E_CHUNK_INDEX",
            )
        })?;
    let actual_sha = sha256_hex(&body);
    if declared_sha != actual_sha {
        return Err(api_err(
            ErrorCode::Validation,
            "E_HASH_MISMATCH：块 SHA-256 不符",
            "E_HASH_MISMATCH",
        ));
    }
    let existing: Option<String> = db
        .conn()
        .query_row(
            "SELECT sha256 FROM blob_chunk WHERE upload_id=?1 AND idx=?2",
            params![upload.id, idx as i64],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(prev_sha) = existing {
        if prev_sha == declared_sha {
            return Ok(StatusCode::NO_CONTENT);
        }
        return Err(api_err(
            ErrorCode::Conflict,
            "E_CHUNK_CONFLICT：同序号块内容不同",
            "E_CHUNK_CONFLICT",
        ));
    }

    let cek = upload_cek(db.conn(), &state, &upload)?;
    let blob_header = upload_header(&upload)?;
    let cipher = crypto::seal_chunk(&cek, &blob_header, idx, offset as u64, &body)?;
    let cipher_sha = sha256_hex(&cipher);
    write_key_atomic(
        &state.blob_root,
        &files::session_part_key(&upload.id, idx),
        &cipher,
    )?;

    let tx = db.conn_mut().transaction()?;
    tx.execute(
        "INSERT INTO blob_chunk (upload_id, idx, offset, len, sha256, cipher_sha256, received_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            upload.id,
            idx as i64,
            offset,
            expected_len,
            declared_sha,
            cipher_sha,
            now
        ],
    )?;
    tx.execute(
        "UPDATE blob_upload SET state='uploading',
            received_chunks=(SELECT COUNT(*) FROM blob_chunk WHERE upload_id=?1),
            received_bytes=(SELECT COALESCE(SUM(len),0) FROM blob_chunk WHERE upload_id=?1),
            updated_at=?2
         WHERE id=?1",
        params![upload.id, now],
    )?;
    tx.commit()?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// POST /blobs/uploads/:id/complete
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct RefView {
    id: String,
    attachment_id: String,
    blob_id: String,
    entity_type: String,
    entity_id: String,
    file_name: String,
    mime: String,
    is_internal: bool,
    row_version: i64,
    size_bytes: i64,
    content_hash: String,
    storage_key: String,
    storage_kind: String,
    ref_count: i64,
    created_at: String,
    created_by: String,
    updated_at: String,
    updated_by: String,
    deleted_at: Option<String>,
}

impl RefView {
    fn payload(&self) -> Value {
        json!({
            "id": self.id,
            "attachment_id": self.attachment_id,
            "content_id": self.attachment_id,
            "blob_id": self.blob_id,
            "entity_type": self.entity_type,
            "entity_id": self.entity_id,
            "file_name": self.file_name,
            "mime": self.mime,
            "size_bytes": self.size_bytes,
            "content_hash": self.content_hash,
            "storage_key": self.storage_key,
            "storage_kind": self.storage_kind,
            "is_internal": self.is_internal,
            "ref_count": self.ref_count,
            "created_at": self.created_at,
            "created_by": self.created_by,
            "updated_at": self.updated_at,
            "updated_by": self.updated_by,
            "row_version": self.row_version,
            "deleted_at": self.deleted_at,
        })
    }
}

fn load_ref_view(conn: &Connection, ref_id: &str) -> crm_core::foundation::Result<Option<RefView>> {
    Ok(conn
        .query_row(
            "SELECT r.id, r.attachment_id, r.blob_id, r.entity_type, r.entity_id, r.file_name,
                    r.mime, r.is_internal, r.row_version, b.size_bytes, b.content_hash,
                    b.storage_key, b.storage_kind, b.ref_count, r.created_at, r.created_by,
                    r.updated_at, r.updated_by, r.deleted_at
             FROM attachment_ref r JOIN blob b ON b.id=r.blob_id
             WHERE r.id=?1 AND r.deleted_at IS NULL",
            [ref_id],
            |r| {
                Ok(RefView {
                    id: r.get(0)?,
                    attachment_id: r.get(1)?,
                    blob_id: r.get(2)?,
                    entity_type: r.get(3)?,
                    entity_id: r.get(4)?,
                    file_name: r.get(5)?,
                    mime: r.get(6)?,
                    is_internal: r.get::<_, i64>(7)? != 0,
                    row_version: r.get(8)?,
                    size_bytes: r.get(9)?,
                    content_hash: r.get(10)?,
                    storage_key: r.get(11)?,
                    storage_kind: r.get(12)?,
                    ref_count: r.get(13)?,
                    created_at: r.get(14)?,
                    created_by: r.get(15)?,
                    updated_at: r.get(16)?,
                    updated_by: r.get(17)?,
                    deleted_at: r.get(18)?,
                })
            },
        )
        .optional()?)
}

fn find_ref_for_upload(
    conn: &Connection,
    upload: &UploadRow,
    blob_id: &str,
) -> crm_core::foundation::Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT id FROM attachment_ref
             WHERE entity_type=?1 AND entity_id=?2 AND file_name=?3 AND blob_id=?4
               AND deleted_at IS NULL ORDER BY created_at LIMIT 1",
            params![
                upload.entity_type,
                upload.entity_id,
                upload.file_name,
                blob_id
            ],
            |r| r.get(0),
        )
        .optional()?)
}

pub async fn complete(
    State(state): State<ServerState>,
    headers: HeaderMap,
    UrlPath(upload_id): UrlPath<String>,
) -> ApiResult<(StatusCode, axum::Json<Value>)> {
    let ctx = auth_required(&state, &headers)?;
    let actor = ctx.actor.clone();
    let ip = client_ip(&headers);
    let now = state.now();
    let mut db = state.write()?;
    let upload = load_upload(db.conn(), &upload_id)?.ok_or_else(|| {
        api_err(
            ErrorCode::NotFound,
            "E_NO_SESSION：上传会话不存在",
            "E_NO_SESSION",
        )
    })?;
    if upload.actor_id != actor.user_id.as_str() {
        return Err(api_err(
            ErrorCode::Denied,
            "E_SCOPE：上传会话不属于当前用户",
            "E_SCOPE",
        ));
    }
    if upload.expires_at <= now
        && !matches!(upload.state.as_str(), "complete" | "aborted" | "expired")
    {
        expire_upload(db.conn(), &upload, &now)?;
        remove_dir_if_exists(&state.blob_root, &files::session_dir_key(&upload.id));
        return Err(api_err(
            ErrorCode::NotFound,
            "E_NO_SESSION：上传会话已过期",
            "E_NO_SESSION",
        ));
    }
    if matches!(upload.state.as_str(), "aborted" | "expired") {
        return Err(api_err(
            ErrorCode::NotFound,
            "E_NO_SESSION：会话已结束",
            "E_NO_SESSION",
        ));
    }
    if upload.state == "complete" {
        let blob_id = upload.blob_id.clone().unwrap_or_default();
        if let Some(ref_id) = find_ref_for_upload(db.conn(), &upload, &blob_id)? {
            let view = load_ref_view(db.conn(), &ref_id)?.ok_or_else(|| {
                api_err(
                    ErrorCode::Conflict,
                    "E_TOMBSTONED：引用已墓碑",
                    "E_TOMBSTONED",
                )
            })?;
            return Ok((
                StatusCode::OK,
                axum::Json(json!({
                    "attachment": view.payload(),
                    "blob": {"id": view.blob_id, "storage_key": view.storage_key,
                             "size_bytes": view.size_bytes, "content_hash": view.content_hash,
                             "state": "complete"},
                    "deduplicated": true,
                    "upload_id": upload.id,
                })),
            ));
        }
        return Err(api_err(
            ErrorCode::Conflict,
            "E_TOMBSTONED：引用已墓碑，不能复用",
            "E_TOMBSTONED",
        ));
    }

    // 事务内重新校验父实体与 scope。
    let parent_entity_id = Id::from_str_checked(&upload.entity_id).map_err(|_| {
        api_err(
            ErrorCode::Validation,
            "E_ENTITY：父实体 id 非法",
            "E_ENTITY",
        )
    })?;
    let parent = parent_for(db.conn(), &upload.entity_type, &parent_entity_id)
        .map_err(|e| app_reason(e, "E_ENTITY"))?
        .ok_or_else(|| api_err(ErrorCode::Validation, "E_ENTITY：父实体不存在", "E_ENTITY"))?;
    if !rules::scope_allows(&actor, &parent.owner_id, &parent.team_path) {
        return Err(api_err(
            ErrorCode::Denied,
            "E_SCOPE：父实体不在当前用户数据范围内",
            "E_SCOPE",
        ));
    }
    require_internal(&actor, upload.is_internal != 0)?;

    // 块完整性 + 全量 SHA-256 / 长度校验。
    let mut stmt = db.conn().prepare(
        "SELECT idx, offset, len, sha256 FROM blob_chunk WHERE upload_id=?1 ORDER BY idx",
    )?;
    let chunks = stmt
        .query_map([&upload.id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    drop(stmt);
    if chunks.len() as i64 != upload.chunk_count {
        return Err(api_err(
            ErrorCode::Conflict,
            "E_SESSION_STATE：分块不完整",
            "E_SESSION_STATE",
        ));
    }
    let cek = upload_cek(db.conn(), &state, &upload)?;
    let blob_header = upload_header(&upload)?;
    let mut hasher = Sha256State::new();
    let mut total = 0i64;
    for (idx, offset, len, sha) in &chunks {
        let plain_len = blob_header
            .chunk_plain_len(*idx as u32)
            .ok_or_else(|| AppError::internal("E_BLOB_CORRUPT：块序号越界"))?;
        if *len != plain_len as i64 {
            return Err(api_err(
                ErrorCode::Validation,
                "E_HASH_MISMATCH：块长度与声明不符",
                "E_HASH_MISMATCH",
            ));
        }
        let path = files::resolve_storage_path(
            &state.blob_root,
            &files::session_part_key(&upload.id, *idx as u32),
        )?;
        let cipher = fs::read(&path).map_err(|_| {
            api_err(
                ErrorCode::Conflict,
                "E_SESSION_STATE：分块文件缺失",
                "E_SESSION_STATE",
            )
        })?;
        let plain = crypto::open_chunk(&cek, &blob_header, *idx as u32, *offset as u64, &cipher)
            .map_err(|e| app_reason(e, "E_BLOB_CORRUPT"))?;
        if plain.len() as i64 != *len || sha256_hex(&plain) != *sha {
            return Err(api_err(
                ErrorCode::Validation,
                "E_HASH_MISMATCH：块内容校验失败",
                "E_HASH_MISMATCH",
            ));
        }
        hasher.update(&plain);
        total += plain.len() as i64;
    }
    let actual_hash = hasher.finish_hex();
    if total != upload.size_bytes || actual_hash != upload.content_hash {
        abort_upload(&mut db, &state, &upload, &now, "hash_mismatch")?;
        return Err(api_err(
            ErrorCode::Validation,
            "E_HASH_MISMATCH：全量 SHA-256 与 init 声明不符",
            "E_HASH_MISMATCH",
        ));
    }

    // 去重：(tenant, visibility, content_hash) 仅复用 complete 的 live blob。
    let existing_blob: Option<(String, String, String)> = db
        .conn()
        .query_row(
            "SELECT id, storage_key, state FROM blob
             WHERE tenant_id=?1 AND visibility=?2 AND content_hash=?3 AND purged_at IS NULL",
            params![TENANT, upload.visibility, upload.content_hash],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let deduplicated = existing_blob.is_some();
    let (blob_id, storage_key) = match existing_blob {
        Some((id, key, state)) => {
            if state != "complete" {
                return Err(api_err(
                    ErrorCode::Conflict,
                    "E_SESSION_STATE：目标 blob 状态不可引用",
                    "E_SESSION_STATE",
                ));
            }
            (id, key)
        }
        None => {
            let key = files::blob_storage_key(&upload.content_hash, upload.is_internal != 0);
            assemble_blob(&state, &upload, &key, &blob_header, &chunks)?;
            (upload.id.clone(), key)
        }
    };

    let mut new_att = false;
    let mut reuse_ref = false;
    let result = (|| -> crm_core::foundation::Result<(RefView, bool)> {
        let tx = db.conn_mut().transaction()?;
        // 墓碑后 complete 禁止复活
        let tomb: Option<String> = tx
            .query_row(
                "SELECT deleted_at FROM attachment_ref
                 WHERE entity_type=?1 AND entity_id=?2 AND file_name=?3
                   AND deleted_at IS NOT NULL AND deleted_at > ?4
                 ORDER BY deleted_at DESC LIMIT 1",
                params![
                    upload.entity_type,
                    upload.entity_id,
                    upload.file_name,
                    upload.created_at
                ],
                |r| r.get(0),
            )
            .optional()?;
        if tomb.is_some() {
            return Err(AppError::conflict("E_TOMBSTONED：引用在会话期间被墓碑")
                .with_details(json!({ "reason": "E_TOMBSTONED" })));
        }
        if !deduplicated {
            let cur: i64 =
                tx.query_row("SELECT value FROM blob_meta WHERE key='epoch'", [], |r| {
                    r.get(0)
                })?;
            let epoch = cur + 1;
            tx.execute("UPDATE blob_meta SET value=?1 WHERE key='epoch'", [epoch])?;
            tx.execute(
                "INSERT INTO blob (id, tenant_id, visibility, content_hash, size_bytes,
                    chunk_size, chunk_count, storage_key, storage_kind, encryption, key_id,
                    cek_wrap, cek_nonce, kek_id, state, ref_count, epoch, created_at,
                    completed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'local_blob',
                    'aes-256-gcm-chunked-v1', ?9, ?10, ?11, ?12, 'complete', 0, ?13, ?14, ?14)",
                params![
                    blob_id,
                    TENANT,
                    upload.visibility,
                    upload.content_hash,
                    upload.size_bytes,
                    upload.chunk_size,
                    upload.chunk_count,
                    storage_key,
                    upload.key_id,
                    upload.cek_wrap,
                    upload.cek_nonce,
                    upload.kek_id,
                    epoch,
                    now
                ],
            )?;
            // F4：新 blob 计入用量（dedup 不重复计；GC purge 时递减）。
            tx.execute(
                "UPDATE storage_usage SET bytes=bytes+?1 WHERE key='blob_total'",
                [upload.size_bytes],
            )?;
        }

        // E15 内容元数据（一行一 hash）。
        let existing_att: Option<String> = tx
            .query_row(
                "SELECT id FROM attachment WHERE content_hash=?1 AND deleted_at IS NULL",
                [upload.content_hash.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        let att_id = match existing_att {
            Some(id) => id,
            None => {
                let id = Id::new();
                new_att = true;
                tx.execute(
                    "INSERT INTO attachment (id, entity_type, entity_id, file_name, mime,
                        size_bytes, content_hash, storage_key, storage_kind, is_internal,
                        ref_count, created_at, created_by, updated_at, updated_by, row_version,
                        origin_device_id, tenant_id, blob_id, upload_state)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'local_blob', ?9, 1,
                             ?10, ?11, ?10, ?11, 1, ?12, ?13, ?14, 'complete')",
                    params![
                        id.as_str(),
                        upload.entity_type,
                        upload.entity_id,
                        upload.file_name,
                        upload.mime,
                        upload.size_bytes,
                        upload.content_hash,
                        storage_key,
                        upload.is_internal,
                        now,
                        actor.user_id.as_str(),
                        actor.device_id,
                        TENANT,
                        blob_id
                    ],
                )?;
                id.as_str().to_string()
            }
        };

        let existing_ref: Option<String> = tx
            .query_row(
                "SELECT id FROM attachment_ref
                 WHERE attachment_id=?1 AND entity_type=?2 AND entity_id=?3
                   AND file_name=?4 AND blob_id=?5 AND deleted_at IS NULL",
                params![
                    att_id,
                    upload.entity_type,
                    upload.entity_id,
                    upload.file_name,
                    blob_id
                ],
                |r| r.get(0),
            )
            .optional()?;
        let ref_id = match existing_ref {
            Some(id) => {
                reuse_ref = true;
                id
            }
            None => {
                let id = if new_att {
                    att_id.clone()
                } else {
                    Id::new().as_str().to_string()
                };
                tx.execute(
                    "INSERT INTO attachment_ref (id, attachment_id, blob_id, entity_type,
                        entity_id, file_name, mime, is_internal, created_at, created_by,
                        updated_at, updated_by, row_version, origin_device_id, deleted_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?9, ?10, 1, ?11, NULL)",
                    params![
                        id,
                        att_id,
                        blob_id,
                        upload.entity_type,
                        upload.entity_id,
                        upload.file_name,
                        upload.mime,
                        upload.is_internal,
                        now,
                        actor.user_id.as_str(),
                        actor.device_id
                    ],
                )?;
                id
            }
        };
        if !reuse_ref {
            let changed = tx.execute(
                "UPDATE blob SET ref_count=ref_count+1 WHERE id=?1 AND state='complete'",
                [blob_id.as_str()],
            )?;
            if changed != 1 {
                return Err(AppError::conflict("E_SESSION_STATE：blob 不可引用"));
            }
            if !new_att {
                let changed = store::attachment_incref(&tx, &att_id, &now, actor.user_id.as_str())?;
                if changed != 1 {
                    return Err(AppError::conflict("E_SESSION_STATE：附件内容行不可引用"));
                }
            }
        } else {
            // 并发同名同实体收敛：不重复加计数（E15 的计数在插入时已含本条）。
            if !new_att {
                // 已存在 ref 说明计数已含；保持原值。
            }
        }
        let view = load_ref_view(&tx, &ref_id)?
            .ok_or_else(|| AppError::internal("complete 后引用不可读"))?;
        store::append_change(
            &tx,
            "attachment",
            &ref_id,
            ChangeOp::Upsert,
            view.row_version,
            &view.payload(),
            None,
            &actor.device_id,
            &now,
        )?;
        let audit_ctx = WriteCtx::new(
            &actor,
            "M10",
            AuditAction::Create,
            "attachment",
            ref_id.as_str(),
        )
        .at(&now)
        .changes(json!({
            "content_id": att_id,
            "blob_id": blob_id,
            "storage_key": storage_key,
            "content_hash": upload.content_hash,
            "size_bytes": upload.size_bytes,
            "is_internal": upload.is_internal != 0,
            "deduplicated": deduplicated,
            "ip": ip,
        }));
        store::insert_audit(&tx, &audit_ctx, AuditResult::Success).map_err(|_| {
            AppError::internal("E_AUDIT_UNAVAILABLE：审计写入失败")
                .with_details(json!({ "reason": "E_AUDIT_UNAVAILABLE" }))
        })?;
        tx.execute(
            "UPDATE blob_upload SET state='complete', blob_id=?2, completed_at=?3, updated_at=?3
             WHERE id=?1",
            params![upload.id, blob_id, now],
        )?;
        tx.commit()?;
        Ok((view, deduplicated))
    })();

    match result {
        Ok((view, dedup)) => {
            // 成功后才清理会话密文；失败重试时保留。
            let _ = db
                .conn()
                .execute("DELETE FROM blob_chunk WHERE upload_id=?1", [&upload.id]);
            remove_dir_if_exists(&state.blob_root, &files::session_dir_key(&upload.id));
            Ok((
                StatusCode::CREATED,
                axum::Json(json!({
                    "attachment": view.payload(),
                    "blob": {
                        "id": view.blob_id,
                        "storage_key": view.storage_key,
                        "size_bytes": view.size_bytes,
                        "content_hash": view.content_hash,
                        "state": "complete",
                    },
                    "deduplicated": dedup || reuse_ref,
                    "upload_id": upload.id,
                })),
            ))
        }
        Err(err) => {
            if !deduplicated {
                let _ = remove_key(&state.blob_root, &storage_key);
            }
            // F2：审计不可用必须保留 `E_AUDIT_UNAVAILABLE`，不能被会话状态 reason 覆盖。
            if err.message.contains("E_AUDIT_UNAVAILABLE") {
                Err(ApiError(
                    err.with_details(json!({ "reason": "E_AUDIT_UNAVAILABLE" })),
                ))
            } else {
                Err(app_reason(err, "E_SESSION_STATE"))
            }
        }
    }
}

fn abort_upload(
    db: &mut Db,
    state: &ServerState,
    upload: &UploadRow,
    now: &str,
    reason: &str,
) -> ApiResult<()> {
    db.conn().execute(
        "UPDATE blob_upload SET state='aborted', updated_at=?2, last_error=?3 WHERE id=?1",
        params![upload.id, now, reason],
    )?;
    db.conn()
        .execute("DELETE FROM blob_chunk WHERE upload_id=?1", [&upload.id])?;
    remove_dir_if_exists(&state.blob_root, &files::session_dir_key(&upload.id));
    Ok(())
}

/// 只把已验证的 header + 密文 part 按序拼接到不可变 blob 文件；fsync 后原子 rename。
fn assemble_blob(
    state: &ServerState,
    upload: &UploadRow,
    storage_key: &str,
    header: &BlobHeader,
    chunks: &[(i64, i64, i64, String)],
) -> ApiResult<()> {
    let path = files::resolve_storage_path(&state.blob_root, storage_key)?;
    let parent = path
        .parent()
        .ok_or_else(|| AppError::internal("blob 路径缺少父目录"))?;
    fs::create_dir_all(parent).map_err(|e| AppError::internal(format!("创建目录失败：{e}")))?;
    let tmp = parent.join(format!(
        ".tmp-{}-{}",
        std::process::id(),
        TMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> crm_core::foundation::Result<()> {
        let mut file = fs::File::create(&tmp)
            .map_err(|e| AppError::internal(format!("创建 blob 临时文件失败：{e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))
                .map_err(|e| AppError::internal(format!("设置 blob 权限失败：{e}")))?;
        }
        file.write_all(&header.encode())
            .map_err(|e| AppError::internal(format!("写入 blob header 失败：{e}")))?;
        for (idx, _offset, len, _sha) in chunks {
            let part = files::resolve_storage_path(
                &state.blob_root,
                &files::session_part_key(&upload.id, *idx as u32),
            )?;
            let cipher =
                fs::read(&part).map_err(|e| AppError::internal(format!("读取分块失败：{e}")))?;
            if cipher.len() as i64 != *len + 16 {
                return Err(AppError::validation("E_BLOB_CORRUPT：分块密文长度错误"));
            }
            file.write_all(&cipher)
                .map_err(|e| AppError::internal(format!("写入 blob 分块失败：{e}")))?;
        }
        file.sync_all()
            .map_err(|e| AppError::internal(format!("fsync blob 失败：{e}")))?;
        drop(file);
        fs::rename(&tmp, &path)
            .map_err(|e| AppError::internal(format!("原子 rename blob 失败：{e}")))?;
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(app_reason(e, "E_BLOB_CORRUPT"));
    }
    Ok(())
}

/// 极简 SHA-256 增量状态（避免为 server 增加 sha2 直接调用样板）。
struct Sha256State(sha2::Sha256);

impl Sha256State {
    fn new() -> Self {
        use sha2::Digest;
        Sha256State(sha2::Sha256::new())
    }
    fn update(&mut self, bytes: &[u8]) {
        use sha2::Digest;
        self.0.update(bytes);
    }
    fn finish_hex(self) -> String {
        use sha2::Digest;
        hex::encode(self.0.finalize())
    }
}

// ---------------------------------------------------------------------------
// GET /attachments（列表）
// ---------------------------------------------------------------------------

pub async fn list(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> ApiResult<axum::Json<Value>> {
    let ctx = auth_required(&state, &headers)?;
    let entity_type = normalize_entity_type(
        q.get("entity_type")
            .map(String::as_str)
            .unwrap_or("account"),
    )?;
    let entity_id = q
        .get("entity_id")
        .ok_or_else(|| api_err(ErrorCode::Validation, "entity_id 必填", "E_ENTITY"))?;
    let entity_id = Id::from_str_checked(entity_id.trim()).map_err(|_| {
        api_err(
            ErrorCode::Validation,
            "E_ENTITY：entity_id 非法",
            "E_ENTITY",
        )
    })?;
    let db = state.read().await?;
    let parent = parent_for(db.conn(), entity_type, &entity_id)
        .map_err(|e| app_reason(e, "E_ENTITY"))?
        .ok_or_else(|| {
            api_err(
                ErrorCode::NotFound,
                "E_NO_ATTACHMENT：父实体不存在",
                "E_NO_ATTACHMENT",
            )
        })?;
    // 设计 §4.1 允许 403；但 s7 既有用例要求 rep 对不可见父实体列表返回空集
    // （不回归 `s7_extensions_api::test_s7_blob_api_dedupe_and_internal_denied`），
    // 因此列表按「可见性过滤」处理，不把父实体存在性/越 scope 变成 403 探测面。
    if !rules::scope_allows(&ctx.actor, &parent.owner_id, &parent.team_path) {
        return Ok(axum::Json(json!({ "items": [] })));
    }
    let mut stmt = db.conn().prepare(
        "SELECT r.id, r.attachment_id, r.entity_type, r.entity_id, r.file_name, r.mime,
                r.is_internal, r.created_at, r.row_version, b.size_bytes, b.content_hash,
                b.storage_key, b.storage_kind, b.ref_count
         FROM attachment_ref r JOIN blob b ON b.id=r.blob_id
         WHERE r.entity_type=?1 AND r.entity_id=?2 AND r.deleted_at IS NULL
           AND b.purged_at IS NULL
         ORDER BY r.created_at",
    )?;
    let rows = stmt.query_map(params![entity_type, entity_id.as_str()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, i64>(6)?,
            r.get::<_, String>(7)?,
            r.get::<_, i64>(8)?,
            r.get::<_, i64>(9)?,
            r.get::<_, String>(10)?,
            r.get::<_, String>(11)?,
            r.get::<_, String>(12)?,
            r.get::<_, i64>(13)?,
        ))
    })?;
    let mut items = Vec::new();
    for row in rows {
        let (
            id,
            attachment_id,
            etype,
            eid,
            file_name,
            mime,
            internal,
            created_at,
            row_version,
            size,
            content_hash,
            storage_key,
            storage_kind,
            ref_count,
        ) = row?;
        if internal != 0 && !internal_allowed(&ctx.actor) {
            continue;
        }
        items.push(json!({
            "id": id,
            "content_id": attachment_id,
            "attachment_id": attachment_id,
            "entity_type": etype,
            "entity_id": eid,
            "file_name": file_name,
            "mime": mime,
            "size_bytes": size,
            "content_hash": content_hash,
            "storage_key": storage_key,
            "storage_kind": storage_kind,
            "ref_count": ref_count,
            "is_internal": internal != 0,
            "created_at": created_at,
            "row_version": row_version,
        }));
    }
    Ok(axum::Json(json!({ "items": items })))
}

// ---------------------------------------------------------------------------
// DELETE /attachments/:id
// ---------------------------------------------------------------------------

pub async fn delete_ref(
    State(state): State<ServerState>,
    headers: HeaderMap,
    UrlPath(ref_id): UrlPath<String>,
) -> ApiResult<StatusCode> {
    let ctx = auth_required(&state, &headers)?;
    let actor = ctx.actor.clone();
    let now = state.now();
    let mut db = state.write()?;
    let view = load_ref_view(db.conn(), &ref_id)?.ok_or_else(|| {
        api_err(
            ErrorCode::NotFound,
            "E_NO_ATTACHMENT：附件不存在",
            "E_NO_ATTACHMENT",
        )
    })?;
    require_internal(&actor, view.is_internal)?;
    require_module(&actor, 'D')?;
    let entity_owned = Id::from_str_checked(&view.entity_id).map_err(|_| {
        api_err(
            ErrorCode::Validation,
            "E_ENTITY：父实体 id 非法",
            "E_ENTITY",
        )
    })?;
    let parent = parent_for(db.conn(), &view.entity_type, &entity_owned)
        .map_err(|e| app_reason(e, "E_ENTITY"))?
        .ok_or_else(|| {
            api_err(
                ErrorCode::NotFound,
                "E_NO_ATTACHMENT：父实体不存在",
                "E_NO_ATTACHMENT",
            )
        })?;
    if !rules::scope_allows(&actor, &parent.owner_id, &parent.team_path) {
        return Err(api_err(
            ErrorCode::Denied,
            "E_SCOPE：父实体不在当前用户数据范围内",
            "E_SCOPE",
        ));
    }

    let tx = db.conn_mut().transaction()?;
    let changed = tx.execute(
        "UPDATE attachment_ref SET deleted_at=?2, updated_at=?2, updated_by=?3,
            row_version=row_version+1 WHERE id=?1 AND deleted_at IS NULL",
        params![ref_id, now, actor.user_id.as_str()],
    )?;
    if changed != 1 {
        return Err(api_err(
            ErrorCode::NotFound,
            "E_NO_ATTACHMENT：附件已删除",
            "E_NO_ATTACHMENT",
        ));
    }
    let changed = tx.execute(
        "UPDATE blob SET ref_count=ref_count-1 WHERE id=?1 AND ref_count>0",
        [view.blob_id.as_str()],
    )?;
    if changed != 1 {
        return Err(api_err(
            ErrorCode::Conflict,
            "E_SESSION_STATE：blob 引用计数异常",
            "E_SESSION_STATE",
        ));
    }
    let remaining =
        store::attachment_decref(&tx, &view.attachment_id, &now, actor.user_id.as_str())
            .map_err(|e| app_reason(e, "E_SESSION_STATE"))?;
    if remaining <= 0 {
        store::attachment_tombstone_if_zero(
            &tx,
            &view.attachment_id,
            &now,
            actor.user_id.as_str(),
        )?;
    }
    let mut tomb = view.clone();
    tomb.deleted_at = Some(now.clone());
    tomb.row_version += 1;
    tomb.ref_count = tomb.ref_count.saturating_sub(1);
    store::append_change(
        &tx,
        "attachment",
        &ref_id,
        ChangeOp::Delete,
        tomb.row_version,
        &tomb.payload(),
        Some(&now),
        &actor.device_id,
        &now,
    )?;
    let audit_ctx = WriteCtx::new(
        &actor,
        "M10",
        AuditAction::Delete,
        "attachment",
        ref_id.as_str(),
    )
    .at(&now)
    .changes(json!({
        "content_id": view.attachment_id,
        "blob_id": view.blob_id,
        "storage_key": view.storage_key,
        "content_hash": view.content_hash,
        "ref_count_after": tomb.ref_count,
    }));
    store::insert_audit(&tx, &audit_ctx, AuditResult::Success)?;
    tx.commit()?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// GET /attachments/:id/content（按块解密流式）
// ---------------------------------------------------------------------------

struct ContentMeta {
    ref_id: String,
    attachment_id: String,
    entity_type: String,
    entity_id: String,
    mime: String,
    is_internal: bool,
    blob_id: String,
    size_bytes: i64,
    content_hash: String,
    storage_key: String,
    encryption: String,
    chunk_size: i64,
    chunk_count: i64,
    key_id: String,
    cek_wrap: Option<Vec<u8>>,
    cek_nonce: Option<Vec<u8>>,
    kek_id: Option<String>,
    state: String,
    purged_at: Option<String>,
}

fn load_content_meta(
    conn: &Connection,
    ref_id: &str,
) -> crm_core::foundation::Result<Option<ContentMeta>> {
    Ok(conn
        .query_row(
            "SELECT r.id, r.attachment_id, r.entity_type, r.entity_id, r.file_name, r.mime,
                    r.is_internal, b.id, b.size_bytes, b.content_hash, b.storage_key,
                    b.encryption, b.chunk_size, b.chunk_count, b.key_id, b.cek_wrap,
                    b.cek_nonce, b.kek_id, b.state, b.purged_at
             FROM attachment_ref r JOIN blob b ON b.id=r.blob_id
             WHERE r.id=?1 AND r.deleted_at IS NULL",
            [ref_id],
            |r| {
                Ok(ContentMeta {
                    ref_id: r.get(0)?,
                    attachment_id: r.get(1)?,
                    entity_type: r.get(2)?,
                    entity_id: r.get(3)?,
                    mime: r.get(5)?,
                    is_internal: r.get::<_, i64>(6)? != 0,
                    blob_id: r.get(7)?,
                    size_bytes: r.get(8)?,
                    content_hash: r.get(9)?,
                    storage_key: r.get(10)?,
                    encryption: r.get(11)?,
                    chunk_size: r.get(12)?,
                    chunk_count: r.get(13)?,
                    key_id: r.get(14)?,
                    cek_wrap: r.get(15)?,
                    cek_nonce: r.get(16)?,
                    kek_id: r.get(17)?,
                    state: r.get(18)?,
                    purged_at: r.get(19)?,
                })
            },
        )
        .optional()?)
}

enum ByteRange {
    Full,
    Partial(u64, u64),
}

fn parse_range(headers: &HeaderMap, size: u64) -> Result<ByteRange, ()> {
    let Some(value) = headers.get(header::RANGE) else {
        return Ok(ByteRange::Full);
    };
    let raw = value.to_str().map_err(|_| ())?;
    let rest = raw.trim().strip_prefix("bytes=").ok_or(())?;
    if rest.contains(',') {
        return Err(());
    }
    let (start_raw, end_raw) = rest.split_once('-').ok_or(())?;
    if start_raw.trim().is_empty() {
        return Err(());
    }
    let start = start_raw.trim().parse::<u64>().map_err(|_| ())?;
    let end = if end_raw.trim().is_empty() {
        size.saturating_sub(1)
    } else {
        end_raw.trim().parse::<u64>().map_err(|_| ())?
    };
    if size == 0 || start > end || start >= size {
        return Err(());
    }
    Ok(ByteRange::Partial(start, end.min(size - 1)))
}

struct StreamAudit {
    state: ServerState,
    actor: Actor,
    ref_id: String,
    content_id: String,
    storage_key: String,
    content_hash: String,
    ip: String,
}

impl StreamAudit {
    fn record(&self, bytes_sent: u64, reason: &str) {
        let _ = write_audit(
            &self.state,
            &self.actor,
            AuditAction::Export,
            &self.ref_id,
            json!({
                "content_id": self.content_id,
                "storage_key": self.storage_key,
                "content_hash": self.content_hash,
                "bytes_sent": bytes_sent,
                "ip": self.ip,
                "result": "error",
                "reason": reason,
            }),
            AuditResult::Error,
            Some(reason),
        );
    }
}

struct ChunkStream {
    file: fs::File,
    header: BlobHeader,
    cek: [u8; 32],
    start: u64,
    end: u64,
    pos: u64,
    finished: bool,
    error_reported: bool,
    audit: StreamAudit,
}

impl ChunkStream {
    fn next_chunk(&mut self) -> std::io::Result<Option<Bytes>> {
        if self.pos > self.end {
            return Ok(None);
        }
        let chunk_size = self.header.chunk_size as u64;
        if chunk_size == 0 {
            return Err(std::io::Error::other("E_BLOB_CORRUPT：chunk_size=0"));
        }
        let idx = (self.pos / chunk_size) as u32;
        let offset = idx as u64 * chunk_size;
        let plain_len = self
            .header
            .chunk_plain_len(idx)
            .ok_or_else(|| std::io::Error::other("E_BLOB_CORRUPT：块序号越界"))?;
        let file_offset = crypto::BLOB_HEADER_LEN as u64 + offset + idx as u64 * 16;
        self.file
            .seek(SeekFrom::Start(file_offset))
            .map_err(std::io::Error::other)?;
        let mut cipher = vec![0u8; plain_len as usize + 16];
        self.file
            .read_exact(&mut cipher)
            .map_err(std::io::Error::other)?;
        let plain = crypto::open_chunk(&self.cek, &self.header, idx, offset, &cipher)
            .map_err(std::io::Error::other)?;
        let within = (self.pos - offset) as usize;
        let take = ((plain_len - within as u64).min(self.end - self.pos + 1)) as usize;
        if within + take > plain.len() {
            return Err(std::io::Error::other("E_BLOB_CORRUPT：块裁切越界"));
        }
        self.pos += take as u64;
        Ok(Some(Bytes::copy_from_slice(&plain[within..within + take])))
    }
}

impl Stream for ChunkStream {
    type Item = std::io::Result<Bytes>;

    fn poll_next(mut self: Pin<&mut Self>, _cx: &mut TaskContext<'_>) -> Poll<Option<Self::Item>> {
        let this = self.as_mut().get_mut();
        if this.finished || this.pos > this.end {
            this.finished = true;
            return Poll::Ready(None);
        }
        match this.next_chunk() {
            Ok(Some(bytes)) => Poll::Ready(Some(Ok(bytes))),
            Ok(None) => {
                this.finished = true;
                Poll::Ready(None)
            }
            Err(err) => {
                this.finished = true;
                if !this.error_reported {
                    this.error_reported = true;
                    this.audit.record(this.pos - this.start, "E_BLOB_CORRUPT");
                }
                Poll::Ready(Some(Err(err)))
            }
        }
    }
}

impl Drop for ChunkStream {
    fn drop(&mut self) {
        if !self.finished && !self.error_reported {
            self.audit
                .record(self.pos - self.start, "E_TRANSFER_ABORTED");
        }
    }
}

pub async fn content(
    State(state): State<ServerState>,
    headers: HeaderMap,
    UrlPath(ref_id): UrlPath<String>,
) -> ApiResult<Response> {
    let ctx = auth_required(&state, &headers)?;
    let actor = ctx.actor.clone();
    let ip = client_ip(&headers);
    let range_header = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    let (meta, parent) = {
        let db = state.read().await?;
        let meta = load_content_meta(db.conn(), &ref_id)?;
        let parent = match &meta {
            Some(m) => match Id::from_str_checked(&m.entity_id) {
                Ok(entity_id) => parent_for(db.conn(), &m.entity_type, &entity_id)?,
                Err(_) => None,
            },
            None => None,
        };
        (meta, parent)
    };
    let Some(meta) = meta else {
        return Err(api_err(
            ErrorCode::NotFound,
            "E_NO_ATTACHMENT：附件不存在",
            "E_NO_ATTACHMENT",
        ));
    };
    let Some(parent) = parent else {
        return Err(api_err(
            ErrorCode::NotFound,
            "E_NO_ATTACHMENT：父实体不存在",
            "E_NO_ATTACHMENT",
        ));
    };
    let denied = if meta.is_internal && !internal_allowed(&actor) {
        Some(api_err(
            ErrorCode::Denied,
            "E_INTERNAL_ATTACHMENT：内部附件仅 admin",
            "E_INTERNAL_ATTACHMENT",
        ))
    } else if !rules::role_can(actor.role, "M6", 'R') {
        Some(api_err(
            ErrorCode::Denied,
            "E_MODULE：角色无附件读权限",
            "E_MODULE",
        ))
    } else if !rules::scope_allows(&actor, &parent.owner_id, &parent.team_path) {
        Some(api_err(
            ErrorCode::Denied,
            "E_SCOPE：父实体不在当前用户数据范围内",
            "E_SCOPE",
        ))
    } else {
        None
    };
    if let Some(err) = denied {
        let reason = err
            .0
            .details
            .as_ref()
            .and_then(|d| d.get("reason"))
            .and_then(|v| v.as_str())
            .unwrap_or("E_SCOPE")
            .to_string();
        let _ = write_audit(
            &state,
            &actor,
            AuditAction::Export,
            &meta.ref_id,
            json!({
                "content_id": meta.attachment_id,
                "storage_key": meta.storage_key,
                "content_hash": meta.content_hash,
                "bytes": meta.size_bytes,
                "ip": ip,
                "range": range_header,
            }),
            AuditResult::Denied,
            Some(&reason),
        );
        return Err(err);
    }

    if meta.state != "complete" || meta.purged_at.is_some() {
        return Err(api_err(
            ErrorCode::NotFound,
            "E_NO_ATTACHMENT：附件内容不可用",
            "E_NO_ATTACHMENT",
        ));
    }
    let size = meta.size_bytes.max(0) as u64;
    let range = parse_range(&headers, size).map_err(|_| {
        api_err(
            ErrorCode::Validation,
            "E_RANGE：Range 非法/多段/越界",
            "E_RANGE",
        )
    })?;
    let (send_start, send_end) = match range {
        ByteRange::Full => (0u64, size.saturating_sub(1)),
        ByteRange::Partial(start, end) => (start, end),
    };
    let send_len = if size == 0 {
        0
    } else {
        send_end - send_start + 1
    };

    // fail-closed：先同步写 success 审计，失败则不返回任何字节。
    write_audit(
        &state,
        &actor,
        AuditAction::Export,
        &meta.ref_id,
        json!({
            "content_id": meta.attachment_id,
            "storage_key": meta.storage_key,
            "content_hash": meta.content_hash,
            "bytes": send_len,
            "ip": ip,
            "token_jti": ctx.session_id,
            "range": range_header,
            "is_internal": meta.is_internal,
        }),
        AuditResult::Success,
        None,
    )
    .map_err(|e| {
        api_err(
            ErrorCode::Internal,
            format!("E_AUDIT_UNAVAILABLE：{}", e.message),
            "E_AUDIT_UNAVAILABLE",
        )
    })?;

    let status = match range {
        ByteRange::Full => StatusCode::OK,
        ByteRange::Partial(_, _) => StatusCode::PARTIAL_CONTENT,
    };
    let audit = StreamAudit {
        state: state.clone(),
        actor: actor.clone(),
        ref_id: meta.ref_id.clone(),
        content_id: meta.attachment_id.clone(),
        storage_key: meta.storage_key.clone(),
        content_hash: meta.content_hash.clone(),
        ip: ip.clone(),
    };

    // 0 字节文件：header 仍存在（空块带 GCM tag），但 HTTP 响应体为空，避免流式空转。
    if size == 0 {
        let mut response = Response::new(Body::from(Vec::new()));
        *response.status_mut() = StatusCode::OK;
        fill_content_headers(
            response.headers_mut(),
            &meta,
            size,
            0,
            StatusCode::OK,
            (0, 0),
        );
        return Ok(response);
    }

    if meta.encryption == "aes-256-gcm-v0" {
        let encrypted = state.files.read_blob(&meta.storage_key)?;
        let plain = crypto::decrypt_attachment(&state.key, &encrypted, &meta.content_hash)
            .map_err(|e| app_reason(e, "E_BLOB_CORRUPT"))?;
        let slice = if size == 0 {
            &plain[..0]
        } else {
            &plain[send_start as usize..=send_end as usize]
        };
        let mut response = Response::new(Body::from(slice.to_vec()));
        *response.status_mut() = status;
        fill_content_headers(
            response.headers_mut(),
            &meta,
            size,
            send_len,
            status,
            (send_start, send_end),
        );
        return Ok(response);
    }

    let path = files::resolve_storage_path(&state.blob_root, &meta.storage_key)?;
    let mut file = fs::File::open(&path).map_err(|_| {
        api_err(
            ErrorCode::Conflict,
            "E_BLOB_CORRUPT：blob 文件缺失",
            "E_BLOB_CORRUPT",
        )
    })?;
    let mut raw_header = vec![0u8; crypto::BLOB_HEADER_LEN];
    file.read_exact(&mut raw_header).map_err(|_| {
        api_err(
            ErrorCode::Conflict,
            "E_BLOB_CORRUPT：blob header 截断",
            "E_BLOB_CORRUPT",
        )
    })?;
    let header = BlobHeader::decode(&raw_header).map_err(|e| app_reason(e, "E_BLOB_CORRUPT"))?;
    let expected_hash = crypto::content_hash_bytes(&meta.content_hash)
        .map_err(|e| app_reason(e, "E_BLOB_CORRUPT"))?;
    if header.content_hash != expected_hash
        || header.total_size != size
        || header.chunk_size as i64 != meta.chunk_size
        || header.chunk_count as i64 != meta.chunk_count
        || crypto::blob_id_bytes(&meta.blob_id)? != header.blob_id
        || crypto::key_id_bytes(&meta.key_id)? != header.key_id
    {
        audit.record(0, "E_BLOB_CORRUPT");
        return Err(api_err(
            ErrorCode::Conflict,
            "E_BLOB_CORRUPT：blob 元数据与 header 不符",
            "E_BLOB_CORRUPT",
        ));
    }
    let kek_id = meta.kek_id.clone().ok_or_else(|| {
        api_err(
            ErrorCode::Internal,
            "E_KEY_UNAVAILABLE：缺少 KEK 标识",
            "E_KEY_UNAVAILABLE",
        )
    })?;
    let kek = {
        let db = state.read().await?;
        load_kek(db.conn(), &state.key, &kek_id)
    }
    .map_err(|e| app_reason(e, "E_KEY_UNAVAILABLE"))?;
    let cek = crypto::unwrap_cek(
        &kek,
        meta.cek_wrap.as_deref().unwrap_or(&[]),
        meta.cek_nonce.as_deref().unwrap_or(&[]),
        &meta.blob_id,
        TENANT,
        if meta.is_internal {
            "internal"
        } else {
            "normal"
        },
        &meta.content_hash,
    )
    .map_err(|e| app_reason(e, "E_KEY_UNAVAILABLE"))?;

    let stream = ChunkStream {
        file,
        header,
        cek,
        start: send_start,
        end: send_end,
        pos: send_start,
        finished: false,
        error_reported: false,
        audit,
    };
    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = status;
    fill_content_headers(
        response.headers_mut(),
        &meta,
        size,
        send_len,
        status,
        (send_start, send_end),
    );
    Ok(response)
}

fn fill_content_headers(
    headers: &mut HeaderMap,
    meta: &ContentMeta,
    size: u64,
    send_len: u64,
    status: StatusCode,
    range: (u64, u64),
) {
    headers.insert(
        header::CONTENT_TYPE,
        meta.mime
            .parse()
            .unwrap_or_else(|_| "application/octet-stream".parse().unwrap()),
    );
    headers.insert(header::ACCEPT_RANGES, "bytes".parse().unwrap());
    headers.insert(header::ETAG, meta.content_hash.parse().unwrap());
    headers.insert(
        header::CONTENT_LENGTH,
        send_len.to_string().parse().unwrap(),
    );
    headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    if status == StatusCode::PARTIAL_CONTENT {
        headers.insert(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{}", range.0, range.1, size)
                .parse()
                .unwrap(),
        );
    }
}

// ---------------------------------------------------------------------------
// POST /admin/blobs/gc
// ---------------------------------------------------------------------------

pub async fn gc(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> ApiResult<axum::Json<Value>> {
    let ctx = auth_required(&state, &headers)?;
    if !ctx.actor.is_admin() {
        return Err(api_err(
            ErrorCode::Denied,
            "E_MODULE：仅 admin 可执行 GC",
            "E_MODULE",
        ));
    }
    let dry_run = matches!(
        q.get("dry_run").map(String::as_str),
        Some("1") | Some("true") | Some("yes")
    );
    let now = state.now();
    let cutoff = iso(state.clock.now() - chrono::Duration::days(GC_GRACE_DAYS));
    let mut db = state.write()?;
    let last_backup_epoch = store::get_i64(
        db.conn(),
        "SELECT value FROM blob_meta WHERE key='last_backup_epoch'",
        [],
    )?;
    let mut stmt = db.conn().prepare(
        "SELECT b.id, b.storage_key, b.size_bytes, b.encryption
         FROM blob b
         WHERE b.purged_at IS NULL AND b.state='complete' AND b.ref_count=0
           AND b.epoch<=?1
           AND EXISTS (SELECT 1 FROM attachment_ref r WHERE r.blob_id=b.id)
           AND (SELECT MAX(r.deleted_at) FROM attachment_ref r
                WHERE r.blob_id=b.id AND r.deleted_at IS NOT NULL) <= ?2",
    )?;
    let candidates: Vec<(String, String, i64, String)> = stmt
        .query_map(params![last_backup_epoch, cutoff], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    drop(stmt);

    let mut session_stmt = db.conn().prepare(
        "SELECT id FROM blob_upload
         WHERE expires_at<=?1 AND state IN ('pending','uploading','verifying','hash_mismatch')",
    )?;
    let expired_sessions: Vec<String> = session_stmt
        .query_map([&now], |r| r.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    drop(session_stmt);

    if dry_run {
        return Ok(axum::Json(json!({
            "dry_run": true,
            "candidates": candidates.len(),
            "purged": 0,
            "expired_sessions": expired_sessions.len(),
            "last_backup_epoch": last_backup_epoch,
        })));
    }

    let mut purged = 0usize;
    for (blob_id, storage_key, size, encryption) in &candidates {
        // F3：每个候选一个事务：deleting → 删文件 → purged → storage_usage → E19。
        // 文件删除失败时 drop(tx) 回滚，blob 保持 complete，下轮 GC 可重试；
        // 文件已删后 DB 失败也回滚到 complete，`remove_key` 对 NotFound 幂等，重试可继续。
        let tx = db.conn_mut().transaction()?;
        let changed = tx.execute(
            "UPDATE blob SET state='deleting' WHERE id=?1 AND state='complete'",
            [blob_id.as_str()],
        )?;
        if changed != 1 {
            drop(tx);
            continue;
        }
        let removed = if encryption == "aes-256-gcm-v0" {
            state.files.remove_blob(storage_key).is_ok()
        } else {
            remove_key(&state.blob_root, storage_key).is_ok()
        };
        if !removed {
            // 删除失败回滚到 complete，避免卡在 deleting 永不再试。
            drop(tx);
            continue;
        }
        tx.execute(
            "UPDATE blob SET state='purged', purged_at=?2 WHERE id=?1 AND state='deleting'",
            params![blob_id.as_str(), now],
        )?;
        tx.execute(
            "UPDATE storage_usage SET bytes=MAX(0, bytes-?1) WHERE key='blob_total'",
            [*size],
        )?;
        let audit_ctx = WriteCtx::new(
            &ctx.actor,
            "M10",
            AuditAction::Delete,
            "blob",
            blob_id.as_str(),
        )
        .at(&now)
        .changes(json!({
            "storage_key": storage_key,
            "size_bytes": size,
            "reason": "gc_unreferenced",
            "last_backup_epoch": last_backup_epoch,
            "grace_days": GC_GRACE_DAYS,
        }));
        store::insert_audit(&tx, &audit_ctx, AuditResult::Success)?;
        tx.commit()?;
        purged += 1;
    }
    let mut expired = 0usize;
    for upload_id in &expired_sessions {
        let tx = db.conn_mut().transaction()?;
        let expires_at: String = tx.query_row(
            "SELECT expires_at FROM blob_upload WHERE id=?1",
            [upload_id.as_str()],
            |r| r.get(0),
        )?;
        tx.execute(
            "UPDATE blob_upload SET state='expired', updated_at=?2, last_error='expired'
             WHERE id=?1",
            params![upload_id, now],
        )?;
        tx.execute("DELETE FROM blob_chunk WHERE upload_id=?1", [upload_id])?;
        // F3：过期会话清理也要留审计（entity=blob_upload / action=delete / reason=expired）。
        let audit_ctx = WriteCtx::new(
            &ctx.actor,
            "M10",
            AuditAction::Delete,
            "blob_upload",
            upload_id.as_str(),
        )
        .at(&now)
        .changes(json!({
            "reason": "expired",
            "expires_at": expires_at,
        }))
        .reason(Some("expired".into()));
        store::insert_audit(&tx, &audit_ctx, AuditResult::Success)?;
        tx.commit()?;
        remove_dir_if_exists(&state.blob_root, &files::session_dir_key(upload_id));
        expired += 1;
    }
    Ok(axum::Json(json!({
        "dry_run": false,
        "candidates": candidates.len(),
        "purged": purged,
        "expired_sessions": expired,
        "last_backup_epoch": last_backup_epoch,
    })))
}

// ---------------------------------------------------------------------------
// GET /sync/attachments（元数据只下行，按父 scope / 内部策略逐行裁剪）
// ---------------------------------------------------------------------------

pub async fn sync(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> ApiResult<axum::Json<Value>> {
    let ctx = auth_required(&state, &headers)?;
    let since: i64 = q.get("since").and_then(|s| s.parse().ok()).unwrap_or(0);
    let db = state.read().await?;
    let epoch = crate::identity::identity_epoch_for(db.conn(), &ctx.actor.user_id)?
        .max(store::cache_epoch(db.conn(), "permission")?);
    if since == 0 {
        // F7：`since=0` 为全量快照（直接看 live `attachment_ref` join blob），
        // 解决 B2 之前存量附件没有 change_log 记录、增量游标永远看不到的问题。
        // `next_since` 取当前 change_log 全局最大 seq；此后走增量，不重复下发快照。
        let next_since: i64 =
            db.conn()
                .query_row("SELECT COALESCE(MAX(seq),0) FROM change_log", [], |r| {
                    r.get(0)
                })?;
        let mut stmt = db.conn().prepare(
            "SELECT r.id FROM attachment_ref r JOIN blob b ON b.id=r.blob_id
             WHERE r.deleted_at IS NULL AND b.purged_at IS NULL
             ORDER BY r.created_at, r.id",
        )?;
        let ref_ids: Vec<String> = stmt
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(stmt);
        let mut changes = Vec::new();
        for ref_id in ref_ids {
            let Some(view) = load_ref_view(db.conn(), &ref_id)? else {
                continue;
            };
            if view.is_internal && !internal_allowed(&ctx.actor) {
                continue;
            }
            let Ok(parent_entity) = Id::from_str_checked(&view.entity_id) else {
                continue;
            };
            let Ok(Some(parent)) = parent_for(db.conn(), &view.entity_type, &parent_entity) else {
                continue;
            };
            if !rules::scope_allows(&ctx.actor, &parent.owner_id, &parent.team_path) {
                continue;
            }
            changes.push(json!({
                "seq": 0,
                "entity": "attachment",
                "entity_id": view.id,
                "op": "upsert",
                "row_version": view.row_version,
                "deleted_at": Value::Null,
                "at": view.created_at,
                "payload": view.payload(),
            }));
        }
        return Ok(axum::Json(json!({
            "changes": changes,
            "next_since": next_since,
            "has_more": false,
            "epoch": epoch,
        })));
    }
    let mut stmt = db.conn().prepare(
        "SELECT seq, entity_id, op, entity_row_version, payload, entity_deleted_at, at
         FROM change_log WHERE entity='attachment' AND seq>?1 ORDER BY seq LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![since, SYNC_PAGE + 1], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let has_more = rows.len() as i64 > SYNC_PAGE;
    let rows: Vec<_> = rows.into_iter().take(SYNC_PAGE as usize).collect();
    let mut changes = Vec::new();
    let mut next_since = since;
    for (seq, entity_id, op, row_version, payload_raw, deleted_at, at) in rows {
        next_since = seq;
        let Some(payload_raw) = payload_raw else {
            continue;
        };
        let payload: Value = serde_json::from_str(&payload_raw).unwrap_or(Value::Null);
        let Some(entity_type) = payload.get("entity_type").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(entity_id_raw) = payload.get("entity_id").and_then(|v| v.as_str()) else {
            continue;
        };
        let internal = payload
            .get("is_internal")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if internal && !internal_allowed(&ctx.actor) {
            continue;
        }
        let Ok(parent_entity) = Id::from_str_checked(entity_id_raw) else {
            continue;
        };
        let Ok(Some(parent)) = parent_for(db.conn(), entity_type, &parent_entity) else {
            continue;
        };
        if !rules::scope_allows(&ctx.actor, &parent.owner_id, &parent.team_path) {
            continue;
        }
        changes.push(json!({
            "seq": seq,
            "entity": "attachment",
            "entity_id": entity_id,
            "op": op,
            "row_version": row_version,
            "deleted_at": deleted_at,
            "at": at,
            "payload": payload,
        }));
    }
    Ok(axum::Json(json!({
        "changes": changes,
        "next_since": next_since,
        "has_more": has_more,
        "epoch": epoch,
    })))
}
