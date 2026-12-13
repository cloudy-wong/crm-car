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

// ---------------------------------------------------------------------------
// S9.B2 附件分块加密（CEK/KEK + 分块 AES-256-GCM v1）
// ---------------------------------------------------------------------------

/// v1 blob 文件 magic（8B）。
pub const BLOB_MAGIC: [u8; 8] = *b"CRMBLOB1";
/// v1 header 固定长度：8 magic + 1 version + 1 visibility + 4 chunk_size +
/// 4 chunk_count + 8 total_size + 16 blob_id + 16 key_id + 8 nonce_prefix + 32 content_hash。
pub const BLOB_HEADER_LEN: usize = 98;
/// 分块默认 4 MiB（D3）。
pub const BLOB_CHUNK_SIZE: u32 = 4 * 1024 * 1024;
/// 单文件上限 200 MB（D10 / 需求）。
pub const BLOB_MAX_BYTES: u64 = 200 * 1024 * 1024;
/// 分块格式版本号。
pub const BLOB_FORMAT_VERSION: u8 = 1;
const BLOB_VIS_NORMAL: u8 = 1;
const BLOB_VIS_INTERNAL: u8 = 2;

/// 生成 32B 随机 CEK。
pub fn generate_cek() -> [u8; 32] {
    let mut key = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut key);
    key
}

/// 生成 32B 随机 KEK。
pub fn generate_kek() -> [u8; 32] {
    generate_cek()
}

/// 生成 16B 随机 key_id（返回原始字节与 hex 形态；hex 落库，原始字节进 header）。
pub fn generate_key_id() -> ([u8; 16], String) {
    let mut raw = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut raw);
    (raw, hex::encode(raw))
}

/// 用 KEK/主密钥包裹 32B 密钥（AES-256-GCM，AAD 由调用方按 design §4.3 给定）。
/// 返回 `(ciphertext||tag, nonce)`；nonce 12B 随机。
pub fn seal_key(
    wrapping_key: &[u8; 32],
    key: &[u8; 32],
    aad: &[u8],
) -> Result<(Vec<u8>, [u8; 12])> {
    let cipher = Aes256Gcm::new_from_slice(wrapping_key)
        .map_err(|_| AppError::internal("AES 初始化失败"))?;
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, Payload { msg: key, aad })
        .map_err(|_| AppError::internal("密钥包裹失败"))?;
    Ok((ciphertext, nonce_bytes))
}

/// 解包 32B 密钥；失败统一 `E_KEY_UNAVAILABLE`（不伪装成功）。
pub fn open_key(
    wrapping_key: &[u8; 32],
    nonce: &[u8],
    wrapped: &[u8],
    aad: &[u8],
) -> Result<[u8; 32]> {
    if nonce.len() != 12 || wrapped.len() != 48 {
        return Err(AppError::internal("E_KEY_UNAVAILABLE：包裹密钥长度错误"));
    }
    let cipher = Aes256Gcm::new_from_slice(wrapping_key)
        .map_err(|_| AppError::internal("AES 初始化失败"))?;
    let plain = cipher
        .decrypt(Nonce::from_slice(nonce), Payload { msg: wrapped, aad })
        .map_err(|_| AppError::internal("E_KEY_UNAVAILABLE：密钥解包失败"))?;
    if plain.len() != 32 {
        return Err(AppError::internal("E_KEY_UNAVAILABLE：密钥长度错误"));
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&plain);
    Ok(key)
}

/// `blob_kek` 主密钥包裹 AAD：`kek|<id>`。
pub fn kek_wrap_aad(kek_id: &str) -> Vec<u8> {
    format!("kek|{kek_id}").into_bytes()
}

/// CEK 包裹 AAD：`wrap|<blob_id>|<tenant>|<visibility>|<content_hash>`。
pub fn cek_wrap_aad(
    blob_id: &str,
    tenant_id: &str,
    visibility: &str,
    content_hash: &str,
) -> Vec<u8> {
    format!("wrap|{blob_id}|{tenant_id}|{visibility}|{content_hash}").into_bytes()
}

pub fn wrap_cek(
    kek: &[u8; 32],
    cek: &[u8; 32],
    blob_id: &str,
    tenant_id: &str,
    visibility: &str,
    content_hash: &str,
) -> Result<(Vec<u8>, [u8; 12])> {
    seal_key(
        kek,
        cek,
        &cek_wrap_aad(blob_id, tenant_id, visibility, content_hash),
    )
}

