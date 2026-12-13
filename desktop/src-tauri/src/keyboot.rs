//! 首次启动/重启时的主密钥解析与引导。
//!
//! 优先级（与 `docs/STATUS.md`、报告 §8 一致）：
//! 1. `CRM_KEY_HEX` / `CRM_KEY_FILE` / systemd 凭据（开发、测试、服务器）；
//! 2. 恢复码 `CRM_RECOVERY_CODE` / `CRM_RECOVERY_FILE` + 数据目录下 `recovery.json`；
//! 3. Secret Service（`libsecret` / PAM 解锁的 login collection）；
//! 4. 数据目录下 0600 的 `master.key`（无 Secret Service 时的首次启动降级）；
//! 5. 首次启动：生成新密钥，优先写 Secret Service，写不进去就写 0600 密钥文件；
//!    同时生成恢复码与 `recovery.json`，由宿主在首次启动对话框里展示一次。
//!
//! 密钥明文只保存在内存；`master.key`/`recovery.json` 权限 0600；错误信息不含密钥内容。

use crm_core::crypto::{
    generate_recovery_code, unwrap_key_with_recovery, wrap_key_with_recovery, KeyProvider,
    MasterKey, ProfileSecretProvider, RecoveryBlob,
};
use crm_core::profile::{device_token_account, profile_key_account, FileVault, SecretVault};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const KEY_FILE_NAME: &str = "master.key";
pub const RECOVERY_FILE_NAME: &str = "recovery.json";

/// 宿主环境变量（集中解析，便于测试注入）。
#[derive(Debug, Default, Clone)]
pub struct EnvSources {
    pub key_hex: Option<String>,
    pub key_file: Option<String>,
    pub credentials_dir: Option<String>,
    pub recovery_code: Option<String>,
    pub recovery_file: Option<String>,
}

impl EnvSources {
    pub fn from_env() -> Self {
        Self {
            key_hex: std::env::var("CRM_KEY_HEX").ok(),
            key_file: std::env::var("CRM_KEY_FILE").ok(),
            credentials_dir: std::env::var("CREDENTIALS_DIRECTORY").ok(),
            recovery_code: std::env::var("CRM_RECOVERY_CODE").ok(),
            recovery_file: std::env::var("CRM_RECOVERY_FILE").ok(),
        }
    }

    fn has_explicit_key(&self) -> bool {
        [&self.key_hex, &self.key_file, &self.credentials_dir]
            .into_iter()
            .any(|v| v.as_deref().map(str::trim).is_some_and(|s| !s.is_empty()))
    }
}

// ---------------------------------------------------------------------------
// 多 profile：Secret Service（service=crm-car, account=...）→ 0600 文件回退
// ---------------------------------------------------------------------------

/// Secret Service 实现：account 为 `profile:<ulid>` / `device:<ulid>`。
pub struct SecretToolVault;

impl SecretVault for SecretToolVault {
    fn kind(&self) -> &'static str {
        "secret-service"
    }
    fn put(&self, account: &str, secret: &str) -> crm_core::foundation::Result<()> {
        ProfileSecretProvider::new(account).store_secret(secret)
    }
    fn get(&self, account: &str) -> crm_core::foundation::Result<Option<String>> {
        ProfileSecretProvider::new(account).load_secret()
    }
    fn remove(&self, account: &str) -> crm_core::foundation::Result<()> {
        ProfileSecretProvider::new(account).delete_secret()
    }
}

/// 优先 Secret Service，不可用时回退 `secrets/<account>.secret`（0600）。
pub struct FallbackVault {
    pub primary: SecretToolVault,
    pub fallback: FileVault,
}

impl SecretVault for FallbackVault {
    fn kind(&self) -> &'static str {
        "secret-service-or-file"
    }
    fn put(&self, account: &str, secret: &str) -> crm_core::foundation::Result<()> {
        match self.primary.put(account, secret) {
            Ok(()) => Ok(()),
            Err(_) => self.fallback.put(account, secret),
        }
    }
    fn get(&self, account: &str) -> crm_core::foundation::Result<Option<String>> {
        match self.primary.get(account) {
            Ok(Some(v)) => Ok(Some(v)),
            _ => self.fallback.get(account),
        }
    }
    fn remove(&self, account: &str) -> crm_core::foundation::Result<()> {
        let _ = self.primary.remove(account);
        self.fallback.remove(account)
    }
}

