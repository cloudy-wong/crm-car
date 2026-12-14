//! DR 密钥（age X25519）：identity 离线、服务器只持 recipient；恢复码用 core KDF 封装 identity。

use crate::dr::dr_error;
use crm_core::crypto::{decrypt_attachment, derive_key_argon2id, encrypt_attachment, MasterKey};
use crm_core::foundation::{sha256_hex, AppError};
use crm_core::ErrorCode;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

pub const RECOVERY_AAD: &str = "crm-car-dr-recovery-v1";

/// 离线生成 identity 与 recipient；identity 字符串只写入 0600 文件，不入日志/status。
pub fn generate_identity() -> (String, String) {
    let identity = age::x25519::Identity::generate();
    let recipient = identity.to_public();
    (identity_secret(&identity), recipient.to_string())
}

fn identity_secret(identity: &age::x25519::Identity) -> String {
    use age::secrecy::ExposeSecret;
    identity.to_string().expose_secret().to_string()
}

pub fn parse_recipient(raw: &str) -> Result<age::x25519::Recipient, AppError> {
    raw.trim().parse::<age::x25519::Recipient>().map_err(|_| {
        dr_error(
            ErrorCode::Validation,
            "E_DR_NOT_CONFIGURED",
            "age recipient 格式非法（应以 age1 开头）",
        )
    })
}

/// `dr_key_fp=sha256:<hex(sha256(recipient_ascii))[..16]>`。
pub fn fingerprint(recipient: &str) -> String {
    let digest = Sha256::digest(recipient.trim().as_bytes());
    format!("sha256:{}", &hex::encode(digest)[..16])
}

/// M 的指纹：`sha256(M 32 字节)` 前 16 hex；status/header 只放指纹。
pub fn master_key_fp(key: &MasterKey) -> String {
    let digest = Sha256::digest(key.0);
    format!("sha256:{}", &hex::encode(digest)[..16])
}

pub fn recipients_fps(recipients: &[String]) -> Vec<String> {
    recipients.iter().map(|r| fingerprint(r)).collect()
}

/// age 加密（二进制流格式，非 armor）；服务器只持 recipient。
pub fn encrypt_to_recipients(recipients: &[String], plaintext: &[u8]) -> Result<Vec<u8>, AppError> {
    if recipients.is_empty() {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_NOT_CONFIGURED",
            "缺少 age recipient",
        ));
    }
    let parsed: Vec<Box<dyn age::Recipient + Send>> = recipients
        .iter()
        .map(|r| {
            parse_recipient(r)
                .map(|x| Box::new(x) as Box<dyn age::Recipient + Send>)
                .map_err(|_| ())
        })
        .collect::<Result<_, ()>>()
        .map_err(|_| {
            dr_error(
                ErrorCode::Validation,
                "E_DR_NOT_CONFIGURED",
                "age recipient 解析失败",
            )
        })?;
    let encryptor = age::Encryptor::with_recipients(parsed).ok_or_else(|| {
        dr_error(
            ErrorCode::Validation,
            "E_DR_NOT_CONFIGURED",
            "age Encryption 初始化失败",
        )
    })?;
    let mut writer = encryptor.wrap_output(Vec::new()).map_err(|_| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_BACKEND_UNAVAILABLE",
            "age 加密失败",
        )
    })?;
    writer.write_all(plaintext).map_err(|_| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_BACKEND_UNAVAILABLE",
            "age 加密写入失败",
        )
    })?;
    writer.finish().map_err(|_| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_BACKEND_UNAVAILABLE",
            "age 加密收尾失败",
        )
    })
}

/// 用离线 identity 解密；identity 仅由 CLI `--identity` 显式读取。
pub fn decrypt_with_identity_file(
    identity_path: &std::path::Path,
    ciphertext: &[u8],
) -> Result<Vec<u8>, AppError> {
    let raw = std::fs::read_to_string(identity_path).map_err(|e| {
        dr_error(
            ErrorCode::Validation,
            "E_DR_IDENTITY_REQUIRED",
            format!("读取 identity 失败（{}）：{e}", identity_path.display()),
        )
    })?;
    decrypt_with_identity_str(raw.trim(), ciphertext)
}