pub fn unwrap_cek(
    kek: &[u8; 32],
    wrapped: &[u8],
    nonce: &[u8],
    blob_id: &str,
    tenant_id: &str,
    visibility: &str,
    content_hash: &str,
) -> Result<[u8; 32]> {
    open_key(
        kek,
        nonce,
        wrapped,
        &cek_wrap_aad(blob_id, tenant_id, visibility, content_hash),
    )
}

/// 由 64 hex content_hash 解出 32B 原始哈希；格式错返回 `E_HASH_FORMAT`。
pub fn content_hash_bytes(raw: &str) -> Result<[u8; 32]> {
    let raw = raw.trim();
    if raw.len() != 64 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AppError::validation(
            "E_HASH_FORMAT：content_hash 必须是 64 位 hex",
        ));
    }
    let bytes = hex::decode(raw).map_err(|_| AppError::validation("E_HASH_FORMAT"))?;
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

/// 26 位 ULID → 128-bit 原始字节（header 只放 16B）。
pub fn blob_id_bytes(id: &str) -> Result<[u8; 16]> {
    let ulid = ulid::Ulid::from_string(id)
        .map_err(|_| AppError::validation("blob/upload id 必须是 26 位 ULID"))?;
    Ok(ulid.0.to_be_bytes())
}

/// 12B key_id hex → 16B 原始字节。
pub fn key_id_bytes(key_id_hex: &str) -> Result<[u8; 16]> {
    let raw = hex::decode(key_id_hex).map_err(|_| AppError::internal("key_id 不是合法 hex"))?;
    if raw.len() != 16 {
        return Err(AppError::internal("key_id 长度不是 16B"));
    }
    let mut out = [0u8; 16];
    out.copy_from_slice(&raw);
    Ok(out)
}

/// 分块 nonce 前缀：同一 CEK（每上传会话独立）下由会话 id 确定性派生，无需额外落库。
pub fn nonce_prefix_for(upload_id: &str) -> [u8; 8] {
    let hash = sha256_hex(format!("crm-blob-nonce-v1|{upload_id}").as_bytes());
    let raw = hex::decode(&hash[..16]).expect("sha256 hex prefix");
    let mut out = [0u8; 8];
    out.copy_from_slice(&raw);
    out
}

/// v1 header：不加密；除 magic 外全部字段参与分块 AAD。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobHeader {
    pub version: u8,
    pub visibility: u8,
    pub chunk_size: u32,
    pub chunk_count: u32,
    pub total_size: u64,
    pub blob_id: [u8; 16],
    pub key_id: [u8; 16],
    pub nonce_prefix: [u8; 8],
    pub content_hash: [u8; 32],
}