/// 桌面 profile 的密钥/token 保管（Secret Service 优先，回退 0600 文件）。
pub fn profile_vault(data_root: &Path) -> Result<FallbackVault, String> {
    let fallback = FileVault::new(data_root.join("secrets")).map_err(|e| e.message)?;
    Ok(FallbackVault {
        primary: SecretToolVault,
        fallback,
    })
}

/// profile 分级密钥：env/恢复码 → `service=crm-car, account=profile:<ulid>` →
/// `profiles/<ulid>/master.key`（0600）。
pub fn resolve_profile_key(
    env: &EnvSources,
    profile_dir: &Path,
    profile_id: &str,
    db_exists: bool,
) -> Result<BootKey, String> {
    let disable_secret = std::env::var("CRM_DISABLE_SECRET_SERVICE")
        .map(|v| v == "1")
        .unwrap_or(false);
    let provider = ProfileSecretProvider::new(profile_key_account(profile_id));
    let provider_ref: Option<&dyn KeyProvider> = if disable_secret {
        None
    } else {
        Some(&provider as &dyn KeyProvider)
    };
    resolve_key(env, profile_dir, provider_ref, db_exists)
}

/// 第一次启动时由宿主展示一次的信息（恢复码不写日志）。
#[derive(Debug, Clone)]
pub struct FirstRun {
    pub recovery_code: String,
    pub recovery_path: PathBuf,
    /// `Secret Service` 或 `本地密钥文件（0600）`
    pub storage: String,
}

pub struct BootKey {
    pub key: MasterKey,
    pub source: &'static str,
    pub first_run: Option<FirstRun>,
}

/// 解析主密钥；`db_exists` 决定“首次启动”还是“已有库但缺密钥”。
pub fn resolve_key(
    env: &EnvSources,
    data_dir: &Path,
    provider: Option<&dyn KeyProvider>,
    db_exists: bool,
) -> Result<BootKey, String> {
    if env.has_explicit_key() {
        let hex = crm_server::bootstrap::key_from_sources(
            env.key_hex.clone(),
            env.key_file.clone(),
            env.credentials_dir.clone(),
        )?;
        let key = MasterKey::from_hex(&hex).map_err(|e| e.message)?;
        return Ok(BootKey {
            key,
            source: "env",
            first_run: None,
        });
    }

    if let Some(code) = recovery_code(env)? {
        let key = unlock_with_recovery(data_dir, &code)?;
        return Ok(BootKey {
            key,
            source: "recovery-code",
            first_run: None,
        });
    }

    if let Some(provider) = provider {
        if let Ok(key) = provider.load() {
            return Ok(BootKey {
                key,
                source: "secret-service",
                first_run: None,
            });
        }
    }

    let key_path = data_dir.join(KEY_FILE_NAME);
    if key_path.is_file() {
        let hex = crm_server::bootstrap::read_key_file(&key_path, "本地主密钥文件")?;
        let key = MasterKey::from_hex(&hex).map_err(|e| e.message)?;
        return Ok(BootKey {
            key,
            source: "key-file",
            first_run: None,
        });
    }

    if db_exists {
        return Err(format!(
            "本地库已存在但主密钥不可用：请设置 CRM_KEY_HEX / CRM_KEY_FILE，或用恢复码 \
             （CRM_RECOVERY_CODE / CRM_RECOVERY_FILE + {}）",
            data_dir.join(RECOVERY_FILE_NAME).display()
        ));
    }

    // 首次启动：生成密钥并持久化（Secret Service 优先，失败降级 0600 文件）。
    let key = MasterKey::generate();
    let mut storage = "Secret Service";
    let stored = provider.map(|p| p.store(&key).is_ok()).unwrap_or(false);
    if !stored {
        write_private(&key_path, key.to_hex().as_bytes())?;
        storage = "本地密钥文件（0600）";
    }

    let recovery_code = generate_recovery_code();
    let blob = wrap_key_with_recovery(&key, &recovery_code).map_err(|e| e.message)?;
    let recovery_path = data_dir.join(RECOVERY_FILE_NAME);
    let json =
        serde_json::to_vec_pretty(&blob).map_err(|e| format!("恢复码文件序列化失败：{e}"))?;
    write_private(&recovery_path, &json)?;

    Ok(BootKey {
        key,
        source: if stored { "secret-service" } else { "key-file" },
        first_run: Some(FirstRun {
            recovery_code,
            recovery_path,
            storage: storage.to_string(),
        }),
    })
}

