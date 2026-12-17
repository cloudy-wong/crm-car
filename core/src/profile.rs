//! 桌面 profile / 多用户（S9.A4）。
//!
//! 目录布局（`$XDG_DATA_HOME/crm-car`，缺省 `~/.local/share/crm-car`）：
//!
//! ```text
//! profiles/<ulid>/{profile.json(0600), crm.db, master.key(可选,0600), .lock}
//! config/active-profile        # 只存 ulid
//! runtime/active.lock          # flock，进程生命周期持有
//! ```
//!
//! 约束：
//! - 一人一 profile（`user_id` 唯一）；不同用户不同目录/密钥/设备 token/同步游标/端口；
//! - 一进程一活 profile：`flock(runtime/active.lock, LOCK_EX|LOCK_NB)` 失败即
//!   `E_PROFILE_LOCKED`（退出码 3），此时不打开、不写数据库；
//! - 独立密钥：Secret Service `service=crm-car, account=profile:<ulid>`，不可用时回退
//!   `profiles/<ulid>/master.key`（0600）；独立 device token（server 只存 SHA-256）；
//! - 独立端口：`18000 + crc32(profile_id)%1000`，占用 +1 最多 20 次，只绑 `127.0.0.1`；
//! - 登录/解锁：首登必须联网；已建 profile 只校验本地 `unlock_hash`，断网只读；
//! - 迁移旧单用户库：`VACUUM INTO` → 校验 → 失败回滚并写 `migration.log`。

use crate::crypto::{derive_key_argon2id, MasterKey};
use crate::foundation::{sha256_hex, AppError, ErrorCode, Id, Result};
use crate::store::Db;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const PROFILE_JSON: &str = "profile.json";
pub const DB_FILE: &str = "crm.db";
pub const MASTER_KEY_FILE: &str = "master.key";
pub const PROFILE_LOCK_FILE: &str = ".lock";
pub const ACTIVE_PROFILE_FILE: &str = "active-profile";
pub const PROCESS_LOCK_FILE: &str = "active.lock";
pub const MIGRATION_LOG: &str = "migration.log";
pub const SECRET_SERVICE: &str = "crm-car";
pub const KEY_SOURCE_VAULT: &str = "secret-service";
pub const KEY_SOURCE_FILE: &str = "master-key-file";
pub const EXIT_PROFILE_LOCKED: i32 = 3;

// ---------------------------------------------------------------------------
// 文件权限（0700 目录 / 0600 文件）
// ---------------------------------------------------------------------------

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|e| AppError::internal(format!("设置权限 {} 失败：{e}", path.display())))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<()> {
    Ok(())
}

fn ensure_dir_0700(path: &Path) -> Result<()> {
    fs::create_dir_all(path)
        .map_err(|e| AppError::internal(format!("创建目录 {} 失败：{e}", path.display())))?;
    set_mode(path, 0o700)
}

fn write_0600(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        ensure_dir_0700(parent)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp)
            .map_err(|e| AppError::internal(format!("写入 {} 失败：{e}", tmp.display())))?;
        set_mode(&tmp, 0o600)?;
        f.write_all(bytes)
            .map_err(|e| AppError::internal(format!("写入 {} 失败：{e}", tmp.display())))?;
        f.sync_all().ok();
    }
    fs::rename(&tmp, path)
        .map_err(|e| AppError::internal(format!("落盘 {} 失败：{e}", path.display())))?;
    set_mode(path, 0o600)
}

fn read_0600(path: &Path) -> Result<Vec<u8>> {
    let mut f = fs::File::open(path)
        .map_err(|e| AppError::internal(format!("读取 {} 失败：{e}", path.display())))?;
    let mut out = Vec::new();
    f.read_to_end(&mut out)
        .map_err(|e| AppError::internal(format!("读取 {} 失败：{e}", path.display())))?;
    Ok(out)
}

// ---------------------------------------------------------------------------
// profile.json
// ---------------------------------------------------------------------------

/// `profile.json` 字段（design/identity.md §3.4）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileRecord {
    pub profile_id: String,
    pub user_id: String,
    pub login: String,
    pub display_name: String,
    pub role_code: String,
    pub scope: String,
    pub server_url: String,
    pub device_id: String,
    pub port: u16,
    pub sync_since: i64,
    pub identity_epoch: i64,
    pub key_source: String,
    pub unlock_salt: String,
    pub unlock_hash: String,
    pub created_at: String,
    pub last_used_at: String,
}

