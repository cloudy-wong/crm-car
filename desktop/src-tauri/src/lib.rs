//! CRM-Car 桌面壳：Tauri 2 命令层只做参数校验 + 调用 core 应用服务。
//! 本地库为 SQLCipher；主密钥由 Secret Service / 0600 密钥文件 / 恢复码引导（见 `keyboot`）。
//! 本地服务同时提供 Web dist 与附件持久化；导出落盘走 GTK 保存对话框。

mod keyboot;

use crate::keyboot::{BootKey, EnvSources};
use crm_core::attachment_client::{AttachmentClient, AttachmentClientConfig};
use crm_core::crypto::{KeyProvider, LibSecretProvider, MasterKey};
use crm_core::foundation::{AppError, ErrorCode, Id, Result as CoreResult};
use crm_core::models::*;
use crm_core::ports::{AttachmentTransport, BlobReply, DiskFiles, Files};
use crm_core::profile::{
    self, BootGate, DeviceRegistration, FirstLoginRequest, IdentitySnapshot, LoginGrant,
    ProfileApi, ProfileManager, ProfileStore, SessionMode, TokenPair,
};
use crm_core::rules;
use crm_core::store::{self, Db};
use crm_core::sync;
use crm_core::sync_client::{self, PullBatch, SyncConfig, SyncReport, SyncTransport};
use crm_server::{bootstrap, ServerState};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
#[cfg(debug_assertions)]
use std::sync::OnceLock;
use std::sync::{Arc, Mutex};
use tauri::menu::{MenuBuilder, MenuItem, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State};
use tokio::net::TcpListener;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

pub struct Local {
    pub db: Db,
    pub actor: Actor,
}

pub struct AppState(pub Mutex<Option<Local>>);

/// 仅 debug 构建 + `CRM_DEV_EVAL=1` 时启用，用于 UI 自动化验收；release 不编译。
#[cfg(debug_assertions)]
static DEV_APP: OnceLock<tauri::AppHandle> = OnceLock::new();

#[cfg(debug_assertions)]
async fn dev_eval(
    axum::Json(body): axum::Json<Value>,
) -> Result<axum::Json<Value>, (axum::http::StatusCode, String)> {
    let script = body
        .get("script")
        .and_then(|v| v.as_str())
        .ok_or((
            axum::http::StatusCode::BAD_REQUEST,
            "script required".to_string(),
        ))?
        .to_string();
    let handle = DEV_APP
        .get()
        .ok_or((
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "app not ready".to_string(),
        ))?
        .clone();
    let for_thread = handle.clone();
    handle
        .run_on_main_thread(move || {
            if let Some(window) = for_thread.get_webview_window("main") {
                let _ = window.eval(&script);
            }
        })
        .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(axum::Json(json!({"ok": true})))
}

fn now() -> String {
    crm_core::foundation::utc_now_iso()
}

// ---------------------------------------------------------------------------
// 首次启动引导：本机 HTTP 页面（同一本地服务），恢复码只显示一次
// ---------------------------------------------------------------------------

#[derive(Clone, serde::Serialize)]
struct FirstRunInfo {
    recovery_code: String,
    recovery_path: String,
    storage: String,
    key_source: String,
}

#[derive(Clone)]
struct FirstRunGate {
    token: String,
    info: Arc<Mutex<Option<FirstRunInfo>>>,
}

impl FirstRunGate {
    fn new(info: FirstRunInfo) -> Self {
        Self {
            token: Id::new().to_string(),
            info: Arc::new(Mutex::new(Some(info))),
        }
    }

    fn url(&self, base: &str) -> String {
        format!("{base}/first-run?token={}", self.token)
    }
}

async fn first_run_page(
    gate: axum::extract::State<FirstRunGate>,
    query: axum::extract::Query<HashMap<String, String>>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let gate = gate.0;
    let params = query.0;
    if params.get("token") != Some(&gate.token) {
        return (axum::http::StatusCode::NOT_FOUND, "not found").into_response();
    }
    let info = gate.info.lock().ok().and_then(|guard| guard.clone());
    match info {
        Some(info) => axum::response::Html(first_run_html(&gate.token, &info)).into_response(),
        None => (axum::http::StatusCode::GONE, "首次启动引导已完成").into_response(),
    }
}

async fn first_run_ack(
    gate: axum::extract::State<FirstRunGate>,
    query: axum::extract::Query<HashMap<String, String>>,
) -> axum::http::StatusCode {
    let gate = gate.0;
    let params = query.0;
    if params.get("token") != Some(&gate.token) {
        return axum::http::StatusCode::NOT_FOUND;
    }
    if let Ok(mut guard) = gate.info.lock() {
        *guard = None;
    }
    axum::http::StatusCode::NO_CONTENT
}

async fn first_run_js() -> impl axum::response::IntoResponse {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        FIRST_RUN_JS,
    )
}

const FIRST_RUN_JS: &str = r#"const token = document.body.dataset.token;
const code = document.getElementById('recovery-code');
const status = document.getElementById('status');
document.getElementById('copy').addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText(code.value);
    status.textContent = '已复制到剪贴板';
  } catch (e) {
    code.select();
    try { document.execCommand('copy'); status.textContent = '已复制到剪贴板'; }
    catch (_) { status.textContent = '复制失败，请手动选择恢复码'; }
  }
});
document.getElementById('done').addEventListener('click', async () => {
  status.textContent = '正在关闭引导…';
  try { await fetch('/first-run/ack?token=' + encodeURIComponent(token), { method: 'POST' }); }
  finally { window.close(); }
});
"#;