fn recovery_code(env: &EnvSources) -> Result<Option<String>, String> {
    if let Some(code) = env
        .recovery_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(Some(code.to_string()));
    }
    if let Some(path) = env
        .recovery_file
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let path = Path::new(path);
        let meta = fs::metadata(path)
            .map_err(|e| format!("CRM_RECOVERY_FILE 读取失败（{}）：{e}", path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = meta.permissions().mode() & 0o777;
            if mode & 0o077 != 0 {
                return Err(format!(
                    "CRM_RECOVERY_FILE 权限过宽（{mode:o}），要求仅属主可读（0600/0400）：{}",
                    path.display()
                ));
            }
        }
        let text = fs::read_to_string(path)
            .map_err(|e| format!("CRM_RECOVERY_FILE 读取失败（{}）：{e}", path.display()))?;
        let code = text.trim();
        if code.is_empty() {
            return Err("CRM_RECOVERY_FILE 内容为空".into());
        }
        return Ok(Some(code.to_string()));
    }
    Ok(None)
}

fn unlock_with_recovery(data_dir: &Path, code: &str) -> Result<MasterKey, String> {
    let path = data_dir.join(RECOVERY_FILE_NAME);
    let raw = fs::read(&path)
        .map_err(|e| format!("恢复码已提供但缺少恢复文件（{}）：{e}", path.display()))?;
    let blob: RecoveryBlob = serde_json::from_slice(&raw)
        .map_err(|e| format!("恢复文件损坏（{}）：{e}", path.display()))?;
    unwrap_key_with_recovery(&blob, code).map_err(|e| e.message)
}