impl ProfileRecord {
    pub fn json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

#[derive(Debug, Clone)]
pub struct ProfileDraft {
    pub profile_id: Option<String>,
    pub user_id: String,
    pub login: String,
    pub display_name: String,
    pub role_code: String,
    pub scope: String,
    pub server_url: String,
    pub device_id: Option<String>,
    pub sync_since: i64,
    pub identity_epoch: i64,
    /// profile 解锁密码（独立于 server 密码）。首登必填。
    pub unlock_password: Option<String>,
}

impl ProfileDraft {
    pub fn new(
        user_id: impl Into<String>,
        login: impl Into<String>,
        display_name: impl Into<String>,
        role_code: impl Into<String>,
        scope: impl Into<String>,
        server_url: impl Into<String>,
        unlock_password: impl Into<String>,
    ) -> Self {
        ProfileDraft {
            profile_id: None,
            user_id: user_id.into(),
            login: login.into(),
            display_name: display_name.into(),
            role_code: role_code.into(),
            scope: scope.into(),
            server_url: server_url.into(),
            device_id: None,
            sync_since: 0,
            identity_epoch: 0,
            unlock_password: Some(unlock_password.into()),
        }
    }
}

// ---------------------------------------------------------------------------
// 密钥/token 保管
// ---------------------------------------------------------------------------

/// Secret Service / 文件回退的抽象；`account` 形如 `profile:<ulid>`、`device:<ulid>`。
pub trait SecretVault: Send + Sync {
    fn kind(&self) -> &'static str;
    fn put(&self, account: &str, secret: &str) -> Result<()>;
    fn get(&self, account: &str) -> Result<Option<String>>;
    fn remove(&self, account: &str) -> Result<()>;
}

/// 测试/受限环境：仅内存，不落盘。
#[derive(Default)]
pub struct MemoryVault {
    items: Mutex<BTreeMap<String, String>>,
}

impl MemoryVault {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretVault for MemoryVault {
    fn kind(&self) -> &'static str {
        "memory-test"
    }
    fn put(&self, account: &str, secret: &str) -> Result<()> {
        self.items
            .lock()
            .map_err(|_| AppError::internal("vault lock"))?
            .insert(account.to_string(), secret.to_string());
        Ok(())
    }
    fn get(&self, account: &str) -> Result<Option<String>> {
        Ok(self
            .items
            .lock()
            .map_err(|_| AppError::internal("vault lock"))?
            .get(account)
            .cloned())
    }
    fn remove(&self, account: &str) -> Result<()> {
        self.items
            .lock()
            .map_err(|_| AppError::internal("vault lock"))?
            .remove(account);
        Ok(())
    }
}

/// Secret Service 不可用时的 0600 文件回退；每个 account 一个文件，文件名做安全化处理。
pub struct FileVault {
    dir: PathBuf,
}

impl FileVault {
    pub fn new(dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        ensure_dir_0700(&dir)?;
        Ok(FileVault { dir })
    }

    fn path_for(&self, account: &str) -> PathBuf {
        let safe: String = account
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.dir.join(format!("{safe}.secret"))
    }
}

impl SecretVault for FileVault {
    fn kind(&self) -> &'static str {
        "file-fallback"
    }
    fn put(&self, account: &str, secret: &str) -> Result<()> {
        write_0600(&self.path_for(account), secret.as_bytes())
    }
    fn get(&self, account: &str) -> Result<Option<String>> {
        let path = self.path_for(account);
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = read_0600(&path)?;
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| AppError::internal("vault 内容不是 UTF-8"))
    }
    fn remove(&self, account: &str) -> Result<()> {
        let path = self.path_for(account);
        if path.is_file() {
            fs::remove_file(&path)
                .map_err(|e| AppError::internal(format!("删除 {} 失败：{e}", path.display())))?;
        }
        Ok(())
    }
}

pub fn profile_key_account(profile_id: &str) -> String {
    format!("profile:{profile_id}")
}

pub fn device_token_account(profile_id: &str) -> String {
    format!("device:{profile_id}")
}

/// 静默刷新用的 refresh token（server 轮换后覆盖保存）；退出时保留。
pub fn refresh_token_account(profile_id: &str) -> String {
    format!("refresh:{profile_id}")
}

/// 32 字节随机 device token（hex）。server 只存其 SHA-256。
pub fn generate_device_token() -> String {
    let mut raw = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw);
    hex::encode(raw)
}

/// server 侧只存该值；任何日志/证据不得出现 token 明文。
pub fn device_token_sha256(token: &str) -> String {
    sha256_hex(token.as_bytes())
}

// ---------------------------------------------------------------------------
// 路径与存储
// ---------------------------------------------------------------------------

pub struct ProfileStore {
    root: PathBuf,
}

