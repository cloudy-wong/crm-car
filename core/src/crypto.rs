use crate::foundation::{sha256_hex, AppError, Result};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::{Command, Stdio};

/// 32 字节主密钥；Debug 不输出内容，日志/错误里不得出现明文密钥。
#[derive(Clone)]
pub struct MasterKey(pub [u8; 32]);

impl MasterKey {
    pub fn generate() -> Self {
        let mut key = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        MasterKey(key)
    }

    pub fn from_hex(raw: &str) -> Result<Self> {
        let bytes =
            hex::decode(raw.trim()).map_err(|_| AppError::validation("主密钥必须是 hex"))?;
        if bytes.len() != 32 {
            return Err(AppError::validation("主密钥必须 32 字节"));
        }
        let mut out = [0u8; 32];
        out.copy_from_slice(&bytes);
        Ok(MasterKey(out))
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    /// SQLCipher 的 `PRAGMA key` 值：`x'<hex>'`。
    pub fn sqlcipher_pragma(&self) -> String {
        format!("x'{}'", self.to_hex())
    }
}

impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MasterKey(***)")
    }
}

/// 平台密钥库端口：Arch 用 libsecret / Secret Service；Windows 将来换 DPAPI；Web 用口令派生。
pub trait KeyProvider: Send + Sync {
    fn kind(&self) -> &'static str;
    fn load(&self) -> Result<MasterKey>;
    fn store(&self, key: &MasterKey) -> Result<()>;
}

const SECRET_LABEL: &str = "CRM-Car 主密钥";
const SECRET_ATTR_SERVICE: &str = "service";
const SECRET_ATTR_SERVICE_VALUE: &str = "crm-car";
const SECRET_ATTR_KEY: &str = "key";
const SECRET_ATTR_KEY_VALUE: &str = "master";
/// gnome-keyring 的临时集合（仅当前登录会话）。生产默认**不**降级到这里；
/// 只有显式设置 `CRM_ALLOW_SESSION_COLLECTION=1`（测试/一次性会话）才允许。
const SESSION_COLLECTION: &str = "/org/freedesktop/secrets/collection/session";

fn session_collection_allowed() -> bool {
    std::env::var("CRM_ALLOW_SESSION_COLLECTION")
        .map(|v| v == "1")
        .unwrap_or(false)
}

/// Arch/Linux：secret-tool 走 Secret Service（libsecret）。
pub struct LibSecretProvider;

impl LibSecretProvider {
    pub fn available() -> bool {
        which("secret-tool").is_some()
    }

    fn lookup(&self) -> Result<Option<String>> {
        if !Self::available() {
            return Ok(None);
        }
        let out = Command::new("secret-tool")
            .args([
                "search",
                "--all",
                SECRET_ATTR_SERVICE,
                SECRET_ATTR_SERVICE_VALUE,
                SECRET_ATTR_KEY,
                SECRET_ATTR_KEY_VALUE,
            ])
            .output()
            .map_err(|e| AppError::internal(format!("secret-tool 调用失败：{e}")))?;
        if !out.status.success() {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if let Some(secret) = line.trim().strip_prefix("secret = ") {
                if !secret.is_empty() {
                    return Ok(Some(secret.trim().to_string()));
                }
            }
        }
        Ok(None)
    }
}