/// 原子写 + 0600（Unix）；文件内容允许覆盖（恢复码重新生成时会改写）。
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("路径缺少父目录：{}", path.display()))?;
    fs::create_dir_all(parent).map_err(|e| format!("创建目录失败（{}）：{e}", parent.display()))?;
    let tmp = parent.join(format!(".{}.tmp", std::process::id()));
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
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(format!("写入失败（{}）：{e}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crm_core::crypto::KeyProvider;
    use crm_core::foundation::AppError;
    use std::sync::Mutex;

    struct MemoryProvider {
        key: Mutex<Option<MasterKey>>,
        store_allowed: bool,
    }

    impl MemoryProvider {
        fn new(store_allowed: bool) -> Self {
            Self {
                key: Mutex::new(None),
                store_allowed,
            }
        }
    }

    impl KeyProvider for MemoryProvider {
        fn kind(&self) -> &'static str {
            "memory-test"
        }

        fn load(&self) -> crm_core::foundation::Result<MasterKey> {
            self.key
                .lock()
                .unwrap()
                .clone()
                .ok_or_else(|| AppError::not_found("没有密钥"))
        }

        fn store(&self, key: &MasterKey) -> crm_core::foundation::Result<()> {
            if !self.store_allowed {
                return Err(AppError::internal("Secret Service 不可用"));
            }
            *self.key.lock().unwrap() = Some(key.clone());
            Ok(())
        }
    }

    const KEY_HEX: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

    #[test]
    fn test_keyboot_env_key_wins_and_costs_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let env = EnvSources {
            key_hex: Some(KEY_HEX.into()),
            ..Default::default()
        };
        let boot = resolve_key(&env, dir.path(), None, false).unwrap();
        assert_eq!(boot.source, "env");
        assert_eq!(boot.key.to_hex(), KEY_HEX);
        assert!(boot.first_run.is_none());
        assert!(!dir.path().join(KEY_FILE_NAME).exists());
    }

    #[test]
    fn test_keyboot_first_run_falls_back_to_0600_key_file_and_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let provider = MemoryProvider::new(false);
        let boot = resolve_key(&EnvSources::default(), dir.path(), Some(&provider), false).unwrap();
        assert_eq!(boot.source, "key-file");
        let first = boot.first_run.expect("首次启动应返回恢复码引导");
        assert_eq!(first.storage, "本地密钥文件（0600）");
        assert!(first.recovery_path.is_file());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for path in [dir.path().join(KEY_FILE_NAME), first.recovery_path.clone()] {
                let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600, "{} 应为 0600", path.display());
            }
        }

        // 用恢复码解出的是同一把密钥。
        let blob = fs::read(&first.recovery_path).unwrap();
        let blob: RecoveryBlob = serde_json::from_slice(&blob).unwrap();
        let recovered = unwrap_key_with_recovery(&blob, &first.recovery_code).unwrap();
        assert_eq!(recovered.to_hex(), boot.key.to_hex());

        // 重启：db 已存在，无环境变量，仍从 0600 文件读回。
        let again = resolve_key(&EnvSources::default(), dir.path(), Some(&provider), true).unwrap();
        assert_eq!(again.source, "key-file");
        assert_eq!(again.key.to_hex(), boot.key.to_hex());
        assert!(again.first_run.is_none());
    }

    #[test]
    fn test_keyboot_first_run_stores_in_secret_service() {
        let dir = tempfile::tempdir().unwrap();
        let provider = MemoryProvider::new(true);
        let boot = resolve_key(&EnvSources::default(), dir.path(), Some(&provider), false).unwrap();
        assert_eq!(boot.source, "secret-service");
        let first = boot.first_run.expect("首次启动应返回恢复码引导");
        assert_eq!(first.storage, "Secret Service");
        assert!(
            !dir.path().join(KEY_FILE_NAME).exists(),
            "已写入 Secret Service 时不再落密钥文件"
        );

        let again = resolve_key(&EnvSources::default(), dir.path(), Some(&provider), true).unwrap();
        assert_eq!(again.source, "secret-service");
        assert_eq!(again.key.to_hex(), boot.key.to_hex());
    }

    #[test]
    fn test_keyboot_existing_db_without_key_refuses_and_mentions_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let provider = MemoryProvider::new(false);
        let err = match resolve_key(&EnvSources::default(), dir.path(), Some(&provider), true) {
            Ok(_) => panic!("已有库且无密钥必须拒绝启动"),
            Err(e) => e,
        };
        assert!(err.contains("恢复码"), "错误信息应引导恢复码：{err}");
        assert!(!err.contains(KEY_HEX));
    }

    #[test]
    fn test_keyboot_recovery_code_unlocks_on_fresh_data_dir() {
        let dir = tempfile::tempdir().unwrap();
        let boot = resolve_key(&EnvSources::default(), dir.path(), None, false).unwrap();
        let first = boot.first_run.clone().expect("首次启动恢复码");

        // 新机器：只带 recovery.json + 恢复码，没有 master.key。
        let fresh = tempfile::tempdir().unwrap();
        fs::copy(&first.recovery_path, fresh.path().join(RECOVERY_FILE_NAME)).unwrap();
        let env = EnvSources {
            recovery_code: Some(first.recovery_code.clone()),
            ..Default::default()
        };
        let recovered = resolve_key(&env, fresh.path(), None, true).unwrap();
        assert_eq!(recovered.source, "recovery-code");
        assert_eq!(recovered.key.to_hex(), boot.key.to_hex());

        // 错误恢复码必须拒绝。
        let bad = EnvSources {
            recovery_code: Some("AAAA-BBBB-CCCC-DDDD".into()),
            ..Default::default()
        };
        assert!(resolve_key(&bad, fresh.path(), None, true).is_err());
    }
}
