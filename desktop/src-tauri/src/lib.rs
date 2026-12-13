//! CRM-Car 桌面壳：Tauri 2 命令层只做参数校验 + 调用 core 应用服务。
//! 本地库为 SQLCipher；主密钥由 Secret Service / 0600 密钥文件 / 恢复码引导（见 `keyboot`）。
//! 本地服务同时提供 Web dist 与附件持久化；导出落盘走 GTK 保存对话框。

mod keyboot;

use crate::keyboot::{BootKey, EnvSources};
use crm_core::crypto::{KeyProvider, LibSecretProvider, MasterKey};
use crm_core::foundation::{Id, Result as CoreResult};
use crm_core::models::*;
use crm_core::ports::{DiskFiles, Files};
use crm_core::profile::{self, ProfileLock, ProfileRecord, ProfileStore};
use crm_core::rules;
use crm_core::store::{self, Db};
use crm_core::sync;
use crm_core::sync_client::{self, PullBatch, SyncConfig, SyncReport, SyncTransport};
use crm_server::{bootstrap, ServerState};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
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

struct Boot {
    base: String,
    first_run_url: Option<String>,
    tray_db: Arc<Mutex<Db>>,
    tray_actor: Actor,
    sync_service: Option<Arc<SyncService>>,
    /// 进程生命周期持有 `runtime/active.lock`；drop 即释放 flock。
    _process_lock: ProfileLock,
}

/// 桌面本地优先：在进程内启动与 server 同一套 axum 路由 + 本地 SQLCipher 库，
/// Web UI 通过注入的 `__CRM_API_BASE__` 指向它；离线也能完成全部本地 CRUD。
fn start_local_server(app: &AppHandle) -> Result<Boot, String> {
    let legacy_path = default_db_path();
    let data_root = legacy_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    // 一进程一活：先抢 flock，失败立即以退出码 3 结束，绝不触碰数据库。
    let process_lock = match ProfileLock::acquire(&data_root) {
        Ok(lock) => lock,
        Err(err) => {
            eprintln!("E_PROFILE_LOCKED: {}", err.message);
            std::process::exit(profile::exit_code(&err));
        }
    };
    let store = ProfileStore::new(&data_root);
    let selected: Option<ProfileRecord> = store
        .active()
        .ok()
        .flatten()
        .or_else(|| {
            store
                .list()
                .ok()
                .and_then(|all| all.into_iter().next().map(|r| r.profile_id))
        })
        .and_then(|id| store.load(&id).ok());
    let (path, bind) = match &selected {
        Some(record) => (
            store.profile_db(&record.profile_id),
            profile::loopback_addr(record.port),
        ),
        None => (legacy_path, bind_base()),
    };
    let base = format!("http://{bind}");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建本地库目录失败：{e}"))?;
    }
    let boot_key = match &selected {
        Some(record) => keyboot::resolve_profile_key(
            &EnvSources::from_env(),
            &store.profile_dir(&record.profile_id),
            &record.profile_id,
            path.is_file(),
        )?,
        None => load_master_key()?,
    };
    let mut db = Db::open(&path, &boot_key.key).map_err(|e| e.message)?;
    db.migrate().map_err(|e| e.message)?;
    let password =
        std::env::var("CRM_ADMIN_PASSWORD").unwrap_or_else(|_| "AdminPassw0rd!".to_string());
    let _ = bootstrap::ensure_admin(&mut db, &password)
        .map_err(|e| format!("本地初始化失败：{e:?}"))?;
    let actor = local_admin_actor(&db).map_err(|e| e.message)?;

    let blob_root = crm_core::ports::default_blob_root();
    let files: Arc<dyn Files> =
        Arc::new(DiskFiles::new(&blob_root).map_err(|e| format!("附件目录不可用：{}", e.message))?);
    let state = ServerState::new(
        db,
        files,
        boot_key.key.clone(),
        Arc::new(crm_core::SystemClock),
    );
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

    let mut first_run_url = None;
    if let Some(first) = boot_key.first_run {
        let info = FirstRunInfo {
            recovery_code: first.recovery_code,
            recovery_path: first.recovery_path.to_string_lossy().to_string(),
            storage: first.storage,
            key_source: boot_key.source.to_string(),
        };
        let gate = FirstRunGate::new(info);
        first_run_url = Some(gate.url(&base));
        app_router = app_router.merge(
            axum::Router::new()
                .route("/first-run", axum::routing::get(first_run_page))
                .route("/first-run.js", axum::routing::get(first_run_js))
                .route("/first-run/ack", axum::routing::post(first_run_ack))
                .with_state(gate),
        );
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
    #[cfg(debug_assertions)]
    if std::env::var("CRM_DEV_EVAL").ok().as_deref() == Some("1") {
        if let Some(url) = &first_run_url {
            eprintln!("首次启动引导（debug/CRM_DEV_EVAL）：{url}");
        } else {
            eprintln!("首次启动引导（debug/CRM_DEV_EVAL）：无（使用已有密钥）");
        }
    }
    Ok(Boot {
        base,
        first_run_url,
        tray_db,
        tray_actor: actor,
        sync_service,
        _process_lock: process_lock,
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
        "quit" => app.exit(0),
        _ => {}
    })
    .build(app)?;
    Ok(())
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
            let script = format!("window.__CRM_API_BASE__={:?};", boot.base);
            let url: tauri::Url = format!("{}/", boot.base).parse().expect("local url");
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::External(url))
                .title("CRM-Car")
                .inner_size(1280.0, 800.0)
                .resizable(true)
                .initialization_script(&script)
                .build()?;
            let sync_service = boot.sync_service.clone();
            // 无图形托盘宿主/沙箱（如自动化验收）可显式关闭托盘；默认仍创建。
            if std::env::var("CRM_DISABLE_TRAY").ok().as_deref() == Some("1") {
                eprintln!("CRM_DISABLE_TRAY=1：跳过托盘创建");
            } else {
                build_tray(
                    app.handle(),
                    boot.tray_db,
                    boot.tray_actor,
                    sync_service.clone(),
                )?;
            }
            if let Some(service) = sync_service {
                spawn_sync_loop(service);
            }
            if let Some(first_url) = boot.first_run_url {
                let parsed: tauri::Url = first_url
                    .parse()
                    .map_err(|e| format!("引导页 URL 无效：{e}"))?;
                tauri::WebviewWindowBuilder::new(
                    app,
                    "first-run",
                    tauri::WebviewUrl::External(parsed),
                )
                .title("CRM-Car 首次启动 · 主密钥与恢复码")
                .inner_size(780.0, 680.0)
                .resizable(false)
                .build()?;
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
            save_export_file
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
