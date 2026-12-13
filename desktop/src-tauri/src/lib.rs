//! CRM-Car 桌面壳：Tauri 2 命令层只做参数校验 + 调用 core 应用服务。
//! 本地库为 SQLCipher；主密钥由 libsecret 托管（生产）；本壳接受 host 注入的 key_hex 作为启动参数。

use crm_core::crypto::{KeyProvider, MasterKey};
use crm_core::foundation::{Id, Result as CoreResult};
use crm_core::models::*;
use crm_core::ports::MemoryFiles;
use crm_core::rules;
use crm_core::store::{self, Db};
use crm_core::sync;
use crm_server::{bootstrap, ServerState};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{Manager, State};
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

fn default_db_path() -> std::path::PathBuf {
    if let Ok(path) = std::env::var("CRM_DB") {
        return std::path::PathBuf::from(path);
    }
    let base = std::env::var("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            std::path::PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
                .join(".local")
                .join("share")
        });
    base.join("crm-car").join("crm.db")
}

fn load_master_key() -> Result<MasterKey, String> {
    if let Ok(hex) = bootstrap::key_hex_from_env() {
        return MasterKey::from_hex(&hex).map_err(|e| e.message);
    }
    // 没有显式注入时走 Secret Service（生产桌面正常登录由 PAM 解锁）。
    crm_core::crypto::LibSecretProvider.load().map_err(|e| {
        format!(
            "缺少主密钥（CRM_KEY_HEX/CRM_KEY_FILE 或 Secret Service）：{}",
            e.message
        )
    })
}

/// 桌面本地优先：在进程内启动与 server 同一套 axum 路由 + 本地 SQLCipher 库，
/// Web UI 通过注入的 `__CRM_API_BASE__` 指向它；离线也能完成全部本地 CRUD。
fn start_local_server() -> Result<String, String> {
    let path = default_db_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建本地库目录失败：{e}"))?;
    }
    let key = load_master_key()?;
    let mut db = Db::open(&path, &key).map_err(|e| e.message)?;
    db.migrate().map_err(|e| e.message)?;
    let password =
        std::env::var("CRM_ADMIN_PASSWORD").unwrap_or_else(|_| "AdminPassw0rd!".to_string());
    let _ = bootstrap::ensure_admin(&mut db, &password)
        .map_err(|e| format!("本地初始化失败：{e:?}"))?;
    let state = ServerState::new(
        db,
        Arc::new(MemoryFiles::new()),
        key,
        Arc::new(crm_core::SystemClock),
    );
    #[allow(unused_mut)]
    let mut app = crm_server::router(state);
    #[cfg(debug_assertions)]
    if std::env::var("CRM_DEV_EVAL").ok().as_deref() == Some("1") {
        app = app.route("/dev/eval", axum::routing::post(dev_eval));
        eprintln!("警告：CRM_DEV_EVAL=1，已启用本地 UI 自动化端点 /dev/eval（仅 debug 构建）");
    }
    // 让窗口直接加载本地 HTTP 资源：同源，避免 tauri:// → http://127.0.0.1 的
    // WebKit 本地网络/混合内容限制。生产打包时把 web/dist 放到固定路径即可。
    let dist = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("web")
        .join("dist");
    let index = dist.join("index.html");
    let app = app
        .fallback_service(ServeDir::new(&dist).not_found_service(ServeFile::new(&index)))
        .layer(CorsLayer::permissive());
    let bind = std::env::var("CRM_LOCAL_BIND").unwrap_or_else(|_| "127.0.0.1:18787".to_string());
    let runtime =
        tokio::runtime::Runtime::new().map_err(|e| format!("创建 tokio runtime 失败：{e}"))?;
    let listener = runtime
        .block_on(TcpListener::bind(&bind))
        .map_err(|e| format!("本地服务绑定 {bind} 失败：{e}"))?;
    std::thread::spawn(move || {
        if let Err(e) = runtime.block_on(async move { axum::serve(listener, app).await }) {
            eprintln!("本地服务退出：{e}");
        }
    });
    Ok(format!("http://{bind}"))
}

pub fn run() {
    let base = match start_local_server() {
        Ok(base) => base,
        Err(e) => {
            eprintln!("桌面本地服务启动失败：{e}");
            std::process::exit(2);
        }
    };
    let script = format!("window.__CRM_API_BASE__={base:?};");
    tauri::Builder::default()
        .manage(AppState(Mutex::new(None)))
        .setup(move |app| {
            #[cfg(debug_assertions)]
            let _ = DEV_APP.set(app.handle().clone());
            let url = format!("{base}/").parse().expect("local url");
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::External(url))
                .title("CRM-Car")
                .inner_size(1280.0, 800.0)
                .resizable(true)
                .initialization_script(&script)
                .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            init_local_db,
            local_list_accounts,
            local_create_account,
            local_metrics,
            local_sync_status,
            sync_pull,
            sync_push
        ])
        .run(tauri::generate_context!())
        .expect("tauri run");
}