impl ProfileStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        ProfileStore { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.root.join("profiles")
    }

    pub fn profile_dir(&self, profile_id: &str) -> PathBuf {
        self.profiles_dir().join(profile_id)
    }

    pub fn profile_json(&self, profile_id: &str) -> PathBuf {
        self.profile_dir(profile_id).join(PROFILE_JSON)
    }

    pub fn profile_db(&self, profile_id: &str) -> PathBuf {
        self.profile_dir(profile_id).join(DB_FILE)
    }

    pub fn profile_key_file(&self, profile_id: &str) -> PathBuf {
        self.profile_dir(profile_id).join(MASTER_KEY_FILE)
    }

    pub fn config_dir(&self) -> PathBuf {
        self.root.join("config")
    }

    pub fn active_profile_path(&self) -> PathBuf {
        self.config_dir().join(ACTIVE_PROFILE_FILE)
    }

    pub fn runtime_dir(&self) -> PathBuf {
        self.root.join("runtime")
    }

    pub fn process_lock_path(&self) -> PathBuf {
        self.runtime_dir().join(PROCESS_LOCK_FILE)
    }

    pub fn migration_log_path(&self) -> PathBuf {
        self.root.join(MIGRATION_LOG)
    }

    pub fn list(&self) -> Result<Vec<ProfileRecord>> {
        let dir = self.profiles_dir();
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        let entries = fs::read_dir(&dir)
            .map_err(|e| AppError::internal(format!("读取 {} 失败：{e}", dir.display())))?;
        for entry in entries {
            let entry =
                entry.map_err(|e| AppError::internal(format!("读取 profile 目录失败：{e}")))?;
            if !entry.path().is_dir() {
                continue;
            }
            let id = entry.file_name().to_string_lossy().to_string();
            if let Ok(rec) = self.load(&id) {
                out.push(rec);
            }
        }
        out.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then(a.profile_id.cmp(&b.profile_id))
        });
        Ok(out)
    }

    pub fn load(&self, profile_id: &str) -> Result<ProfileRecord> {
        validate_profile_id(profile_id)?;
        let path = self.profile_json(profile_id);
        if !path.is_file() {
            return Err(AppError::not_found(format!("profile 不存在：{profile_id}")));
        }
        let body = read_0600(&path)?;
        serde_json::from_slice(&body)
            .map_err(|e| AppError::internal(format!("profile.json 损坏（{profile_id}）：{e}")))
    }

    pub fn save(&self, record: &ProfileRecord) -> Result<()> {
        validate_profile_id(&record.profile_id)?;
        let body = serde_json::to_vec_pretty(record)
            .map_err(|e| AppError::internal(format!("profile.json 序列化失败：{e}")))?;
        write_0600(&self.profile_json(&record.profile_id), &body)
    }

    pub fn find_by_user(&self, user_id: &str) -> Result<Option<ProfileRecord>> {
        Ok(self.list()?.into_iter().find(|r| r.user_id == user_id))
    }

    pub fn active(&self) -> Result<Option<String>> {
        let path = self.active_profile_path();
        if !path.is_file() {
            return Ok(None);
        }
        let body = read_0600(&path)?;
        let id = String::from_utf8(body)
            .map_err(|_| AppError::internal("active-profile 内容损坏"))?
            .trim()
            .to_string();
        if id.is_empty() {
            Ok(None)
        } else {
            Ok(Some(id))
        }
    }

    pub fn set_active(&self, profile_id: &str) -> Result<()> {
        validate_profile_id(profile_id)?;
        write_0600(&self.active_profile_path(), profile_id.as_bytes())
    }

    pub fn clear_active(&self) -> Result<()> {
        let path = self.active_profile_path();
        if path.is_file() {
            fs::remove_file(&path)
                .map_err(|e| AppError::internal(format!("删除 {} 失败：{e}", path.display())))?;
        }
        Ok(())
    }

    /// 创建 profile：目录 0700、profile.json 0600、独立密钥与 device token、独立端口。
    pub fn create(
        &self,
        draft: &ProfileDraft,
        vault: &dyn SecretVault,
        now: &str,
    ) -> Result<ProfileRecord> {
        if draft.user_id.trim().is_empty() || draft.login.trim().is_empty() {
            return Err(AppError::validation("user_id/login 不能为空"));
        }
        // 一人一 profile：同一 user_id 复用已有 profile。
        if let Some(existing) = self.find_by_user(&draft.user_id)? {
            return Ok(existing);
        }
        let profile_id = draft
            .profile_id
            .clone()
            .unwrap_or_else(|| Id::new().as_str().to_string());
        validate_profile_id(&profile_id)?;
        let dir = self.profile_dir(&profile_id);
        ensure_dir_0700(&dir)?;

        let key = MasterKey::generate();
        let mut key_source = KEY_SOURCE_VAULT;
        if vault
            .put(&profile_key_account(&profile_id), &key.to_hex())
            .is_err()
        {
            key_source = KEY_SOURCE_FILE;
            write_0600(&self.profile_key_file(&profile_id), key.to_hex().as_bytes())?;
        }

        let token = generate_device_token();
        vault.put(&device_token_account(&profile_id), &token)?;

        let reserved: Vec<u16> = self.list()?.into_iter().map(|r| r.port).collect();
        let port = allocate_port(&profile_id, &reserved)?;

        let mut record = ProfileRecord {
            profile_id: profile_id.clone(),
            user_id: draft.user_id.clone(),
            login: draft.login.clone(),
            display_name: draft.display_name.clone(),
            role_code: draft.role_code.clone(),
            scope: draft.scope.clone(),
            server_url: draft.server_url.clone(),
            device_id: draft
                .device_id
                .clone()
                .unwrap_or_else(|| format!("dev-{}", Id::new().as_str())),
            port,
            sync_since: draft.sync_since,
            identity_epoch: draft.identity_epoch,
            key_source: key_source.to_string(),
            unlock_salt: String::new(),
            unlock_hash: String::new(),
            created_at: now.to_string(),
            last_used_at: now.to_string(),
        };
        if let Some(pwd) = draft.unlock_password.as_deref() {
            set_unlock_password(&mut record, pwd)?;
        }
        self.save(&record)?;
        Ok(record)
    }

    /// 读取 profile 主密钥：Secret Service → profile 内 `master.key`（0600）。
    pub fn load_key(&self, record: &ProfileRecord, vault: &dyn SecretVault) -> Result<MasterKey> {
        if let Some(hex) = vault.get(&profile_key_account(&record.profile_id))? {
            return MasterKey::from_hex(&hex);
        }
        let path = self.profile_key_file(&record.profile_id);
        if path.is_file() {
            let body = read_0600(&path)?;
            let hex =
                String::from_utf8(body).map_err(|_| AppError::internal("master.key 内容损坏"))?;
            return MasterKey::from_hex(&hex);
        }
        Err(AppError::not_found(format!(
            "profile {} 的主密钥不可用（Secret Service 与 master.key 均缺失）",
            record.profile_id
        )))
    }

    pub fn delete(&self, profile_id: &str) -> Result<()> {
        validate_profile_id(profile_id)?;
        let dir = self.profile_dir(profile_id);
        if dir.is_dir() {
            fs::remove_dir_all(&dir).map_err(|e| {
                AppError::internal(format!("删除 profile 目录 {} 失败：{e}", dir.display()))
            })?;
        }
        if self.active()?.as_deref() == Some(profile_id) {
            self.clear_active()?;
        }
        Ok(())
    }

    fn append_migration_log(&self, message: &str) -> Result<()> {
        let path = self.migration_log_path();
        let line = format!("{} {}\n", now_utc_iso(), message);
        if path.is_file() {
            let mut body = read_0600(&path)?;
            body.extend_from_slice(line.as_bytes());
            write_0600(&path, &body)
        } else {
            write_0600(&path, line.as_bytes())
        }
    }
}

