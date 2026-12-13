use crate::auth;
use crate::error::ApiResult;
use crm_core::crypto::MasterKey;
use crm_core::foundation::Id;
use crm_core::store::{self, Db};
use rusqlite::params;

/// 空库初始化：3 团队 + 5 角色 + admin 用户（首登强制改密）。
pub fn ensure_admin(db: &mut Db, password: &str) -> ApiResult<String> {
    let count: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM user", [], |r| r.get(0))?;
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
    let roles = [
        ("admin", "系统管理员", "all"),
        ("director", "销售总监", "all"),
        ("manager", "销售经理", "team_tree"),
        ("rep", "销售代表", "self"),
        ("viewer", "只读", "all"),
    ];
    let mut role_id = Id::new();
    for (code, name, scope) in roles {
        let id = if code == "admin" {
            role_id = role_id.clone();
            role_id.clone()
        } else {
            Id::new()
        };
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
    let key_hex = key_hex_from_env()?;
    let key = MasterKey::from_hex(&key_hex).map_err(|e| e.message)?;
    let path = std::path::PathBuf::from(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut db = Db::open(&path, &key).map_err(|e| e.message)?;
    db.migrate().map_err(|e| e.message)?;
    Ok((db, key))
}

/// 主密钥来源（生产/无 PAM 环境推荐显式注入，不依赖 keyring 的 session 临时集合）：
/// 1. `CRM_KEY_HEX`：开发/测试；
/// 2. `CRM_KEY_FILE`：文件内容为 hex，权限必须是 0600/0400；
/// 3. systemd 凭据：`$CREDENTIALS_DIRECTORY/crm_key`（`LoadCredential=crm_key:/etc/crm/crm.key`）。
pub fn key_hex_from_env() -> Result<String, String> {
    key_from_sources(
        std::env::var("CRM_KEY_HEX").ok(),
        std::env::var("CRM_KEY_FILE").ok(),
        std::env::var("CREDENTIALS_DIRECTORY").ok(),
    )
}

pub fn key_from_sources(
    hex: Option<String>,
    key_file: Option<String>,
    credentials_dir: Option<String>,
) -> Result<String, String> {
    if let Some(hex) = hex.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        return Ok(hex);
    }
    if let Some(path) = key_file
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        return read_key_file(std::path::Path::new(&path), "CRM_KEY_FILE");
    }
    if let Some(dir) = credentials_dir
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        let path = std::path::Path::new(&dir).join("crm_key");
        if path.exists() {
            return read_key_file(&path, "systemd 凭据");
        }
    }
    Err("缺少主密钥：设置 CRM_KEY_HEX，或用 CRM_KEY_FILE / systemd 凭据（$CREDENTIALS_DIRECTORY/crm_key，权限 0600）".into())
}

/// 读取密钥文件：拒绝组/其他用户可读，拒绝空文件；内容为 64 位 hex（由 `MasterKey::from_hex` 再校验）。
pub fn read_key_file(path: &std::path::Path, source: &str) -> Result<String, String> {
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("{source} 读取失败（{}）：{e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{source} 不是普通文件：{}", path.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(format!(
                "{source} 权限过宽（{:o}），要求仅属主可读（0600 或 0400）：{}",
                mode,
                path.display()
            ));
        }
    }
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("{source} 读取失败（{}）：{e}", path.display()))?;
    let hex = text.trim();
    if hex.is_empty() {
        return Err(format!("{source} 为空：{}", path.display()));
    }
    Ok(hex.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn write_secret(path: &std::path::Path, mode: u32) {
        std::fs::write(path, "00112233445566778899aabbccddeeff\n").unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn test_s8_2_key_source_priority_and_key_file() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("crm.key");
        write_secret(&path, 0o600);
        assert_eq!(
            key_from_sources(Some("aa".into()), Some(path.display().to_string()), None).unwrap(),
            "aa"
        );
        assert_eq!(
            key_from_sources(None, Some(path.display().to_string()), None).unwrap(),
            "00112233445566778899aabbccddeeff"
        );
    }

    #[test]
    fn test_s8_2_key_file_rejects_group_readable_and_empty() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("crm.key");
        write_secret(&path, 0o644);
        let err = read_key_file(&path, "CRM_KEY_FILE").unwrap_err();
        assert!(err.contains("权限过宽"), "{err}");

        let empty = dir.path().join("empty.key");
        std::fs::write(&empty, "\n").unwrap();
        std::fs::set_permissions(&empty, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(read_key_file(&empty, "CRM_KEY_FILE")
            .unwrap_err()
            .contains("为空"));
    }

    #[test]
    fn test_s8_2_systemd_credentials_dir() {
        let dir = tempfile::TempDir::new().unwrap();
        let cred = dir.path().join("crm_key");
        write_secret(&cred, 0o400);
        assert_eq!(
            key_from_sources(None, None, Some(dir.path().display().to_string())).unwrap(),
            "00112233445566778899aabbccddeeff"
        );
        let empty_dir = tempfile::TempDir::new().unwrap();
        let err =
            key_from_sources(None, None, Some(empty_dir.path().display().to_string())).unwrap_err();
        assert!(err.contains("缺少主密钥"), "{err}");
    }
}