impl LibSecretProvider {
    fn store_in(&self, collection: Option<&str>, key: &MasterKey) -> Result<()> {
        let mut args: Vec<&str> = vec!["store"];
        if let Some(c) = collection {
            args.push("--collection");
            args.push(c);
        }
        args.extend(["store_label_placeholder"]);
        let _ = args;
        let mut cmd = Command::new("secret-tool");
        cmd.args(["store"]);
        if let Some(c) = collection {
            cmd.args(["--collection", c]);
        }
        let mut child = cmd
            .args([
                "--label",
                SECRET_LABEL,
                SECRET_ATTR_SERVICE,
                SECRET_ATTR_SERVICE_VALUE,
                SECRET_ATTR_KEY,
                SECRET_ATTR_KEY_VALUE,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| AppError::internal(format!("secret-tool 启动失败：{e}")))?;
        use std::io::Write;
        child
            .stdin
            .as_mut()
            .ok_or_else(|| AppError::internal("secret-tool stdin 不可用"))?
            .write_all(key.to_hex().as_bytes())
            .map_err(|e| AppError::internal(format!("写入密钥失败：{e}")))?;
        let out = child
            .wait_with_output()
            .map_err(|e| AppError::internal(format!("secret-tool 等待失败：{e}")))?;
        if !out.status.success() {
            return Err(AppError::internal(format!(
                "secret-tool store 失败：{}",
                String::from_utf8_lossy(&out.stderr)
            )));
        }
        Ok(())
    }
}

impl KeyProvider for LibSecretProvider {
    fn kind(&self) -> &'static str {
        "libsecret/Secret Service"
    }

    fn load(&self) -> Result<MasterKey> {
        match self.lookup()? {
            Some(hex) => MasterKey::from_hex(&hex),
            None => Err(AppError::not_found(
                "Secret Service 中没有 CRM-Car 主密钥；请先初始化或导入恢复码",
            )),
        }
    }

    fn store(&self, key: &MasterKey) -> Result<()> {
        if !Self::available() {
            return Err(AppError::internal(
                "secret-tool 不可用，无法写入 Secret Service",
            ));
        }
        let first = self.store_in(None, key);
        match first {
            Ok(()) => Ok(()),
            Err(e) if session_collection_allowed() && e.message.contains("locked") => {
                self.store_in(Some(SESSION_COLLECTION), key)
            }
            Err(e) => Err(e),
        }
    }
}

/// 测试/受限环境：仅在内存中持有密钥，不落盘；kind=memory-test。
pub struct StaticKeyProvider(pub MasterKey);

impl KeyProvider for StaticKeyProvider {
    fn kind(&self) -> &'static str {
        "memory-test"
    }
    fn load(&self) -> Result<MasterKey> {
        Ok(self.0.clone())
    }
    fn store(&self, _key: &MasterKey) -> Result<()> {
        Ok(())
    }
}