fn now_utc_iso() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn validate_profile_id(profile_id: &str) -> Result<()> {
    if profile_id.is_empty()
        || profile_id.len() > 64
        || !profile_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(AppError::validation("profile_id 非法"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 解锁密码（Argon2id，独立于 server 密码）
// ---------------------------------------------------------------------------

pub fn set_unlock_password(record: &mut ProfileRecord, password: &str) -> Result<()> {
    if password.chars().count() < 8 {
        return Err(AppError::validation("profile 解锁密码至少 8 位"));
    }
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let hash = derive_key_argon2id(password, &salt)?;
    record.unlock_salt = hex::encode(salt);
    record.unlock_hash = hex::encode(hash);
    Ok(())
}

pub fn verify_unlock_password(record: &ProfileRecord, password: &str) -> bool {
    if record.unlock_salt.is_empty() || record.unlock_hash.is_empty() {
        return false;
    }
    let Ok(salt) = hex::decode(&record.unlock_salt) else {
        return false;
    };
    let Ok(expected) = hex::decode(&record.unlock_hash) else {
        return false;
    };
    let Ok(actual) = derive_key_argon2id(password, &salt) else {
        return false;
    };
    expected.len() == actual.len() && expected == actual
}

// ---------------------------------------------------------------------------
// 端口：18000 + crc32(profile_id)%1000，占用 +1 最多 20 次，只绑 127.0.0.1
// ---------------------------------------------------------------------------

pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for b in bytes {
        crc ^= *b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

pub fn base_port(profile_id: &str) -> u16 {
    18000 + (crc32_ieee(profile_id.as_bytes()) % 1000) as u16
}

/// 仅绑定 127.0.0.1；返回给本地 API 的地址。
pub fn loopback_addr(port: u16) -> String {
    format!("127.0.0.1:{port}")
}

fn port_bindable(port: u16) -> bool {
    std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// 在 [base, base+20) 内找第一个未被其它 profile 占用且本机可绑定的端口。
pub fn allocate_port(profile_id: &str, reserved: &[u16]) -> Result<u16> {
    let base = base_port(profile_id);
    for step in 0..20u16 {
        let port = 18000 + ((base - 18000 + step) % 1000);
        if reserved.contains(&port) {
            continue;
        }
        if port_bindable(port) {
            return Ok(port);
        }
    }
    Err(
        AppError::conflict("profile 端口分配失败（连续 20 个端口被占用）")
            .with_details(serde_json::json!({"reason": "E_PORT_EXHAUSTED"})),
    )
}

// ---------------------------------------------------------------------------
// 进程锁：flock(runtime/active.lock, LOCK_EX|LOCK_NB)
// ---------------------------------------------------------------------------

#[cfg(unix)]
mod unix_flock {
    extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }
    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;
    const LOCK_UN: i32 = 8;

    pub fn try_lock_exclusive(file: &std::fs::File) -> std::io::Result<()> {
        use std::os::unix::io::AsRawFd;
        let rc = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
        if rc == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }

    pub fn unlock(file: &std::fs::File) {
        use std::os::unix::io::AsRawFd;
        unsafe {
            flock(file.as_raw_fd(), LOCK_UN);
        }
    }
}

pub struct ProfileLock {
    file: Option<fs::File>,
    path: PathBuf,
}

impl ProfileLock {
    /// 失败返回 `E_PROFILE_LOCKED`（退出码 3），调用方不得再打开/写数据库。
    pub fn acquire(root: &Path) -> Result<Self> {
        let path = root.join("runtime").join(PROCESS_LOCK_FILE);
        if let Some(parent) = path.parent() {
            ensure_dir_0700(parent)?;
        }
        let file = fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| AppError::internal(format!("打开进程锁 {} 失败：{e}", path.display())))?;
        set_mode(&path, 0o600)?;
        #[cfg(unix)]
        {
            if let Err(e) = unix_flock::try_lock_exclusive(&file) {
                return Err(AppError::new(
                    ErrorCode::Locked,
                    "已有 CRM-Car 进程持有 profile 锁；请先退出当前实例（切换账号也必须先退出）",
                )
                .with_details(serde_json::json!({
                    "reason": "E_PROFILE_LOCKED",
                    "exit_code": EXIT_PROFILE_LOCKED,
                    "os_error": e.to_string()
                })));
            }
        }
        // 只写 pid，便于诊断；不写任何密钥/token。
        let mut f = &file;
        let _ = f.set_len(0);
        let _ = write!(f, "pid={}\n", std::process::id());
        Ok(ProfileLock {
            file: Some(file),
            path,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ProfileLock {
    fn drop(&mut self) {
        if let Some(file) = self.file.take() {
            #[cfg(unix)]
            unix_flock::unlock(&file);
            drop(file);
        }
    }
}

/// `E_PROFILE_LOCKED` → 3；其它错误 → 1。桌面入口据此设置进程退出码。
pub fn exit_code(err: &AppError) -> i32 {
    match err
        .details
        .as_ref()
        .and_then(|d| d.get("reason"))
        .and_then(|v| v.as_str())
    {
        Some("E_PROFILE_LOCKED") => EXIT_PROFILE_LOCKED,
        _ => 1,
    }
}

// ---------------------------------------------------------------------------
// 登录/刷新端口（宿主用 HTTP 实现；测试用 fake 验证调用次数）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct LoginGrant {
    pub user_id: String,
    pub login: String,
    pub display_name: String,
    pub role_code: String,
    pub scope: String,
    pub server_url: String,
    pub access_token: String,
    pub refresh_token: String,
}

#[derive(Debug, Clone)]
pub struct IdentitySnapshot {
    pub identity_epoch: i64,
    pub role_code: String,
    pub scope: String,
    pub display_name: String,
}

pub trait ProfileApi: Send + Sync {
    fn login(&self, login: &str, password: &str, device_id: &str) -> Result<LoginGrant>;
    /// `POST /sync/devices`：server 生成 device token 并在响应返回。
    fn register_device(&self, device_id: &str, access_token: &str) -> Result<DeviceRegistration>;
    /// `GET /sync/identity?since=0`，按 user_id 取本人角色/范围。
    fn fetch_identity(&self, user_id: &str, access_token: &str) -> Result<IdentitySnapshot>;
    /// 用 refresh token 换新；server 会轮换并返回新的 access+refresh。
    fn refresh(&self, refresh_token: &str) -> Result<TokenPair>;
    /// 退出时 best-effort 撤销 access 会话。
    fn logout(&self, access_token: &str) -> Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenPair {
    pub access_token: String,
    pub refresh_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceRegistration {
    pub device_id: String,
    pub token: String,
}

/// 启动闸门：桌面壳必须先按此收集输入，绝不绕过本地 unlock_hash 直接开库。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BootGate {
    /// 已有 profile：校验本地解锁密码（优先 active）。
    Unlock { profile_id: String },
    /// 无 profile 且无旧库：必须联网首登。
    FirstLogin,
    /// 无 profile 但存在旧单用户库：输入新解锁密码后迁移。
    LegacyMigrate { admin_login: String },
}

// ---------------------------------------------------------------------------
// 会话：一进程一活 profile
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionMode {
    ReadWrite,
    ReadOnly,
}

#[derive(Debug, Clone)]
pub struct FirstLoginRequest {
    pub login: String,
    pub server_password: String,
    pub server_url: String,
    /// 首次登录必须设置的 profile 解锁密码（独立于 server 密码）。
    pub unlock_password: String,
}

pub struct ActiveProfile {
    pub record: ProfileRecord,
    pub mode: SessionMode,
    pub token: Option<String>,
    db: Option<Db>,
}

impl ActiveProfile {
    pub fn db(&self) -> Option<&Db> {
        self.db.as_ref()
    }
}

pub struct ProfileManager {
    pub store: ProfileStore,
    vault: Arc<dyn SecretVault>,
    lock: Option<ProfileLock>,
    active: Option<ActiveProfile>,
}

impl ProfileManager {
    pub fn new(store: ProfileStore, vault: Arc<dyn SecretVault>) -> Self {
        ProfileManager {
            store,
            vault,
            lock: None,
            active: None,
        }
    }

    pub fn vault(&self) -> &dyn SecretVault {
        &*self.vault
    }

    pub fn lock_held(&self) -> bool {
        self.lock.is_some()
    }

    pub fn active(&self) -> Option<&ActiveProfile> {
        self.active.as_ref()
    }

    /// 进程启动第一步：拿不到锁立即失败，绝不触碰数据库。
    pub fn acquire_process_lock(&mut self) -> Result<()> {
        if self.lock.is_none() {
            self.lock = Some(ProfileLock::acquire(self.store.root())?);
        }
        Ok(())
    }

    pub fn ensure_process_lock(&mut self) -> Result<()> {
        if self.lock.is_none() {
            self.acquire_process_lock()?;
        }
        Ok(())
    }

    /// 启动闸门判定（不打开、不写数据库）：
    /// 有 profile → `Unlock`（active 优先）；否则有旧单用户库 → `LegacyMigrate`；否则 `FirstLogin`。
    pub fn prepare_boot(
        &self,
        legacy_db: Option<&Path>,
        legacy_key: Option<&MasterKey>,
    ) -> Result<BootGate> {
        let profiles = self.store.list()?;
        if !profiles.is_empty() {
            let active = self.store.active()?;
            let chosen = active
                .as_deref()
                .and_then(|id| profiles.iter().find(|r| r.profile_id == id))
                .or_else(|| profiles.last())
                .ok_or_else(|| AppError::internal("profile 列表非空但无法选择"))?;
            return Ok(BootGate::Unlock {
                profile_id: chosen.profile_id.clone(),
            });
        }
        if let Some(path) = legacy_db.filter(|p| p.is_file()) {
            let admin_login = legacy_key
                .and_then(|key| Db::open(path, key).ok())
                .and_then(|db| read_legacy_admin(&db).ok())
                .map(|admin| admin.login)
                .unwrap_or_default();
            return Ok(BootGate::LegacyMigrate { admin_login });
        }
        Ok(BootGate::FirstLogin)
    }

    /// 把会话库的所有权交给桌面本地服务；ProfileManager 继续持有锁与 token 供退出使用。
    pub fn take_db(&mut self) -> Option<Db> {
        self.active.as_mut().and_then(|active| active.db.take())
    }

    /// 已建 profile 的本地解锁：只校验本地 `unlock_hash`，不请求 server。
    /// `online=true` 时静默尝试 refresh（失败忽略）；`online=false` 只读。
    pub fn unlock_local(
        &mut self,
        profile_id: &str,
        password: &str,
        online: bool,
        api: Option<&dyn ProfileApi>,
        now: &str,
    ) -> Result<SessionMode> {
        if self.active.is_some() {
            return Err(switch_requires_exit());
        }
        self.ensure_process_lock()?;
        let mut record = self.store.load(profile_id)?;
        if !verify_unlock_password(&record, password) {
            return Err(AppError::denied("profile 解锁密码错误")
                .with_details(serde_json::json!({"reason": "E_UNLOCK_FAILED"})));
        }
        let key = self.store.load_key(&record, &*self.vault)?;
        let db_path = self.store.profile_db(profile_id);
        if !db_path.is_file() {
            return Err(AppError::not_found(format!(
                "profile {profile_id} 的数据库不存在：{}",
                db_path.display()
            )));
        }
        let db = Db::open(&db_path, &key)?;
        let mut token = None;
        let mode = if online {
            // 静默刷新必须用 refresh token（device token 不能换 access）。
            if let Some(api) = api {
                if let Some(refresh) = self.vault.get(&refresh_token_account(profile_id))? {
                    if let Ok(pair) = api.refresh(&refresh) {
                        self.vault
                            .put(&refresh_token_account(profile_id), &pair.refresh_token)?;
                        token = Some(pair.access_token);
                    }
                }
            }
            SessionMode::ReadWrite
        } else {
            // 本地只读：连接级 query_only，防止离线时写入。
            db.conn().execute_batch("PRAGMA query_only = ON;").ok();
            SessionMode::ReadOnly
        };
        record.last_used_at = now.to_string();
        self.store.save(&record)?;
        self.store.set_active(profile_id)?;
        self.active = Some(ActiveProfile {
            record,
            mode,
            token,
            db: Some(db),
        });
        Ok(mode)
    }

    /// 首次登录：必须联网；login → 建 profile/密钥 → 设解锁密码 → 注册设备 → 拉 identity。
    pub fn first_login_online(
        &mut self,
        online: bool,
        api: &dyn ProfileApi,
        req: &FirstLoginRequest,
        now: &str,
    ) -> Result<ProfileRecord> {
        if !online {
            return Err(
                AppError::denied("首次登录必须联网（本地没有该用户的 profile）")
                    .with_details(serde_json::json!({"reason": "E_FIRST_LOGIN_OFFLINE"})),
            );
        }
        if self.active.is_some() {
            return Err(switch_requires_exit());
        }
        self.ensure_process_lock()?;

        // server 的 device_id 必须是 ULID（register_device 用 Id::from_str_checked 校验）。
        let device_id = Id::new().as_str().to_string();
        let grant = api.login(&req.login, &req.server_password, &device_id)?;
        let profile_id = match self.store.find_by_user(&grant.user_id)? {
            Some(existing) => existing.profile_id,
            None => {
                let draft = ProfileDraft {
                    profile_id: None,
                    user_id: grant.user_id.clone(),
                    login: grant.login.clone(),
                    display_name: grant.display_name.clone(),
                    role_code: grant.role_code.clone(),
                    scope: grant.scope.clone(),
                    server_url: req.server_url.clone(),
                    device_id: Some(device_id.clone()),
                    sync_since: 0,
                    identity_epoch: 0,
                    unlock_password: Some(req.unlock_password.clone()),
                };
                self.store.create(&draft, &*self.vault, now)?.profile_id
            }
        };
        let mut record = self.store.load(&profile_id)?;
        if record.unlock_hash.is_empty() {
            set_unlock_password(&mut record, &req.unlock_password)?;
            self.store.save(&record)?;
        }
        // 注册设备：server 生成 token 并返回，保存到 vault（server 侧只存 SHA-256）。
        let device = api.register_device(&record.device_id, &grant.access_token)?;
        if !device.device_id.is_empty() {
            record.device_id = device.device_id.clone();
        }
        self.vault
            .put(&device_token_account(&profile_id), &device.token)?;
        // refresh token 单独保管，供下次静默刷新；access 只存在内存会话。
        self.vault
            .put(&refresh_token_account(&profile_id), &grant.refresh_token)?;
        let identity = api.fetch_identity(&record.user_id, &grant.access_token)?;
        record.identity_epoch = identity.identity_epoch;
        record.role_code = identity.role_code;
        record.scope = identity.scope;
        record.display_name = identity.display_name;
        record.last_used_at = now.to_string();
        self.store.save(&record)?;

        let key = self.store.load_key(&record, &*self.vault)?;
        let mut db = Db::open(&self.store.profile_db(&record.profile_id), &key)?;
        db.migrate()?;
        self.store.set_active(&record.profile_id)?;
        let returned = record.clone();
        self.active = Some(ActiveProfile {
            record,
            mode: SessionMode::ReadWrite,
            token: Some(grant.access_token.clone()),
            db: Some(db),
        });
        let _ = grant.access_token; // 访问 token 只存在内存会话，不落 profile.json
        Ok(returned)
    }

    /// 未退出当前 profile 时禁止切换（同一进程不打开第二个库）。
    pub fn switch_to(&mut self, target_profile_id: &str) -> Result<()> {
        if let Some(active) = &self.active {
            return Err(AppError::validation(format!(
                "切换账号前必须先退出当前 profile（{}）",
                active.record.profile_id
            ))
            .with_details(serde_json::json!({
                "reason": "E_SWITCH_REQUIRES_EXIT",
                "active_profile_id": active.record.profile_id
            })));
        }
        if !self.store.profile_json(target_profile_id).is_file() {
            return Err(AppError::not_found(format!(
                "profile 不存在：{target_profile_id}"
            )));
        }
        self.ensure_process_lock()?;
        Ok(())
    }

    /// 退出：清内存 token/关闭库 → 清 active-profile → 释放 flock。
    /// device token 与 refresh token 保留在 vault（下次解锁可静默刷新）。
    pub fn logout(&mut self) -> Result<()> {
        if let Some(active) = self.active.take() {
            let _ = active.token; // 明文 access token 只用于调用方 logout；此处不落日志/不删 vault
            drop(active.db);
        }
        self.store.clear_active()?;
        self.lock = None;
        Ok(())
    }

    /// 供桌面壳退出时先 best-effort 调 server logout，再调用 `logout`。
    pub fn logout_with_api(&mut self, api: &dyn ProfileApi) -> Result<()> {
        if let Some(active) = &self.active {
            if let Some(token) = active.token.as_deref() {
                let _ = api.logout(token);
            }
        }
        self.logout()
    }
}

fn switch_requires_exit() -> AppError {
    AppError::validation("已有活动 profile；切换账号必须先退出")
        .with_details(serde_json::json!({"reason": "E_SWITCH_REQUIRES_EXIT"}))
}

// ---------------------------------------------------------------------------
// 迁移旧单用户库
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct MigrationReport {
    pub record: ProfileRecord,
    pub row_counts: BTreeMap<String, i64>,
}

struct LegacyAdmin {
    user_id: String,
    login: String,
    display_name: String,
    role_code: String,
    scope: String,
}

fn read_legacy_admin(db: &Db) -> Result<LegacyAdmin> {
    let count: i64 = db.conn().query_row(
        "SELECT COUNT(*) FROM user u JOIN role r ON r.id = u.role_id WHERE r.code = 'admin'",
        [],
        |r| r.get(0),
    )?;
    if count != 1 {
        return Err(AppError::validation(format!(
            "旧库 admin 用户必须唯一，实际 {count}"
        )));
    }
    db.conn()
        .query_row(
            "SELECT u.id, u.login, u.display_name, r.code, r.scope \
             FROM user u JOIN role r ON r.id = u.role_id WHERE r.code = 'admin'",
            [],
            |r| {
                Ok(LegacyAdmin {
                    user_id: r.get(0)?,
                    login: r.get(1)?,
                    display_name: r.get(2)?,
                    role_code: r.get(3)?,
                    scope: r.get(4)?,
                })
            },
        )
        .map_err(AppError::from)
}

fn table_counts(db: &Db) -> Result<BTreeMap<String, i64>> {
    let names: Vec<String> = {
        let mut stmt = db
            .conn()
            .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    let mut out = BTreeMap::new();
    for name in names {
        let count: i64 = db.conn().query_row(
            &format!("SELECT COUNT(*) FROM \"{}\"", name.replace('"', "\"\"")),
            [],
            |r| r.get(0),
        )?;
        out.insert(name, count);
    }
    Ok(out)
}

fn validate_migrated(
    db: &Db,
    legacy_counts: &BTreeMap<String, i64>,
) -> Result<BTreeMap<String, i64>> {
    let integrity: String = db
        .conn()
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if integrity != "ok" {
        return Err(AppError::validation(format!(
            "迁移后 integrity_check 失败：{integrity}"
        )));
    }
    let version = db.user_version()?;
    // 跟随迁移数组当前版本（0006 注册后为 5），B2 再加迁移不会断。
    let expected_version = crate::store::MIGRATIONS.len() as i64;
    if version != expected_version {
        return Err(AppError::validation(format!(
            "迁移后 user_version 应为 {expected_version}，实际 {version}"
        )));
    }
    read_legacy_admin(db)?;
    let new_counts = table_counts(db)?;
    for (table, old) in legacy_counts {
        let new = new_counts.get(table).copied().unwrap_or(-1);
        if *old != new {
            return Err(AppError::validation(format!(
                "迁移后表 {table} 计数不一致：旧 {old} / 新 {new}"
            )));
        }
    }
    Ok(new_counts)
}

/// 把旧单用户库迁入 admin profile。
///
/// 失败时删除新 profile 目录、保留原库与密钥，并向 `migration.log` 追加回退记录。
pub fn migrate_legacy(
    store: &ProfileStore,
    vault: &dyn SecretVault,
    legacy_db_path: &Path,
    legacy_key: &MasterKey,
    unlock_password: &str,
    server_url: &str,
    now: &str,
) -> Result<MigrationReport> {
    if !legacy_db_path.is_file() {
        return Err(AppError::not_found(format!(
            "旧库不存在：{}",
            legacy_db_path.display()
        )));
    }
    if unlock_password.chars().count() < 8 {
        return Err(AppError::validation("profile 解锁密码至少 8 位"));
    }

    let legacy = Db::open(legacy_db_path, legacy_key)?;
    let admin = read_legacy_admin(&legacy)?;
    if let Some(existing) = store.find_by_user(&admin.user_id)? {
        return Err(AppError::conflict(format!(
            "用户 {} 已有 profile：{}",
            admin.login, existing.profile_id
        )));
    }
    let legacy_counts = table_counts(&legacy)?;
    let profile_id = Id::new().as_str().to_string();
    let dir = store.profile_dir(&profile_id);
    ensure_dir_0700(&dir)?;

    let result = (|| -> Result<MigrationReport> {
        let dest = store.profile_db(&profile_id);
        let escaped = dest.to_string_lossy().replace('\'', "''");
        legacy
            .conn()
            .execute_batch(&format!("VACUUM INTO '{escaped}';"))?;

        // 关联旧主密钥：优先 Secret Service，失败写 profile 内 0600 master.key。
        let mut key_source = KEY_SOURCE_VAULT;
        if vault
            .put(&profile_key_account(&profile_id), &legacy_key.to_hex())
            .is_err()
        {
            key_source = KEY_SOURCE_FILE;
            write_0600(
                &store.profile_key_file(&profile_id),
                legacy_key.to_hex().as_bytes(),
            )?;
        }
        let token = generate_device_token();
        vault.put(&device_token_account(&profile_id), &token)?;

        // 校验新库（用同一把钥匙打开）。
        // 旧单用户库可能是任意历史版本（如 user_version=2），复制后必须先补齐
        // 未执行的迁移，再校验版本；直接校验会把所有旧版本库误判为迁移失败。
        let mut migrated = Db::open(&dest, legacy_key)?;
        migrated.migrate()?;
        let new_counts = validate_migrated(&migrated, &legacy_counts)?;
        drop(migrated);

        let reserved: Vec<u16> = store.list()?.into_iter().map(|r| r.port).collect();
        let port = allocate_port(&profile_id, &reserved)?;
        let mut record = ProfileRecord {
            profile_id: profile_id.clone(),
            user_id: admin.user_id.clone(),
            login: admin.login.clone(),
            display_name: admin.display_name.clone(),
            role_code: admin.role_code.clone(),
            scope: admin.scope.clone(),
            server_url: server_url.to_string(),
            device_id: format!("dev-{}", Id::new().as_str()),
            port,
            sync_since: 0,
            identity_epoch: 0,
            key_source: key_source.to_string(),
            unlock_salt: String::new(),
            unlock_hash: String::new(),
            created_at: now.to_string(),
            last_used_at: now.to_string(),
        };
        set_unlock_password(&mut record, unlock_password)?;
        store.save(&record)?;
        store.set_active(&record.profile_id)?;
        Ok(MigrationReport {
            record,
            row_counts: new_counts,
        })
    })();

    match result {
        Ok(report) => Ok(report),
        Err(err) => {
            // 回滚：删除新 profile 目录；原库/密钥不动。
            if dir.is_dir() {
                let _ = fs::remove_dir_all(&dir);
            }
            let _ = vault.remove(&device_token_account(&profile_id));
            let _ = vault.remove(&profile_key_account(&profile_id));
            let _ = store.append_migration_log(&format!(
                "rollback: profile={profile_id} legacy={} error={}",
                legacy_db_path.display(),
                err.message
            ));
            Err(AppError::new(
                err.code,
                format!("迁移失败，已回滚（原库保留）：{}", err.message),
            )
            .with_details(serde_json::json!({
                "reason": "E_MIGRATE_ROLLED_BACK",
                "profile_id": profile_id
            })))
        }
    }
}
