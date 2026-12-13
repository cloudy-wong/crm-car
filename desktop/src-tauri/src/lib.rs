//! CRM-Car 桌面壳：Tauri 2 命令层只做参数校验 + 调用 core 应用服务。
//! 本地库为 SQLCipher；主密钥由 libsecret 托管（生产）；本壳接受 host 注入的 key_hex 作为启动参数。

use crm_core::crypto::MasterKey;
use crm_core::foundation::{Id, Result as CoreResult};
use crm_core::models::*;
use crm_core::rules;
use crm_core::store::{self, Db};
use crm_core::sync;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Mutex;
use tauri::State;

pub struct Local {
    pub db: Db,
    pub actor: Actor,
}

pub struct AppState(pub Mutex<Option<Local>>);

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

pub fn run() {
    tauri::Builder::default()
        .manage(AppState(Mutex::new(None)))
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