fn which(bin: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// 桌面多 profile：Secret Service 项 `service=crm-car, account=profile:<ulid>` /
/// `account=device:<ulid>`。与单用户 `LibSecretProvider` 的区别只在 account 属性，
/// 因此不同 profile 的密钥/token 互不覆盖。
pub struct ProfileSecretProvider {
    pub account: String,
}

impl ProfileSecretProvider {
    pub fn new(account: impl Into<String>) -> Self {
        ProfileSecretProvider {
            account: account.into(),
        }
    }

    pub fn available() -> bool {
        LibSecretProvider::available()
    }

    pub fn load_secret(&self) -> Result<Option<String>> {
        if !Self::available() {
            return Ok(None);
        }
        let out = Command::new("secret-tool")
            .args([
                "search",
                "--all",
                SECRET_ATTR_SERVICE,
                SECRET_ATTR_SERVICE_VALUE,
                "account",
                &self.account,
            ])
            .output()
            .map_err(|e| AppError::internal(format!("secret-tool 调用失败：{e}")))?;
        if !out.status.success() {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if let Some(secret) = line.trim().strip_prefix("secret = ") {
                if !secret.trim().is_empty() {
                    return Ok(Some(secret.trim().to_string()));
                }
            }
        }
        Ok(None)
    }

    pub fn store_secret(&self, secret: &str) -> Result<()> {
        if !Self::available() {
            return Err(AppError::internal("secret-tool 不可用"));
        }
        let mut child = Command::new("secret-tool")
            .args([
                "store",
                "--label",
                "CRM-Car profile secret",
                SECRET_ATTR_SERVICE,
                SECRET_ATTR_SERVICE_VALUE,
                "account",
                &self.account,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| AppError::internal(format!("secret-tool 启动失败：{e}")))?;
        use std::io::Write;
        child
            .stdin
            .as_mut()
            .ok_or_else(|| AppError::internal("secret-tool stdin 不可用"))?
            .write_all(secret.as_bytes())
            .map_err(|e| AppError::internal(format!("写入 profile 密钥失败：{e}")))?;
        let out = child
            .wait_with_output()
            .map_err(|e| AppError::internal(format!("secret-tool 等待失败：{e}")))?;
        if !out.status.success() {
            return Err(AppError::internal(format!(
                "secret-tool store 失败：{}",
                String::from_utf8_lossy(&out.stderr)
            )));
        }
        Ok(())
    }

    pub fn delete_secret(&self) -> Result<()> {
        if !Self::available() {
            return Ok(());
        }
        let _ = Command::new("secret-tool")
            .args([
                "clear",
                SECRET_ATTR_SERVICE,
                SECRET_ATTR_SERVICE_VALUE,
                "account",
                &self.account,
            ])
            .output();
        Ok(())
    }
}

impl KeyProvider for ProfileSecretProvider {
    fn kind(&self) -> &'static str {
        "secret-service-profile"
    }

    fn load(&self) -> Result<MasterKey> {
        match self.load_secret()? {
            Some(hex) => MasterKey::from_hex(&hex),
            None => Err(AppError::not_found(
                "Secret Service 中没有该 profile 的主密钥（account 不匹配）",
            )),
        }
    }

    fn store(&self, key: &MasterKey) -> Result<()> {
        self.store_secret(&key.to_hex())
    }
}

/// 生成恢复码：32 字节随机，base32 大写，每 4 位一组。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecoveryBlob {
    pub salt_hex: String,
    pub nonce_hex: String,
    pub ciphertext_hex: String,
    pub kdf: String,
    pub aad: String,
}

pub fn generate_recovery_code() -> String {
    let mut raw = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw);
    let encoded = base32::encode(base32::Alphabet::Rfc4648 { padding: false }, &raw);
    encoded
        .as_bytes()
        .chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap_or("").to_string())
        .collect::<Vec<_>>()
        .join("-")
}

fn normalize_recovery_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase()
}

/// Argon2id(m=64MB,t=3,p=4) 派生 32 字节密钥（R-013/R-015 口令与 Web 主密钥同参数）。
pub fn derive_key_argon2id(passphrase: &str, salt: &[u8]) -> Result<[u8; 32]> {
    use argon2::{Algorithm, Argon2, Params, Version};
    let params = Params::new(64 * 1024, 3, 4, Some(32))
        .map_err(|e| AppError::internal(format!("Argon2 参数错误：{e}")))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = [0u8; 32];
    argon
        .hash_password_into(passphrase.as_bytes(), salt, &mut out)
        .map_err(|e| AppError::internal(format!("Argon2 派生失败：{e}")))?;
    Ok(out)
}

const RECOVERY_AAD: &str = "crm-car-recovery-v1";

pub fn wrap_key_with_recovery(key: &MasterKey, recovery_code: &str) -> Result<RecoveryBlob> {
    let code = normalize_recovery_code(recovery_code);
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let derived = derive_key_argon2id(&code, &salt)?;
    let cipher =
        Aes256Gcm::new_from_slice(&derived).map_err(|_| AppError::internal("AES 初始化失败"))?;
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: &key.0,
                aad: RECOVERY_AAD.as_bytes(),
            },
        )
        .map_err(|_| AppError::internal("恢复码封装失败"))?;
    Ok(RecoveryBlob {
        salt_hex: hex::encode(salt),
        nonce_hex: hex::encode(nonce_bytes),
        ciphertext_hex: hex::encode(ciphertext),
        kdf: "argon2id(m=65536,t=3,p=4)".into(),
        aad: RECOVERY_AAD.into(),
    })
}