fn html_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn first_run_html(token: &str, info: &FirstRunInfo) -> String {
    format!(
        r#"<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>CRM-Car 首次启动</title>
<style>
body {{ font-family: system-ui, sans-serif; margin: 0; background: #0f172a; color: #e2e8f0; }}
main {{ max-width: 720px; margin: 0 auto; padding: 40px 28px; }}
h1 {{ font-size: 24px; margin: 0 0 8px; }}
p, li {{ line-height: 1.65; color: #cbd5e1; }}
.card {{ background: #1e293b; border: 1px solid #334155; border-radius: 12px; padding: 20px; margin: 18px 0; }}
textarea {{ width: 100%; box-sizing: border-box; font-family: ui-monospace, monospace; font-size: 18px;
  letter-spacing: 1px; background: #0b1220; color: #93c5fd; border: 1px solid #475569; border-radius: 8px; padding: 12px; }}
button {{ font-size: 15px; padding: 10px 16px; border-radius: 8px; border: 0; cursor: pointer; margin-right: 10px; }}
#copy {{ background: #334155; color: #e2e8f0; }}
#done {{ background: #2563eb; color: white; }}
code {{ background: #0b1220; color: #93c5fd; padding: 2px 5px; border-radius: 4px; word-break: break-all; }}
#status {{ min-height: 22px; color: #86efac; }}
</style></head>
<body data-token="{token_attr}">
<main>
  <h1>CRM-Car 已准备好</h1>
  <p>首次启动已生成主密钥。密钥保存在 <b>{storage}</b>（来源：{key_source}），数据文件只保存密文附件。</p>
  <div class="card">
    <p><b>恢复码（只显示这一次，请离线保存）</b></p>
    <textarea id="recovery-code" rows="3" readonly>{recovery_code}</textarea>
    <p class="hint">恢复文件：<code>{recovery_path}</code></p>
    <p id="status"></p>
    <button id="copy">复制恢复码</button>
    <button id="done">我已保存，进入 CRM-Car</button>
  </div>
  <p>换机或重装时：保留 <code>recovery.json</code> 与恢复码，设置环境变量
  <code>CRM_RECOVERY_CODE</code>（或把恢复码写入 0600 文件后设置 <code>CRM_RECOVERY_FILE</code>）即可解锁原库。</p>
  <p>如使用 Secret Service，登录系统密钥环后会自动读取；无 Secret Service 时使用数据目录下的
  <code>master.key</code>（权限 0600）。</p>
</main>
<script src="/first-run.js"></script>
</body></html>"#,
        storage = html_escape(&info.storage),
        recovery_code = html_escape(&info.recovery_code),
        recovery_path = html_escape(&info.recovery_path),
        token_attr = html_escape(token),
        key_source = html_escape(&info.key_source),
    )
}

// ---------------------------------------------------------------------------
// 导出落盘：Web 端把 Blob 字节 base64 交给命令；生产弹 GTK 保存对话框
// ---------------------------------------------------------------------------

fn safe_export_name(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches('.');
    let cleaned: String = base
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            {
                '_'
            } else {
                ch
            }
        })
        .collect();
    if cleaned.is_empty() {
        "export.csv".to_string()
    } else {
        cleaned.chars().take(180).collect()
    }
}

fn write_export_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("创建导出目录失败（{}）：{e}", parent.display()))?;
        }
    }
    let file_name = path
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("export.bin");
    let tmp = path.with_file_name(format!(".{file_name}.tmp"));
    let result = (|| -> std::io::Result<()> {
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("写入导出文件失败（{}）：{e}", path.display()));
    }
    Ok(())
}

fn show_save_dialog_on_main(name: &str) -> Result<Option<PathBuf>, String> {
    use gtk::prelude::*;
    let _ = gtk::init();
    let dialog = gtk::FileChooserDialog::with_buttons(
        Some("保存导出文件"),
        None::<&gtk::Window>,
        gtk::FileChooserAction::Save,
        &[
            ("取消", gtk::ResponseType::Cancel),
            ("保存", gtk::ResponseType::Accept),
        ],
    );
    dialog.set_modal(true);
    dialog.set_current_name(name);
    dialog.set_do_overwrite_confirmation(true);
    let ext = Path::new(name)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if let Some((label, pattern)) = match ext.as_str() {
        "csv" => Some(("CSV 文件", "*.csv")),
        "xlsx" => Some(("Excel 工作簿", "*.xlsx")),
        "png" => Some(("PNG 图片", "*.png")),
        _ => None,
    } {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(label));
        filter.add_pattern(pattern);
        dialog.add_filter(filter);
    }
    let response = dialog.run();
    let picked = if response == gtk::ResponseType::Accept {
        dialog.filename()
    } else {
        None
    };
    dialog.close();
    Ok(picked)
}

async fn pick_save_path(app: &AppHandle, name: &str) -> Result<Option<PathBuf>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let name = name.to_string();
    app.run_on_main_thread(move || {
        let picked = show_save_dialog_on_main(&name);
        let _ = tx.send(picked);
    })
    .map_err(|e| format!("无法在 UI 线程打开保存对话框：{e}"))?;
    rx.await
        .map_err(|_| "保存对话框未返回结果（UI 线程已退出）".to_string())?
}

#[tauri::command]
async fn save_export_file(
    app: AppHandle,
    file_name: String,
    data_base64: String,
) -> Result<Option<String>, String> {
    use base64::Engine;
    let name = safe_export_name(&file_name);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data_base64.as_bytes())
        .map_err(|_| "导出数据不是合法 base64".to_string())?;
    // 无头/自动化验收走显式目录；生产路径始终弹保存对话框。
    if let Some(dir) = std::env::var("CRM_EXPORT_DIR")
        .ok()
        .filter(|v| !v.trim().is_empty())
    {
        let path = PathBuf::from(dir).join(&name);
        write_export_file(&path, &bytes)?;
        return Ok(Some(path.to_string_lossy().to_string()));
    }
    match pick_save_path(&app, &name).await? {
        Some(path) => {
            write_export_file(&path, &bytes)?;
            Ok(Some(path.to_string_lossy().to_string()))
        }
        None => Ok(None),
    }
}

// ---------------------------------------------------------------------------
// 本地服务 / 桌面命令
// ---------------------------------------------------------------------------

#[tauri::command]
fn init_local_db(
    state: State<'_, AppState>,
    path: String,
    key_hex: String,
    password: String,
) -> Result<Value, String> {
    let key = MasterKey::from_hex(&key_hex).map_err(|e| e.message)?;
    let mut db = Db::open(std::path::Path::new(&path), &key).map_err(|e| e.message)?;
    db.migrate().map_err(|e| e.message)?;
    let admin_id = ensure_local_admin(&mut db, &password).map_err(|e| e.message)?;
    let user = store::load_user(db.conn(), &admin_id).map_err(|e| e.message)?;
    let actor = store::actor_from_user(&user, "desktop-local");
    let body = json!({"user_id": user.id.as_str(), "role": user.role_code.as_str(), "db": path});
    *state.0.lock().map_err(|_| "state lock")? = Some(Local { db, actor });
    Ok(body)
}

fn ensure_local_admin(db: &mut Db, password: &str) -> CoreResult<Id> {
    let count: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM user", [], |r| r.get(0))?;
    if count > 0 {
        return db
            .conn()
            .query_row("SELECT u.id FROM user u JOIN role r ON r.id=u.role_id WHERE r.code='admin' LIMIT 1", [], |r| r.get::<_, String>(0))
            .map_err(crm_core::AppError::from)
            .and_then(|s| Id::from_str_checked(&s));
    }
    let at = now();
    let root = Id::new();
    db.conn().execute(
        "INSERT INTO team (id,name,parent_id,path,active,created_at,created_by,updated_at,updated_by,row_version,origin_device_id) VALUES (?1,'总部',NULL,'/root/',1,?2,'system',?2,'system',1,'system')",
        rusqlite::params![root.as_str(), at],
    )?;
    let role_id = Id::new();
    for (id, code, name, scope) in [
        (&role_id, "admin", "系统管理员", "all"),
        (&Id::new(), "director", "销售总监", "all"),
        (&Id::new(), "manager", "销售经理", "team_tree"),
        (&Id::new(), "rep", "销售代表", "self"),
        (&Id::new(), "viewer", "只读", "all"),
    ] {
        db.conn().execute(
            "INSERT INTO role (id,code,name,scope,permissions_json,is_system,created_at,created_by,updated_at,updated_by,row_version,origin_device_id) VALUES (?1,?2,?3,?4,'{}',1,?5,'system',?5,'system',1,'system')",
            rusqlite::params![id.as_str(), code, name, scope, at],
        )?;
    }
    let admin = Id::new();
    let hash = crm_core::crypto::derive_key_argon2id(password, b"crm-car-local-admin")
        .map(|_| String::from("$argon2id$local-placeholder"))?;
    db.conn().execute(
        "INSERT INTO user (id,login,display_name,email,password_hash,password_algo,must_change_pwd,pwd_changed_at,role_id,team_id,status,locale,created_at,created_by,updated_at,updated_by,row_version,origin_device_id) VALUES (?1,'admin','系统管理员','admin@example.com',?2,'argon2id',0,?3,?4,?5,'active','zh-CN',?3,'system',?3,'system',1,'system')",
        rusqlite::params![admin.as_str(), hash, at, role_id.as_str(), root.as_str()],
    )?;
    Ok(admin)
}

fn with_local<T>(
    state: &State<'_, AppState>,
    f: impl FnOnce(&mut Local) -> Result<T, String>,
) -> Result<T, String> {
    let mut guard = state.0.lock().map_err(|_| "state lock")?;
    let local = guard.as_mut().ok_or_else(|| "本地库未初始化".to_string())?;
    f(local)
}

// ---------------------------------------------------------------------------
// S9.B3 附件客户端：HTTP 传输 + 最小命令接线（token 只进内存，不写日志）
// ---------------------------------------------------------------------------

struct HttpAttachmentTransport {
    server: String,
    token: String,
    online: bool,
}

fn content_range_start(raw: &str) -> Option<u64> {
    raw.trim()
        .strip_prefix("bytes ")?
        .split('-')
        .next()?
        .trim()
        .parse()
        .ok()
}

fn http_blob_reply(resp: ureq::Response) -> CoreResult<BlobReply> {
    let status = resp.status();
    let range_start = resp.header("Content-Range").and_then(content_range_start);
    let retry_after = resp
        .header("Retry-After")
        .and_then(|v| v.trim().parse::<u64>().ok());
    let mut body = Vec::new();
    let mut reader = resp.into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut complete = true;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&buf[..n]),
            // 连接中断：把已收字节交回客户端写 partial，下一轮用 Range 续传；
            // 不能返回 Err 丢掉已收到的字节。
            Err(_) => {
                complete = false;
                break;
            }
        }
    }
    Ok(BlobReply {
        status,
        body,
        content_range_start: range_start,
        complete,
        retry_after,
    })
}