pub fn decrypt_with_identity_str(identity: &str, ciphertext: &[u8]) -> Result<Vec<u8>, AppError> {
    let identity: age::x25519::Identity = identity.trim().parse().map_err(|_| {
        dr_error(
            ErrorCode::Validation,
            "E_DR_IDENTITY_REQUIRED",
            "identity 格式非法（应为 AGE-SECRET-KEY-1...）",
        )
    })?;
    let decryptor = age::Decryptor::new(ciphertext).map_err(|_| {
        dr_error(
            ErrorCode::Validation,
            "E_DR_TRUNCATED",
            "归档密文头非法或被截断",
        )
    })?;
    let decryptor = match decryptor {
        age::Decryptor::Recipients(d) => d,
        _ => {
            return Err(dr_error(
                ErrorCode::Validation,
                "E_DR_DECRYPT",
                "归档不是 recipient 加密格式",
            ))
        }
    };
    let mut reader = decryptor
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .map_err(|_| {
            dr_error(
                ErrorCode::Validation,
                "E_DR_DECRYPT",
                "identity 不匹配或归档已损坏",
            )
        })?;
    let mut out = Vec::new();
    reader.read_to_end(&mut out).map_err(|_| {
        dr_error(
            ErrorCode::Validation,
            "E_DR_DECRYPT",
            "归档解密失败（认证不通过）",
        )
    })?;
    Ok(out)
}

/// 恢复码封装 identity：Argon2id(m=64MB,t=3,p=4) + AES-GCM，AAD 固定。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DrRecoveryBlob {
    pub salt_hex: String,
    pub nonce_hex: String,
    pub ciphertext_hex: String,
    pub kdf: String,
    pub aad: String,
}

pub fn wrap_identity_with_recovery(
    identity: &str,
    recovery_code: &str,
) -> Result<DrRecoveryBlob, AppError> {
    let code = normalize_recovery_code(recovery_code);
    if code.chars().count() < 16 {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_RECOVERY_DENIED",
            "恢复码强度不足（至少 16 位）",
        ));
    }
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let derived = derive_key_argon2id(&code, &salt)?;
    let key = MasterKey(derived);
    let ciphertext = encrypt_attachment(&key, identity.as_bytes(), RECOVERY_AAD)?;
    Ok(DrRecoveryBlob {
        salt_hex: hex::encode(salt),
        nonce_hex: hex::encode(&ciphertext[..12]),
        ciphertext_hex: hex::encode(&ciphertext[12..]),
        kdf: "argon2id(m=65536,t=3,p=4)".into(),
        aad: RECOVERY_AAD.into(),
    })
}

pub fn unwrap_identity_with_recovery(
    blob: &DrRecoveryBlob,
    recovery_code: &str,
) -> Result<String, AppError> {
    if blob.aad != RECOVERY_AAD || blob.kdf != "argon2id(m=65536,t=3,p=4)" {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_RECOVERY_DENIED",
            "恢复码 blob 参数不受支持",
        ));
    }
    let salt = hex::decode(&blob.salt_hex).map_err(|_| recovery_denied())?;
    let nonce = hex::decode(&blob.nonce_hex).map_err(|_| recovery_denied())?;
    let body = hex::decode(&blob.ciphertext_hex).map_err(|_| recovery_denied())?;
    if nonce.len() != 12 || body.is_empty() {
        return Err(recovery_denied());
    }
    let derived = derive_key_argon2id(&normalize_recovery_code(recovery_code), &salt)?;
    let key = MasterKey(derived);
    let mut ciphertext = nonce;
    ciphertext.extend_from_slice(&body);
    let plain =
        decrypt_attachment(&key, &ciphertext, RECOVERY_AAD).map_err(|_| recovery_denied())?;
    String::from_utf8(plain).map_err(|_| recovery_denied())
}

fn recovery_denied() -> AppError {
    dr_error(
        ErrorCode::Denied,
        "E_DR_RECOVERY_DENIED",
        "恢复码错误，无法解出 DR identity",
    )
}

fn normalize_recovery_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase()
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}
