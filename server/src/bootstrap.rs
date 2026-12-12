use crate::auth;
use crate::error::ApiResult;
use crm_core::crypto::MasterKey;
use crm_core::foundation::Id;
use crm_core::store::{self, Db};
use rusqlite::params;

/// 空库初始化：3 团队 + 5 角色 + admin 用户（首登强制改密）。
pub fn ensure_admin(db: &mut Db, password: &str) -> ApiResult<String> {
    let count: i64 = db.conn().query_row("SELECT COUNT(*) FROM user", [], |r| r.get(0))?;
    if count > 0 {
        return Ok("exists".into());
    }
    let now = crm_core::foundation::utc_now_iso();
    let root = Id::new();
    let a = Id::new();
    let b = Id::new();
    for (id, name, parent, path) in [
        (&root, "总部", None::<String>, "/root/"),
        (&a, "华北", Some(root.as_str().to_string()), "/root/a/"),
        (&b, "华东", Some(root.as_str().to_string()), "/root/b/"),
    ] {
        db.conn().execute(
            "INSERT INTO team (id,name,parent_id,path,active,created_at,created_by,updated_at,updated_by,row_version,origin_device_id) VALUES (?1,?2,?3,?4,1,?5,'system',?5,'system',1,'system')",
            params![id.as_str(), name, parent, path, now],
        )?;
    }
    let roles = [("admin", "系统管理员", "all"), ("director", "销售总监", "all"), ("manager", "销售经理", "team_tree"), ("rep", "销售代表", "self"), ("viewer", "只读", "all")];
    let mut role_id = Id::new();
    for (code, name, scope) in roles {
        let id = if code == "admin" { role_id = role_id.clone(); role_id.clone() } else { Id::new() };
        db.conn().execute(
            "INSERT INTO role (id,code,name,scope,permissions_json,is_system,created_at,created_by,updated_at,updated_by,row_version,origin_device_id) VALUES (?1,?2,?3,?4,'{}',1,?5,'system',?5,'system',1,'system')",
            params![id.as_str(), code, name, scope, now],
        )?;
    }
    let admin_id = Id::new();
    let hash = auth::hash_password(password)?;
    db.conn().execute(
        "INSERT INTO user (id,login,display_name,email,password_hash,password_algo,must_change_pwd,pwd_changed_at,role_id,team_id,status,locale,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
         VALUES (?1,'admin','系统管理员','admin@example.com',?2,'argon2id',1,?3,?4,?5,'active','zh-CN',?3,'system',?3,'system',1,'system')",
        params![admin_id.as_str(), hash, now, role_id.as_str(), root.as_str()],
    )?;
    let _ = store::cache_epoch(db.conn(), "metrics")?;
    Ok(admin_id.as_str().to_string())
}

pub fn open_from_env() -> Result<(Db, MasterKey), String> {
    let path = std::env::var("CRM_DB").unwrap_or_else(|_| "data/crm-server.db".to_string());
    let key_hex = std::env::var("CRM_KEY_HEX").map_err(|_| "缺少 CRM_KEY_HEX（32 字节 hex；生产由 libsecret/恢复码提供）".to_string())?;
    let key = MasterKey::from_hex(&key_hex).map_err(|e| e.message)?;
    let path = std::path::PathBuf::from(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut db = Db::open(&path, &key).map_err(|e| e.message)?;
    db.migrate().map_err(|e| e.message)?;
    Ok((db, key))
}