impl AttachmentTransport for HttpAttachmentTransport {
    fn download(&self, attachment_id: &str, range_from: Option<u64>) -> CoreResult<BlobReply> {
        if !self.online {
            return Err(AppError::internal("E_OFFLINE：当前离线"));
        }
        let url = format!(
            "{}/attachments/{}/content",
            self.server.trim_end_matches('/'),
            attachment_id
        );
        let mut req = ureq::get(&url)
            .timeout(std::time::Duration::from_secs(30))
            .set("Authorization", &format!("Bearer {}", self.token));
        if let Some(from) = range_from {
            req = req.set("Range", &format!("bytes={from}-"));
        }
        match req.call() {
            Ok(resp) => http_blob_reply(resp),
            Err(ureq::Error::Status(_, resp)) => http_blob_reply(resp),
            Err(ureq::Error::Transport(t)) => {
                eprintln!("附件下载连接失败：{t}");
                Err(AppError::internal("E_OFFLINE：附件下载连接失败"))
            }
        }
    }

    fn is_online(&self) -> bool {
        self.online
    }
}

fn attachment_files() -> Result<DiskFiles, String> {
    DiskFiles::new(crm_core::ports::default_blob_root()).map_err(|e| e.message)
}

fn active_profile_key(boot: &Boot) -> Result<MasterKey, String> {
    let guard = boot.manager.lock().map_err(|_| "profile lock")?;
    let manager = guard
        .as_ref()
        .ok_or_else(|| "本地 profile 未初始化".to_string())?;
    let record = manager
        .active()
        .map(|active| active.record.clone())
        .ok_or_else(|| "无活跃 profile".to_string())?;
    manager
        .store
        .load_key(&record, manager.vault())
        .map_err(|e| e.message)
}

#[tauri::command]
fn attachment_enqueue(state: State<'_, AppState>, id: String) -> Result<Value, String> {
    with_local(&state, |local| {
        let files = attachment_files()?;
        let clock = crm_core::SystemClock;
        let client = AttachmentClient {
            db: &local.db,
            files: &files,
            key: local.db.key(),
            actor: &local.actor,
            clock: &clock,
            cfg: AttachmentClientConfig::default(),
        };
        let fetched = client.enqueue(&id).map_err(|e| e.message)?;
        Ok(json!({"state": fetched}))
    })
}

#[tauri::command]
fn attachment_process(
    state: State<'_, AppState>,
    boot: State<'_, Boot>,
    server: String,
    token: String,
    online: bool,
) -> Result<Value, String> {
    let key = active_profile_key(boot.inner())?;
    let transport = HttpAttachmentTransport {
        server,
        token: token.trim().to_string(),
        online,
    };
    with_local(&state, |local| {
        let files = attachment_files()?;
        let clock = crm_core::SystemClock;
        let client = AttachmentClient {
            db: &local.db,
            files: &files,
            key: &key,
            actor: &local.actor,
            clock: &clock,
            cfg: AttachmentClientConfig::default(),
        };
        let report = client.process(&transport).map_err(|e| e.message)?;
        let items = client.list_states().map_err(|e| e.message)?;
        Ok(json!({"report": report, "items": items}))
    })
}

#[tauri::command]
fn attachment_read_cached(state: State<'_, AppState>, id: String) -> Result<Value, String> {
    use base64::Engine;
    with_local(&state, |local| {
        let files = attachment_files()?;
        let clock = crm_core::SystemClock;
        let client = AttachmentClient {
            db: &local.db,
            files: &files,
            key: local.db.key(),
            actor: &local.actor,
            clock: &clock,
            cfg: AttachmentClientConfig::default(),
        };
        let bytes = client.read_cached(&id).map_err(|e| e.message)?;
        // 200MB 级响应后续应改流式/临时句柄；本期先给查看器最小可用通道。
        Ok(json!({
            "bytes_base64": base64::engine::general_purpose::STANDARD.encode(bytes),
        }))
    })
}

#[tauri::command]
fn attachment_read_internal(
    state: State<'_, AppState>,
    boot: State<'_, Boot>,
    server: String,
    token: String,
    online: bool,
    id: String,
) -> Result<Value, String> {
    use base64::Engine;
    let key = active_profile_key(boot.inner())?;
    let transport = HttpAttachmentTransport {
        server,
        token: token.trim().to_string(),
        online,
    };
    with_local(&state, |local| {
        let files = attachment_files()?;
        let clock = crm_core::SystemClock;
        let client = AttachmentClient {
            db: &local.db,
            files: &files,
            key: &key,
            actor: &local.actor,
            clock: &clock,
            cfg: AttachmentClientConfig::default(),
        };
        let bytes = client
            .read_internal_online(&id, &transport)
            .map_err(|e| e.message)?;
        Ok(json!({
            "bytes_base64": base64::engine::general_purpose::STANDARD.encode(bytes),
        }))
    })
}

#[tauri::command]
fn attachment_states(state: State<'_, AppState>) -> Result<Value, String> {
    with_local(&state, |local| {
        let files = attachment_files()?;
        let clock = crm_core::SystemClock;
        let client = AttachmentClient {
            db: &local.db,
            files: &files,
            key: local.db.key(),
            actor: &local.actor,
            clock: &clock,
            cfg: AttachmentClientConfig::default(),
        };
        let items = client.list_states().map_err(|e| e.message)?;
        let prefetch = client.prefetch_enabled().map_err(|e| e.message)?;
        let cached_bytes = client.cached_bytes().map_err(|e| e.message)?;
        Ok(json!({"items": items, "prefetch": prefetch, "cached_bytes": cached_bytes}))
    })
}

#[tauri::command]
fn local_list_accounts(state: State<'_, AppState>) -> Result<Value, String> {
    with_local(&state, |local| {
        let accounts =
            store::list_accounts(local.db.conn(), &local.actor, 200, 0).map_err(|e| e.message)?;
        let items: Vec<Value> = accounts
            .iter()
            .map(|a| {
                let path =
                    store::team_path(local.db.conn(), &a.team_id).unwrap_or_else(|_| "/".into());
                rules::mask_entity_json(
                    "account",
                    serde_json::to_value(a).unwrap_or(json!({})),
                    &local.actor,
                    &a.owner_id,
                    &path,
                )
            })
            .collect();
        Ok(json!({"items": items}))
    })
}

#[derive(Debug, Deserialize)]
pub struct NewAccountInput {
    pub name: String,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub tax_no: Option<String>,
}

#[tauri::command]
fn local_create_account(
    state: State<'_, AppState>,
    input: NewAccountInput,
) -> Result<Value, String> {
    with_local(&state, |local| {
        let at = now();
        let out = store::create_account(
            &mut local.db,
            &local.actor,
            &at,
            NewAccount {
                name: input.name,
                phone: input.phone,
                tax_no: input.tax_no,
                ..Default::default()
            },
        )
        .map_err(|e| e.message)?;
        match out {
            store::CreateAccountOutcome::Created(a) => {
                Ok(json!({"status": "created", "id": a.id.as_str()}))
            }
            store::CreateAccountOutcome::Duplicates(c) => {
                Ok(json!({"status": "duplicates", "candidates": c}))
            }
        }
    })
}

#[tauri::command]
fn local_metrics(state: State<'_, AppState>, start: String, end: String) -> Result<Value, String> {
    with_local(&state, |local| {
        let metrics =
            crm_core::metrics::compute_all(local.db.conn(), &start, &end).map_err(|e| e.message)?;
        Ok(json!({"metrics": metrics}))
    })
}

#[tauri::command]
fn local_sync_status(state: State<'_, AppState>) -> Result<Value, String> {
    with_local(&state, |local| {
        sync::sync_status(&local.db, &local.actor, &now()).map_err(|e| e.message)
    })
}