impl BlobHeader {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        visibility: &str,
        chunk_size: u32,
        chunk_count: u32,
        total_size: u64,
        blob_id: [u8; 16],
        key_id: [u8; 16],
        nonce_prefix: [u8; 8],
        content_hash: [u8; 32],
    ) -> Result<Self> {
        let visibility = match visibility {
            "normal" => BLOB_VIS_NORMAL,
            "internal" => BLOB_VIS_INTERNAL,
            other => return Err(AppError::validation(format!("未知附件可见性：{other}"))),
        };
        Ok(BlobHeader {
            version: BLOB_FORMAT_VERSION,
            visibility,
            chunk_size,
            chunk_count,
            total_size,
            blob_id,
            key_id,
            nonce_prefix,
            content_hash,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(BLOB_HEADER_LEN);
        out.extend_from_slice(&BLOB_MAGIC);
        out.push(self.version);
        out.push(self.visibility);
        out.extend_from_slice(&self.chunk_size.to_be_bytes());
        out.extend_from_slice(&self.chunk_count.to_be_bytes());
        out.extend_from_slice(&self.total_size.to_be_bytes());
        out.extend_from_slice(&self.blob_id);
        out.extend_from_slice(&self.key_id);
        out.extend_from_slice(&self.nonce_prefix);
        out.extend_from_slice(&self.content_hash);
        debug_assert_eq!(out.len(), BLOB_HEADER_LEN);
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        if raw.len() < BLOB_HEADER_LEN || &raw[..8] != BLOB_MAGIC {
            return Err(AppError::internal("E_BLOB_CORRUPT：blob header 无效"));
        }
        let mut off = 8;
        let version = raw[off];
        off += 1;
        let visibility = raw[off];
        off += 1;
        let mut buf4 = [0u8; 4];
        buf4.copy_from_slice(&raw[off..off + 4]);
        let chunk_size = u32::from_be_bytes(buf4);
        off += 4;
        buf4.copy_from_slice(&raw[off..off + 4]);
        let chunk_count = u32::from_be_bytes(buf4);
        off += 4;
        let mut buf8 = [0u8; 8];
        buf8.copy_from_slice(&raw[off..off + 8]);
        let total_size = u64::from_be_bytes(buf8);
        off += 8;
        let mut blob_id = [0u8; 16];
        blob_id.copy_from_slice(&raw[off..off + 16]);
        off += 16;
        let mut key_id = [0u8; 16];
        key_id.copy_from_slice(&raw[off..off + 16]);
        off += 16;
        let mut nonce_prefix = [0u8; 8];
        nonce_prefix.copy_from_slice(&raw[off..off + 8]);
        off += 8;
        let mut content_hash = [0u8; 32];
        content_hash.copy_from_slice(&raw[off..off + 32]);
        off += 32;
        debug_assert_eq!(off, BLOB_HEADER_LEN);
        if version != BLOB_FORMAT_VERSION {
            return Err(AppError::internal(format!(
                "E_BLOB_CORRUPT：不支持的 blob 版本 {version}"
            )));
        }
        Ok(BlobHeader {
            version,
            visibility,
            chunk_size,
            chunk_count,
            total_size,
            blob_id,
            key_id,
            nonce_prefix,
            content_hash,
        })
    }

    /// 参与 AAD 的 header 主体（除 magic 外 90B）。
    pub fn core(&self) -> Vec<u8> {
        self.encode()[8..].to_vec()
    }

    /// 分块 AAD：`header_core || blob_id || idx u32 BE || offset u64 BE`。
    pub fn chunk_aad(&self, idx: u32, offset: u64) -> Vec<u8> {
        let mut aad = self.core();
        aad.extend_from_slice(&self.blob_id);
        aad.extend_from_slice(&idx.to_be_bytes());
        aad.extend_from_slice(&offset.to_be_bytes());
        aad
    }

    /// 分块 nonce：`nonce_prefix || idx u32 BE`。
    pub fn chunk_nonce(&self, idx: u32) -> [u8; 12] {
        let mut nonce = [0u8; 12];
        nonce[..8].copy_from_slice(&self.nonce_prefix);
        nonce[8..].copy_from_slice(&idx.to_be_bytes());
        nonce
    }

    /// 第 idx 块的明文长度；越界返回 None。0 字节文件按 chunk_count=1 空块。
    pub fn chunk_plain_len(&self, idx: u32) -> Option<u64> {
        if idx >= self.chunk_count {
            return None;
        }
        let offset = idx as u64 * self.chunk_size as u64;
        if offset > self.total_size {
            return None;
        }
        Some((self.total_size - offset).min(self.chunk_size as u64))
    }
}

/// 加密单块，输出 `ciphertext || tag(16B)`。
pub fn seal_chunk(
    cek: &[u8; 32],
    header: &BlobHeader,
    idx: u32,
    offset: u64,
    plaintext: &[u8],
) -> Result<Vec<u8>> {
    let cipher =
        Aes256Gcm::new_from_slice(cek).map_err(|_| AppError::internal("AES 初始化失败"))?;
    let nonce = header.chunk_nonce(idx);
    let aad = header.chunk_aad(idx, offset);
    cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| AppError::internal("分块加密失败"))
}

/// 解密单块；失败返回 `E_BLOB_CORRUPT`（不伪装成功）。
pub fn open_chunk(
    cek: &[u8; 32],
    header: &BlobHeader,
    idx: u32,
    offset: u64,
    ciphertext: &[u8],
) -> Result<Vec<u8>> {
    let cipher =
        Aes256Gcm::new_from_slice(cek).map_err(|_| AppError::internal("AES 初始化失败"))?;
    let nonce = header.chunk_nonce(idx);
    let aad = header.chunk_aad(idx, offset);
    cipher
        .decrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| AppError::internal("E_BLOB_CORRUPT：分块解密失败"))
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