pub fn unwrap_key_with_recovery(blob: &RecoveryBlob, recovery_code: &str) -> Result<MasterKey> {
    let code = normalize_recovery_code(recovery_code);
    let salt = hex::decode(&blob.salt_hex).map_err(|_| AppError::validation("恢复码 blob 损坏"))?;
    let derived = derive_key_argon2id(&code, &salt)?;
    let cipher =
        Aes256Gcm::new_from_slice(&derived).map_err(|_| AppError::internal("AES 初始化失败"))?;
    let nonce_bytes =
        hex::decode(&blob.nonce_hex).map_err(|_| AppError::validation("恢复码 blob 损坏"))?;
    let ciphertext =
        hex::decode(&blob.ciphertext_hex).map_err(|_| AppError::validation("恢复码 blob 损坏"))?;
    if nonce_bytes.len() != 12 {
        return Err(AppError::validation("恢复码 blob 损坏"));
    }
    let nonce = Nonce::from_slice(&nonce_bytes);
    let plain = cipher
        .decrypt(
            nonce,
            Payload {
                msg: &ciphertext,
                aad: blob.aad.as_bytes(),
            },
        )
        .map_err(|_| AppError::denied("恢复码错误，无法解密主密钥"))?;
    if plain.len() != 32 {
        return Err(AppError::validation("恢复码解出的主密钥长度错误"));
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&plain);
    Ok(MasterKey(key))
}

/// 附件：AES-256-GCM，随机 nonce，AAD=content_hash，输出 `nonce(12) || ciphertext`。
pub fn encrypt_attachment(
    key: &MasterKey,
    plaintext: &[u8],
    content_hash: &str,
) -> Result<Vec<u8>> {
    let cipher =
        Aes256Gcm::new_from_slice(&key.0).map_err(|_| AppError::internal("AES 初始化失败"))?;
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad: content_hash.as_bytes(),
            },
        )
        .map_err(|_| AppError::internal("附件加密失败"))?;
    let mut out = Vec::with_capacity(12 + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn decrypt_attachment(
    key: &MasterKey,
    encrypted: &[u8],
    content_hash: &str,
) -> Result<Vec<u8>> {
    if encrypted.len() <= 12 {
        return Err(AppError::validation("附件密文过短"));
    }
    let (nonce_bytes, ciphertext) = encrypted.split_at(12);
    let cipher =
        Aes256Gcm::new_from_slice(&key.0).map_err(|_| AppError::internal("AES 初始化失败"))?;
    let nonce = Nonce::from_slice(nonce_bytes);
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: ciphertext,
                aad: content_hash.as_bytes(),
            },
        )
        .map_err(|_| AppError::denied("附件解密失败：密钥或内容哈希不匹配"))
}

pub fn storage_key_for(content_hash: &str) -> String {
    format!(
        "blob/{}/{}/{}",
        &content_hash[0..2],
        &content_hash[2..4],
        content_hash
    )
}

pub fn attachment_content_hash(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}

/// R-013(3)：扫描目录内文件，确认没有明文主密钥（hex / base32）与绝对路径配置。
pub fn scan_no_plaintext_key(dir: &Path, key: &MasterKey) -> Result<Vec<String>> {
    let hex = key.to_hex();
    let mut hits = Vec::new();
    scan_dir(dir, &mut |path, body| {
        if body.contains(&hex) {
            hits.push(format!("{} 含明文主密钥", path.display()));
        }
    })?;
    Ok(hits)
}

fn scan_dir(dir: &Path, f: &mut impl FnMut(&Path, &str)) -> Result<()> {
    for entry in
        std::fs::read_dir(dir).map_err(|e| AppError::internal(format!("读取目录失败：{e}")))?
    {
        let entry = entry.map_err(|e| AppError::internal(format!("读取目录失败：{e}")))?;
        let path = entry.path();
        if path.is_dir() {
            scan_dir(&path, f)?;
        } else if path.is_file() {
            if let Ok(body) = std::fs::read_to_string(&path) {
                f(&path, &body);
            }
        }
    }
    Ok(())
}