/// 桌面 → 服务端拉取（Tauri 侧走 ureq；错误原样返回给 UI，不静默丢数据）。
#[tauri::command]
fn sync_pull(server: String, token: String, since: i64) -> Result<Value, String> {
    let url = format!(
        "{}/sync/changes?since={}&limit=500",
        server.trim_end_matches('/'),
        since
    );
    let resp = ureq::get(&url)
        .set("Authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|e| e.to_string())?;
    resp.into_json::<Value>().map_err(|e| e.to_string())
}

#[tauri::command]
fn sync_push(server: String, token: String, changes: Value) -> Result<Value, String> {
    let url = format!("{}/sync/changes", server.trim_end_matches('/'));
    let resp = ureq::post(&url)
        .set("Authorization", &format!("Bearer {token}"))
        .set("Content-Type", "application/json")
        .send_json(json!({"changes": changes}))
        .map_err(|e| e.to_string())?;
    resp.into_json::<Value>().map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// S8.4-B 自动同步：HTTP 传输 + 后台循环 + 本地 /sync/run
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct HttpSyncTransport {
    base: String,
    token: String,
}

impl HttpSyncTransport {
    fn get(&self, path: &str) -> Result<Value, String> {
        let url = format!("{}{}", self.base.trim_end_matches('/'), path);
        ureq::get(&url)
            .set("Authorization", &format!("Bearer {}", self.token))
            .call()
            .map_err(|e| format!("GET {path} 失败：{e}"))?
            .into_json::<Value>()
            .map_err(|e| format!("GET {path} 响应不是 JSON：{e}"))
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        let url = format!("{}{}", self.base.trim_end_matches('/'), path);
        ureq::post(&url)
            .set("Authorization", &format!("Bearer {}", self.token))
            .set("Content-Type", "application/json")
            .send_json(body.clone())
            .map_err(|e| format!("POST {path} 失败：{e}"))?
            .into_json::<Value>()
            .map_err(|e| format!("POST {path} 响应不是 JSON：{e}"))
    }
}

impl SyncTransport for HttpSyncTransport {
    fn push(&self, changes: &[PushChange]) -> Result<Vec<PushResult>, String> {
        let body = json!({ "changes": changes });
        let value = self.post("/sync/changes", &body)?;
        let results = value.get("results").cloned().unwrap_or_else(|| json!([]));
        serde_json::from_value(results).map_err(|e| format!("解析 push 结果失败：{e}"))
    }

    fn pull(&self, since: i64, limit: i64) -> Result<PullBatch, String> {
        // include_own=1：设备需要拉回自己 push 产生的规范结果（merged/裁决后的 rv）。
        let value = self.get(&format!(
            "/sync/changes?since={since}&limit={limit}&include_own=1"
        ))?;
        let changes = value.get("changes").cloned().unwrap_or_else(|| json!([]));
        let changes =
            serde_json::from_value(changes).map_err(|e| format!("解析 pull 失败：{e}"))?;
        Ok(PullBatch {
            changes,
            next_since: value
                .get("next_since")
                .and_then(Value::as_i64)
                .unwrap_or(since),
            has_more: value
                .get("has_more")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    fn open_conflicts(&self) -> Result<Vec<ConflictRecord>, String> {
        let value = self.get("/conflicts")?;
        let items = value.get("items").cloned().unwrap_or_else(|| json!([]));
        serde_json::from_value(items).map_err(|e| format!("解析冲突列表失败：{e}"))
    }

    fn resolve_conflict(
        &self,
        id: &str,
        resolution: &str,
        fields: Option<serde_json::Map<String, Value>>,
    ) -> Result<(), String> {
        self.post(
            &format!("/conflicts/{id}/resolve"),
            &json!({"resolution": resolution, "fields": fields}),
        )?;
        Ok(())
    }
}

/// 桌面自动同步服务：与本地服务共用同一把 Db 锁；失败只记录，不影响本地 CRUD。
#[derive(Clone)]
struct SyncService {
    db: Arc<Mutex<Db>>,
    actor: Actor,
    transport: HttpSyncTransport,
    interval_secs: u64,
}

impl SyncService {
    fn run_once(&self) -> Result<SyncReport, String> {
        let mut guard = self.db.lock().map_err(|_| "本地库锁不可用".to_string())?;
        let now = crm_core::foundation::utc_now_iso();
        Ok(sync_client::sync_once(
            &mut guard,
            &self.actor,
            &now,
            &SyncConfig::default(),
            &self.transport,
        ))
    }
}

/// 配置来源：环境变量优先，其次库内 `sync_state`（设备 token 在加密库内）。
fn sync_service_from_config(db: &Arc<Mutex<Db>>, actor: &Actor) -> Option<SyncService> {
    let env_server = std::env::var("CRM_SYNC_SERVER")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let env_token = std::env::var("CRM_SYNC_TOKEN")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let (server, token) = match (env_server, env_token) {
        (Some(s), Some(t)) => {
            if let Ok(guard) = db.lock() {
                let _ = sync_client::set_remote_config(
                    &guard,
                    &s,
                    &t,
                    &crm_core::foundation::utc_now_iso(),
                );
            }
            (s, t)
        }
        _ => {
            let guard = db.lock().ok()?;
            sync_client::remote_config(&guard).ok().flatten()?
        }
    };
    let interval_secs = std::env::var("CRM_SYNC_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(30);
    Some(SyncService {
        db: db.clone(),
        actor: actor.clone(),
        transport: HttpSyncTransport {
            base: server,
            token,
        },
        interval_secs,
    })
}

fn spawn_sync_loop(service: Arc<SyncService>) {
    if service.interval_secs == 0 {
        return;
    }
    std::thread::spawn(move || loop {
        match service.run_once() {
            Ok(report) if !report.ok() => eprintln!("后台同步完成但有问题：{:?}", report.errors),
            Ok(_) => {}
            Err(e) => eprintln!("后台同步失败：{e}"),
        }
        std::thread::sleep(std::time::Duration::from_secs(service.interval_secs));
    });
}

/// 桌面本地路由：立即同步一次，供 UI/脚本触发（无配置时返回 409）。
async fn sync_run(
    state: axum::extract::State<Option<Arc<SyncService>>>,
) -> Result<axum::Json<Value>, (axum::http::StatusCode, String)> {
    let service: Option<Arc<SyncService>> = (*state).clone();
    let Some(service) = service else {
        return Err((
            axum::http::StatusCode::CONFLICT,
            "未配置远端同步：设置 CRM_SYNC_SERVER / CRM_SYNC_TOKEN".into(),
        ));
    };
    match tokio::task::spawn_blocking(move || service.run_once()).await {
        Ok(Ok(report)) => Ok(axum::Json(
            serde_json::to_value(&report).unwrap_or_else(|_| json!({})),
        )),
        Ok(Err(e)) => Err((axum::http::StatusCode::INTERNAL_SERVER_ERROR, e)),
        Err(e) => Err((
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("同步任务失败：{e}"),
        )),
    }
}

fn default_db_path() -> PathBuf {
    if let Ok(path) = std::env::var("CRM_DB") {
        return PathBuf::from(path);
    }
    let base = std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
                .join(".local")
                .join("share")
        });
    base.join("crm-car").join("crm.db")
}

fn load_master_key() -> Result<BootKey, String> {
    let db_path = default_db_path();
    let data_dir = db_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let libsecret = LibSecretProvider;
    let disable_secret = std::env::var("CRM_DISABLE_SECRET_SERVICE")
        .map(|v| v == "1")
        .unwrap_or(false);
    let provider = if disable_secret {
        None
    } else {
        Some(&libsecret as &dyn KeyProvider)
    };
    keyboot::resolve_key(
        &EnvSources::from_env(),
        &data_dir,
        provider,
        db_path.exists(),
    )
}

fn web_dist_dir(app: &AppHandle) -> Result<PathBuf, String> {
    if let Some(raw) = std::env::var("CRM_WEB_DIST")
        .ok()
        .filter(|v| !v.trim().is_empty())
    {
        let path = PathBuf::from(raw);
        if path.join("index.html").is_file() {
            return Ok(path);
        }
    }
    let dev = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("web")
        .join("dist");
    // 开发/调试构建优先用源码树里的最新 web/dist；target/debug/web-dist 是
    // tauri-build 在打包时复制的资源副本，可能落后于刚构建的 Web。
    #[cfg(debug_assertions)]
    if dev.join("index.html").is_file() {
        return Ok(dev);
    }
    if let Ok(resource) = app.path().resource_dir() {
        for candidate in [resource.join("web-dist"), resource.join("web-dist/dist")] {
            if candidate.join("index.html").is_file() {
                return Ok(candidate);
            }
        }
    }
    if dev.join("index.html").is_file() {
        return Ok(dev);
    }
    Err(format!(
        "找不到 Web 前端资源（resource_dir/web-dist 与 {}）；请先 pnpm --dir web build 或重新打包",
        dev.display()
    ))
}

fn local_admin_actor(db: &Db) -> CoreResult<Actor> {
    let raw: String = db.conn().query_row(
        "SELECT u.id FROM user u JOIN role r ON r.id=u.role_id WHERE r.code='admin' AND u.deleted_at IS NULL LIMIT 1",
        [],
        |r| r.get(0),
    )?;
    let id = Id::from_str_checked(&raw)?;
    let user = store::load_user(db.conn(), &id)?;
    Ok(store::actor_from_user(&user, "desktop-local"))
}

/// 进程级启动状态：必须放进 Tauri managed state，随进程存活；
/// `manager` 内持有 `runtime/active.lock`（flock）直到进程退出。
struct Boot {
    base: String,
    tray_db: Arc<Mutex<Db>>,
    tray_actor: Actor,
    sync_service: Option<Arc<SyncService>>,
    manager: Mutex<Option<ProfileManager>>,
}

fn now_iso() -> String {
    crm_core::foundation::utc_now_iso()
}

fn env_value(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// 最小本地 GTK 表单；无图形环境返回 None，由调用方提示使用环境变量。
fn gtk_form(title: &str, fields: &[(&str, bool)]) -> Option<Vec<String>> {
    use gtk::prelude::*;
    let _ = gtk::init();
    if !gtk::is_initialized() {
        return None;
    }
    let dialog = gtk::Dialog::with_buttons(
        Some(title),
        None::<&gtk::Window>,
        gtk::DialogFlags::MODAL,
        &[
            ("取消", gtk::ResponseType::Cancel),
            ("确定", gtk::ResponseType::Ok),
        ],
    );
    let grid = gtk::Grid::new();
    grid.set_row_spacing(8);
    grid.set_column_spacing(8);
    let mut entries = Vec::new();
    for (index, (label, secret)) in fields.iter().enumerate() {
        let row = index as i32;
        grid.attach(&gtk::Label::new(Some(label)), 0, row, 1, 1);
        let entry = gtk::Entry::new();
        entry.set_visibility(!secret);
        entry.set_activates_default(true);
        grid.attach(&entry, 1, row, 1, 1);
        entries.push(entry);
    }
    dialog.content_area().add(&grid);
    dialog.set_default_response(gtk::ResponseType::Ok);
    dialog.show_all();
    let response = dialog.run();
    let values = (response == gtk::ResponseType::Ok).then(|| {
        entries
            .iter()
            .map(|entry| entry.text().to_string())
            .collect()
    });
    dialog.close();
    values
}

fn ask_unlock_password(label: &str) -> Result<String, String> {
    if let Some(value) = env_value("CRM_PROFILE_UNLOCK") {
        return Ok(value);
    }
    gtk_form(
        &format!("解锁本地 profile：{label}"),
        &[("本地解锁密码", true)],
    )
    .and_then(|values| values.into_iter().next())
    .filter(|value| !value.is_empty())
    .ok_or_else(|| "需要本地解锁密码；无图形界面时请设置 CRM_PROFILE_UNLOCK".to_string())
}

/// 解锁策略：返回（是否可写会话, 是否用 server API 做 refresh）。
///
/// 没有配置 `server_url` 的 profile 是旧单用户库迁移来的本地库，没有可等待的
/// 服务端刷新；它必须保持可写，否则登录写 session 都会报
/// `attempt to write a readonly database`。配置了服务端的 profile 才走 API
/// 最佳努力 refresh（失败不影响本地可写）。
fn unlock_session_strategy(server_url: &str) -> (bool, bool) {
    (true, !server_url.trim().is_empty())
}

fn ask_first_login() -> Result<(String, String, String, String), String> {
    let server = env_value("CRM_FIRST_LOGIN_SERVER");
    let login = env_value("CRM_FIRST_LOGIN_LOGIN");
    let password = env_value("CRM_FIRST_LOGIN_PASSWORD");
    let unlock = env_value("CRM_FIRST_LOGIN_UNLOCK");
    if let (Some(server), Some(login), Some(password), Some(unlock)) =
        (server, login, password, unlock)
    {
        return Ok((server, login, password, unlock));
    }
    let fields = [
        ("服务器地址（https://…）", false),
        ("登录名", false),
        ("服务器密码", true),
        ("本地解锁密码（≥8 位）", true),
    ];
    let values = gtk_form("首次登录 CRM-Car", &fields).ok_or_else(|| {
        "首次登录需要联网与服务器信息；无图形界面时请设置 CRM_FIRST_LOGIN_SERVER/LOGIN/PASSWORD/UNLOCK"
            .to_string()
    })?;
    if values.len() != 4 || values.iter().any(|value| value.trim().is_empty()) {
        return Err("首次登录表单未填写完整".to_string());
    }
    Ok((
        values[0].clone(),
        values[1].clone(),
        values[2].clone(),
        values[3].clone(),
    ))
}

/// 桌面 `ProfileApi`：ureq 直连自托管 server，字段与 server/src/auth.rs 契约一致。
struct HttpProfileApi {
    base: String,
}

impl HttpProfileApi {
    fn new(base: &str) -> Self {
        HttpProfileApi {
            base: base.trim_end_matches('/').to_string(),
        }
    }

    fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        bearer: Option<&str>,
    ) -> CoreResult<Value> {
        let url = format!("{}{}", self.base, path);
        let request = if method == "GET" {
            ureq::get(&url)
        } else {
            ureq::post(&url)
        };
        let request = match bearer {
            Some(token) => request.set("Authorization", &format!("Bearer {token}")),
            None => request,
        };
        let response = match body {
            Some(body) => request.send_json(body),
            None => request.call(),
        };
        match response {
            Ok(response) => response.into_json::<Value>().map_err(|e| {
                AppError::new(
                    ErrorCode::Internal,
                    format!("解析 {method} {url} 响应失败：{e}"),
                )
            }),
            Err(ureq::Error::Status(code, response)) => {
                let text = response.into_string().unwrap_or_default();
                Err(AppError::new(
                    ErrorCode::Internal,
                    format!("{method} {url} 返回 {code}：{text}"),
                ))
            }
            Err(e) => Err(AppError::new(
                ErrorCode::Internal,
                format!("{method} {url} 请求失败：{e}"),
            )),
        }
    }
}

impl ProfileApi for HttpProfileApi {
    fn login(&self, login: &str, password: &str, device_id: &str) -> CoreResult<LoginGrant> {
        let value = self.send(
            "POST",
            "/auth/login",
            Some(json!({"login": login, "password": password, "device_id": device_id})),
            None,
        )?;
        let user = value
            .get("user")
            .ok_or_else(|| AppError::internal("登录响应缺少 user"))?;
        let token = |name: &str| -> CoreResult<String> {
            value
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| AppError::internal(format!("登录响应缺少 {name}")))
        };
        Ok(LoginGrant {
            user_id: user
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            login: user
                .get("login")
                .and_then(Value::as_str)
                .unwrap_or(login)
                .to_string(),
            display_name: user
                .get("display_name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            role_code: user
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            scope: user
                .get("scope")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            server_url: self.base.clone(),
            access_token: token("access_token")?,
            refresh_token: token("refresh_token")?,
        })
    }

    fn register_device(
        &self,
        device_id: &str,
        access_token: &str,
    ) -> CoreResult<DeviceRegistration> {
        let value = self.send(
            "POST",
            "/sync/devices",
            // 平台枚举必须与服务端迁移 device.platform CHECK 一致（本发行仅 Arch Linux 桌面）。
            Some(json!({"name": "CRM-Car desktop", "platform": "linux", "device_id": device_id})),
            Some(access_token),
        )?;
        Ok(DeviceRegistration {
            device_id: value
                .get("device_id")
                .and_then(Value::as_str)
                .unwrap_or(device_id)
                .to_string(),
            token: value
                .get("token")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::internal("注册设备响应缺少 token"))?
                .to_string(),
        })
    }

    fn fetch_identity(&self, user_id: &str, access_token: &str) -> CoreResult<IdentitySnapshot> {
        let value = self.send("GET", "/sync/identity?since=0", None, Some(access_token))?;
        let identity_epoch = value
            .get("identity_epoch")
            .and_then(Value::as_i64)
            .or_else(|| value.get("epoch").and_then(Value::as_i64))
            .unwrap_or(0);
        let empty = |epoch| IdentitySnapshot {
            identity_epoch: epoch,
            role_code: String::new(),
            scope: String::new(),
            display_name: String::new(),
        };
        let users = value
            .get("users")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let Some(user) = users.iter().find(|entry| {
            entry.get("entity_id").and_then(Value::as_str) == Some(user_id)
                || entry.pointer("/fields/id").and_then(Value::as_str) == Some(user_id)
        }) else {
            return Ok(empty(identity_epoch));
        };
        let fields = user.get("fields");
        let role_id = fields
            .and_then(|value| value.get("role_id"))
            .and_then(Value::as_str);
        let roles = value
            .get("roles")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let role = role_id.and_then(|role_id| {
            roles.iter().find(|entry| {
                entry.get("entity_id").and_then(Value::as_str) == Some(role_id)
                    || entry.pointer("/fields/id").and_then(Value::as_str) == Some(role_id)
            })
        });
        Ok(IdentitySnapshot {
            identity_epoch,
            role_code: role
                .and_then(|entry| entry.pointer("/fields/code"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            scope: role
                .and_then(|entry| entry.pointer("/fields/scope"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            display_name: fields
                .and_then(|value| value.get("display_name"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        })
    }

    fn refresh(&self, refresh_token: &str) -> CoreResult<TokenPair> {
        let value = self.send(
            "POST",
            "/auth/refresh",
            Some(json!({"refresh_token": refresh_token})),
            None,
        )?;
        let token = |name: &str| -> CoreResult<String> {
            value
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| AppError::internal(format!("刷新响应缺少 {name}")))
        };
        Ok(TokenPair {
            access_token: token("access_token")?,
            refresh_token: token("refresh_token")?,
        })
    }

    fn logout(&self, access_token: &str) -> CoreResult<()> {
        let url = format!("{}/auth/logout", self.base);
        match ureq::post(&url)
            .set("Authorization", &format!("Bearer {access_token}"))
            .call()
        {
            Ok(_) => Ok(()),
            // 已撤销/过期也视为幂等成功；网络错误交给调用方忽略。
            Err(ureq::Error::Status(_, _)) => Ok(()),
            Err(e) => Err(AppError::new(
                ErrorCode::Internal,
                format!("POST {url} 请求失败：{e}"),
            )),
        }
    }
}

/// 桌面本地优先：在进程内启动与 server 同一套 axum 路由 + 本地 SQLCipher 库，
/// Web UI 通过注入的 `__CRM_API_BASE__` 指向它；离线也能完成全部本地 CRUD。
fn start_local_server(app: &AppHandle) -> Result<Boot, String> {
    let legacy_path = default_db_path();
    let data_root = legacy_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    // 一进程一活：flock 必须先于任何库/密钥操作；失败立即以退出码 3 结束。
    let store = ProfileStore::new(&data_root);
    let vault = Arc::new(keyboot::profile_vault(&data_root)?);
    let mut manager = ProfileManager::new(store, vault);
    if let Err(err) = manager.acquire_process_lock() {
        eprintln!("E_PROFILE_LOCKED: {}", err.message);
        std::process::exit(profile::exit_code(&err));
    };
    // 启动闸门：只读 profile.json/目录，不打开数据库。
    let legacy_key = if manager
        .store
        .list()
        .map(|all| all.is_empty())
        .unwrap_or(false)
        && legacy_path.is_file()
    {
        load_master_key().ok().map(|boot| boot.key)
    } else {
        None
    };
    let gate = manager
        .prepare_boot(Some(&legacy_path), legacy_key.as_ref())
        .map_err(|e| format!("启动检查失败：{}", e.message))?;
    let now = now_iso();
    match gate {
        BootGate::Unlock { profile_id } => {
            let record = manager.store.load(&profile_id).map_err(|e| e.message)?;
            let password = ask_unlock_password(&record.login)?;
            let server_url = record.server_url.clone();
            let api = HttpProfileApi::new(&server_url);
            let (online, use_api) = unlock_session_strategy(&server_url);
            let api_ref: Option<&dyn ProfileApi> = if use_api { Some(&api) } else { None };
            manager
                .unlock_local(&profile_id, &password, online, api_ref, &now)
                .map_err(|e| {
                    fatal_dialog(&format!("本地解锁失败：{}", e.message));
                    e.message
                })?;
        }
        BootGate::FirstLogin => {
            let (server_url, login, server_password, unlock_password) = ask_first_login()?;
            let api = HttpProfileApi::new(&server_url);
            let req = FirstLoginRequest {
                login,
                server_password,
                server_url,
                unlock_password,
            };
            manager
                .first_login_online(true, &api, &req, &now)
                .map_err(|e| {
                    fatal_dialog(&format!("首次登录失败：{}", e.message));
                    e.message
                })?;
        }
        BootGate::LegacyMigrate { admin_login } => {
            let label = if admin_login.is_empty() {
                "旧库管理员"
            } else {
                admin_login.as_str()
            };
            let unlock_password = ask_unlock_password(label)?;
            let key = legacy_key
                .as_ref()
                .ok_or_else(|| "旧库主密钥不可用，无法迁移（原库与密钥保持原样）".to_string())?;
            let server_url = env_value("CRM_FIRST_LOGIN_SERVER").unwrap_or_default();
            let report = profile::migrate_legacy(
                &manager.store,
                manager.vault(),
                &legacy_path,
                key,
                &unlock_password,
                &server_url,
                &now,
            )
            .map_err(|e| {
                fatal_dialog(&format!("旧库迁移失败：{}", e.message));
                e.message
            })?;
            // 迁移成功后直接用新解锁密码打开新 profile（本地可写，无需联网）。
            manager
                .unlock_local(
                    &report.record.profile_id,
                    &unlock_password,
                    true,
                    None,
                    &now,
                )
                .map_err(|e| e.message)?;
        }
    }

    let (record, mode) = manager
        .active()
        .map(|active| (active.record.clone(), active.mode))
        .ok_or_else(|| "启动闸门未建立本地会话".to_string())?;
    let mut db = manager
        .take_db()
        .ok_or_else(|| "本地 profile 数据库未打开".to_string())?;
    if mode == SessionMode::ReadWrite {
        db.migrate().map_err(|e| e.message)?;
        let password =
            std::env::var("CRM_ADMIN_PASSWORD").unwrap_or_else(|_| "AdminPassw0rd!".to_string());
        let _ = bootstrap::ensure_admin(&mut db, &password)
            .map_err(|e| format!("本地初始化失败：{e:?}"))?;
    } else {
        // 离线只读解锁：连接级 query_only，本地服务只能读。
        db.conn().execute_batch("PRAGMA query_only = ON;").ok();
    }
    let boot_key = manager
        .store
        .load_key(&record, manager.vault())
        .map_err(|e| e.message)?;
    let bind = profile::loopback_addr(record.port);
    let base = format!("http://{bind}");
    let actor = local_admin_actor(&db).map_err(|e| e.message)?;

    let blob_root = crm_core::ports::default_blob_root();
    let files: Arc<dyn Files> =
        Arc::new(DiskFiles::new(&blob_root).map_err(|e| format!("附件目录不可用：{}", e.message))?);
    let state = ServerState::new(db, files, boot_key.clone(), Arc::new(crm_core::SystemClock));
    let tray_db = state.db.clone();
    let sync_service = sync_service_from_config(&tray_db, &actor).map(Arc::new);

    let dist = web_dist_dir(app)?;
    let index = dist.join("index.html");
    #[allow(unused_mut)]
    let mut app_router = crm_server::router(state);
    app_router = app_router.merge(
        axum::Router::new()
            .route("/sync/run", axum::routing::post(sync_run))
            .with_state(sync_service.clone()),
    );
    #[cfg(debug_assertions)]
    if std::env::var("CRM_DEV_EVAL").ok().as_deref() == Some("1") {
        app_router = app_router.route("/dev/eval", axum::routing::post(dev_eval));
        eprintln!("警告：CRM_DEV_EVAL=1，已启用本地 UI 自动化端点 /dev/eval（仅 debug 构建）");
    }

    let app_router = app_router
        .fallback_service(ServeDir::new(&dist).not_found_service(ServeFile::new(&index)))
        .layer(CorsLayer::permissive());
    let runtime =
        tokio::runtime::Runtime::new().map_err(|e| format!("创建 tokio runtime 失败：{e}"))?;
    let listener = runtime
        .block_on(TcpListener::bind(&bind))
        .map_err(|e| format!("本地服务绑定 {bind} 失败：{e}"))?;
    std::thread::spawn(move || {
        if let Err(e) = runtime.block_on(async move { axum::serve(listener, app_router).await }) {
            eprintln!("本地服务退出：{e}");
        }
    });
    Ok(Boot {
        base,
        tray_db,
        tray_actor: actor,
        sync_service,
        manager: Mutex::new(Some(manager)),
    })
}

fn bind_base() -> String {
    std::env::var("CRM_LOCAL_BIND").unwrap_or_else(|_| "127.0.0.1:18787".to_string())
}

// ---------------------------------------------------------------------------
// 托盘：显示/隐藏、同步状态、退出；关闭主窗口时隐藏而不是退出
// ---------------------------------------------------------------------------

fn sync_status_text(db: &Arc<Mutex<Db>>, actor: &Actor) -> String {
    match db.lock() {
        Ok(guard) => match sync::sync_status(&guard, actor, &now()) {
            Ok(status) => {
                let last = status
                    .get("last_sync_at")
                    .and_then(Value::as_str)
                    .unwrap_or("无");
                let conflicts = status
                    .get("conflict_count")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let pending = status
                    .get("pending_count")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                format!("同步状态：最近变更 {last} · 待推送 {pending} · 冲突 {conflicts}")
            }
            Err(e) => format!("同步状态：读取失败（{}）", e.message),
        },
        Err(_) => "同步状态：状态锁不可用".to_string(),
    }
}

fn toggle_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_visible().unwrap_or(false) {
            let _ = window.hide();
        } else {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

fn build_tray(
    app: &AppHandle,
    db: Arc<Mutex<Db>>,
    actor: Actor,
    sync_service: Option<Arc<SyncService>>,
) -> tauri::Result<()> {
    let toggle = MenuItemBuilder::with_id("toggle-window", "显示 / 隐藏主窗口").build(app)?;
    let sync_now = MenuItemBuilder::with_id("sync-now", "立即同步").build(app)?;
    let status: MenuItem<_> =
        MenuItemBuilder::with_id("sync-status", sync_status_text(&db, &actor)).build(app)?;
    let quit = MenuItemBuilder::with_id("quit", "退出 CRM-Car").build(app)?;
    let menu = MenuBuilder::new(app)
        .item(&toggle)
        .item(&sync_now)
        .item(&status)
        .separator()
        .item(&quit)
        .build()?;

    let mut tray = TrayIconBuilder::with_id("crm-car-tray")
        .tooltip("CRM-Car")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    let status_for_menu = status.clone();
    let db_for_menu = db.clone();
    let actor_for_menu = actor.clone();
    let service_for_menu = sync_service.clone();
    tray.on_menu_event(move |app, event| match event.id().as_ref() {
        "toggle-window" => toggle_window(app),
        "sync-now" => match &service_for_menu {
            Some(service) => {
                let service = service.clone();
                let _ = status_for_menu.set_text("同步状态：正在同步…");
                std::thread::spawn(move || match service.run_once() {
                    Ok(report) if !report.ok() => {
                        eprintln!("手动同步完成但有问题：{:?}", report.errors)
                    }
                    Ok(_) => {}
                    Err(e) => eprintln!("手动同步失败：{e}"),
                });
            }
            None => {
                let _ = status_for_menu
                    .set_text("同步状态：未配置远端（CRM_SYNC_SERVER / CRM_SYNC_TOKEN）");
            }
        },
        "sync-status" => {
            let text = sync_status_text(&db_for_menu, &actor_for_menu);
            let _ = status_for_menu.set_text(text);
        }
        "quit" => shutdown(app),
        _ => {}
    })
    .build(app)?;
    Ok(())
}

/// 退出前 best-effort 撤销 server 会话，然后清 active-profile、释放 flock（进程退出时）。
fn shutdown(app: &AppHandle) {
    if let Some(state) = app.try_state::<Boot>() {
        if let Ok(mut guard) = state.manager.lock() {
            if let Some(mut manager) = guard.take() {
                let base = manager
                    .active()
                    .map(|active| active.record.server_url.clone())
                    .unwrap_or_default();
                let api = HttpProfileApi::new(&base);
                let _ = manager.logout_with_api(&api);
            }
        }
    }
    app.exit(0);
}

pub fn run() {
    tauri::Builder::default()
        .manage(AppState(Mutex::new(None)))
        .setup(move |app| {
            #[cfg(debug_assertions)]
            let _ = DEV_APP.set(app.handle().clone());
            let boot = match start_local_server(app.handle()) {
                Ok(boot) => boot,
                Err(e) => {
                    fatal_dialog(&format!("CRM-Car 启动失败：\n{e}"));
                    std::process::exit(2);
                }
            };
            // Boot（含 flock/manager）放进 managed state，保证进程运行期间持锁。
            let _ = app.manage(boot);
            let (base, tray_db, tray_actor, sync_service) = {
                let state = app.state::<Boot>();
                (
                    state.base.clone(),
                    state.tray_db.clone(),
                    state.tray_actor.clone(),
                    state.sync_service.clone(),
                )
            };
            let script = format!("window.__CRM_API_BASE__={:?};", base);
            let url: tauri::Url = format!("{}/", base).parse().expect("local url");
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::External(url))
                .title("CRM-Car")
                .inner_size(1280.0, 800.0)
                .resizable(true)
                .initialization_script(&script)
                .build()?;
            // 无图形托盘宿主/沙箱（如自动化验收）可显式关闭托盘；默认仍创建。
            if std::env::var("CRM_DISABLE_TRAY").ok().as_deref() == Some("1") {
                eprintln!("CRM_DISABLE_TRAY=1：跳过托盘创建");
            } else {
                build_tray(app.handle(), tray_db, tray_actor, sync_service.clone())?;
            }
            if let Some(service) = sync_service {
                spawn_sync_loop(service);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            init_local_db,
            local_list_accounts,
            local_create_account,
            local_metrics,
            local_sync_status,
            sync_pull,
            sync_push,
            save_export_file,
            attachment_enqueue,
            attachment_process,
            attachment_states,
            attachment_read_cached,
            attachment_read_internal
        ])
        .run(tauri::generate_context!())
        .expect("tauri run");
}

/// 启动失败时在 UI 线程显示一个 GTK 错误对话框（setup 在主线程）。
fn fatal_dialog(message: &str) {
    eprintln!("{message}");
    use gtk::prelude::*;
    let _ = gtk::init();
    let dialog = gtk::MessageDialog::new(
        None::<&gtk::Window>,
        gtk::DialogFlags::MODAL,
        gtk::MessageType::Error,
        gtk::ButtonsType::Close,
        message,
    );
    dialog.set_title("CRM-Car 启动失败");
    let _ = dialog.run();
    dialog.close();
}

#[cfg(test)]
mod tests {
    use super::*;

    // 用 axum 临时端口按 server 真实契约断言 HttpProfileApi 的 5 条请求/响应。
    #[test]
    fn test_http_profile_api_contract() {
        use axum::extract::{Query, State};
        use axum::http::{HeaderMap, StatusCode};
        use axum::routing::{get, post};
        use axum::{Json, Router};
        use serde_json::json;
        use std::collections::HashMap;
        use std::sync::mpsc;

        const USER_ID: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
        const DEVICE_ID: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAW";

        #[derive(Clone)]
        struct Seen(std::sync::Arc<std::sync::Mutex<Vec<Value>>>);

        fn bearer(headers: &HeaderMap) -> String {
            headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string()
        }

        async fn login(State(seen): State<Seen>, Json(body): Json<Value>) -> Json<Value> {
            seen.0
                .lock()
                .unwrap()
                .push(json!({"endpoint": "login", "body": body}));
            Json(json!({
                "access_token": "access-1",
                "refresh_token": "refresh-1",
                "expires_in": 900,
                "must_change_pwd": false,
                "user": {
                    "id": USER_ID,
                    "login": "alice",
                    "display_name": "Alice",
                    "role": "rep",
                    "scope": "self",
                    "team_id": "team-1",
                    "locale": "zh-CN"
                }
            }))
        }

        async fn devices(
            State(seen): State<Seen>,
            headers: HeaderMap,
            Json(body): Json<Value>,
        ) -> Json<Value> {
            seen.0
                .lock()
                .unwrap()
                .push(json!({"endpoint": "devices", "auth": bearer(&headers), "body": body}));
            Json(
                json!({"device_id": body["device_id"], "token": "device-token-1", "platform": "linux"}),
            )
        }

        async fn identity(
            State(seen): State<Seen>,
            headers: HeaderMap,
            Query(query): Query<HashMap<String, String>>,
        ) -> Json<Value> {
            seen.0.lock().unwrap().push(json!({
                "endpoint": "identity",
                "auth": bearer(&headers),
                "since": query.get("since").cloned().unwrap_or_default(),
            }));
            Json(json!({
                "seq": 3,
                "epoch": 7,
                "identity_epoch": 7,
                "roles": [{
                    "seq": 1, "entity": "role", "entity_id": "role-1", "op": "upsert",
                    "row_version": 1, "fields": {"id": "role-1", "code": "rep", "scope": "self"},
                    "at": "2026-12-13T10:00:00Z"
                }],
                "teams": [],
                "users": [{
                    "seq": 2, "entity": "user", "entity_id": USER_ID, "op": "upsert",
                    "row_version": 1,
                    "fields": {"id": USER_ID, "login": "alice", "display_name": "Alice", "role_id": "role-1"},
                    "at": "2026-12-13T10:00:00Z"
                }]
            }))
        }

        async fn refresh(State(seen): State<Seen>, Json(body): Json<Value>) -> Json<Value> {
            seen.0
                .lock()
                .unwrap()
                .push(json!({"endpoint": "refresh", "body": body}));
            Json(
                json!({"access_token": "access-2", "refresh_token": "refresh-2", "expires_in": 900,
                        "must_change_pwd": false, "user": {"id": USER_ID}}),
            )
        }

        async fn logout(State(seen): State<Seen>, headers: HeaderMap) -> StatusCode {
            seen.0.lock().unwrap().push(json!({
                "endpoint": "logout",
                "auth": bearer(&headers),
            }));
            StatusCode::NO_CONTENT
        }

        let seen = Seen(std::sync::Arc::new(std::sync::Mutex::new(Vec::new())));
        let app = Router::new()
            .route("/auth/login", post(login))
            .route("/sync/devices", post(devices))
            .route("/sync/identity", get(identity))
            .route("/auth/refresh", post(refresh))
            .route("/auth/logout", post(logout))
            .with_state(seen.clone());
        let (ready_tx, ready_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
            runtime.block_on(async move {
                let listener = TcpListener::bind("127.0.0.1:0")
                    .await
                    .expect("bind test port");
                let addr = listener.local_addr().expect("local addr");
                ready_tx.send(addr).expect("report addr");
                axum::serve(listener, app).await.expect("serve test api");
            });
        });
        let addr = ready_rx.recv().expect("test api ready");
        let api = HttpProfileApi::new(&format!("http://{addr}"));

        // 登录 → 注册设备 → identity → refresh → logout
        let grant = api
            .login("alice", "ServerPass123", DEVICE_ID)
            .expect("login");
        assert_eq!(grant.user_id, USER_ID);
        assert_eq!(grant.role_code, "rep");
        assert_eq!(grant.access_token, "access-1");
        assert_eq!(grant.refresh_token, "refresh-1");

        let device = api
            .register_device(DEVICE_ID, &grant.access_token)
            .expect("register device");
        assert_eq!(device.device_id, DEVICE_ID);
        assert_eq!(device.token, "device-token-1");

        let identity = api
            .fetch_identity(&grant.user_id, &grant.access_token)
            .expect("identity");
        assert_eq!(identity.identity_epoch, 7);
        assert_eq!(identity.role_code, "rep");
        assert_eq!(identity.scope, "self");
        assert_eq!(identity.display_name, "Alice");

        let refreshed = api.refresh(&grant.refresh_token).expect("refresh");
        assert_eq!(refreshed.access_token, "access-2");
        assert_eq!(refreshed.refresh_token, "refresh-2");

        api.logout(&refreshed.access_token).expect("logout");

        let events = seen.0.lock().unwrap().clone();
        assert_eq!(events.len(), 5, "必须恰好 5 条契约请求：{events:?}");
        assert_eq!(events[0]["endpoint"], "login");
        assert_eq!(events[0]["body"]["login"], "alice");
        assert_eq!(events[0]["body"]["device_id"], DEVICE_ID);
        assert_eq!(events[1]["endpoint"], "devices");
        assert_eq!(events[1]["auth"], "Bearer access-1");
        assert_eq!(events[1]["body"]["device_id"], DEVICE_ID);
        assert_eq!(events[1]["body"]["platform"], "linux");
        assert_eq!(events[2]["endpoint"], "identity");
        assert_eq!(events[2]["auth"], "Bearer access-1");
        assert_eq!(events[2]["since"], "0");
        assert_eq!(events[3]["endpoint"], "refresh");
        assert_eq!(events[3]["body"]["refresh_token"], "refresh-1");
        assert_eq!(events[4]["endpoint"], "logout");
        assert_eq!(events[4]["auth"], "Bearer access-2");
    }

    #[test]
    fn test_safe_export_name_strips_paths() {
        assert_eq!(safe_export_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_export_name("客户/2026.csv"), "2026.csv");
        assert_eq!(safe_export_name("a\\b.xlsx"), "b.xlsx");
        assert_eq!(safe_export_name(""), "export.csv");
        assert_eq!(safe_export_name(".."), "export.csv");
        assert_eq!(safe_export_name("a:b?.csv"), "a_b_.csv");
        assert!(!safe_export_name(&"x".repeat(300)).contains('/'));
    }

    #[test]
    fn test_local_only_profile_unlocks_writable_without_server() {
        // 迁移来的本地 profile（server_url 为空）必须可写；否则登录写 session 失败。
        assert_eq!(unlock_session_strategy(""), (true, false));
        assert_eq!(unlock_session_strategy("   "), (true, false));
        // 配置了同步服务：仍可写，同时通过 API 做最佳努力 refresh。
        assert_eq!(
            unlock_session_strategy("https://crm.example.com"),
            (true, true)
        );
    }

    #[test]
    fn test_write_export_file_overwrites_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("accounts.csv");
        write_export_file(&path, b"a,b\n1,2\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a,b\n1,2\n");
        write_export_file(&path, b"a,b\n3,4\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a,b\n3,4\n");
        let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "不应残留临时文件");
    }
}
