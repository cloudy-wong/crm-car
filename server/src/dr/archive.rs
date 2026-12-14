//! `.crmdr` 归档：明文头（路由/指纹/完整性）+ age 密文载荷（tar 固定 4 entry）。
//!
//! magic `CRMDR1\0\0`(8B) + ver u8=1 + flags u8 + header_len u32 BE + header JSON + payload。

use crate::dr::backend::ObjectMeta;
use crate::dr::dr_error;
use crate::dr::keys;
use crm_core::backup::BackupManifest;
use crm_core::crypto::MasterKey;
use crm_core::foundation::{sha256_hex, AppError};
use crm_core::store::Db;
use crm_core::ErrorCode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

pub const MAGIC: &[u8; 8] = b"CRMDR1\0\0";
pub const VERSION: u8 = 1;
pub const MAX_HEADER_BYTES: u32 = 64 * 1024;
pub const AGE_MAGIC: &[u8] = b"age-encryption.org/v1\n";
pub const TAR_ENTRIES: [&str; 4] = ["manifest.json", "db.enc", "blobs.json", "master-key.escrow"];

/// 归档头（明文）：只放路由/指纹/完整性，不放密钥与业务数据。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchiveHeader {
    pub archive_id: String,
    pub instance_id: String,
    pub slot: String,
    pub kind: String,
    pub created_at: String,
    pub schema_version: i64,
    pub app_version: String,
    pub dr_key_fps: Vec<String>,
    pub master_key_fp: String,
    pub db_sha256: String,
    pub db_bytes: u64,
    pub blob_manifest_sha256: String,
    pub blob_epoch: i64,
    pub blob_count: i64,
    pub blob_bytes: u64,
}

/// tar 内 `manifest.json`：复写头字段 + 备份清单（恢复后逐项校验）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchiveManifest {
    #[serde(flatten)]
    pub header: ArchiveHeader,
    pub backup_manifest: BackupManifest,
}

/// sidecar 的一行附件引用；只含逻辑键/hash/epoch，无 CEK/密钥/业务明文。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BlobRef {
    #[serde(default)]
    pub content_hash: String,
    #[serde(default)]
    pub size: i64,
    #[serde(default)]
    pub storage_key: String,
    #[serde(default)]
    pub key_id: String,
    #[serde(default)]
    pub epoch: i64,
    #[serde(default)]
    pub visibility: String,
}

/// `crm-<kind>-<slot>.db.blobs.json`。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BlobSidecar {
    pub schema: u32,
    #[serde(default)]
    pub archive_id: String,
    #[serde(default)]
    pub instance_id: String,
    #[serde(default)]
    pub slot: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub blob_epoch: i64,
    #[serde(default)]
    pub blob_count: i64,
    #[serde(default)]
    pub blob_bytes: u64,
    #[serde(default)]
    pub blobs: Vec<BlobRef>,
}

pub struct ArchiveEnvelope<'a> {
    pub header: ArchiveHeader,
    pub header_json: &'a [u8],
    pub payload: &'a [u8],
}

#[derive(Debug)]
pub struct ExtractedArchive {
    pub header: ArchiveHeader,
    pub manifest: ArchiveManifest,
    pub blobs: BlobSidecar,
    pub db_path: PathBuf,
    pub master_key: MasterKey,
    pub db_enc: Vec<u8>,
}

fn archive_error(reason: &str, message: impl Into<String>) -> AppError {
    dr_error(ErrorCode::Validation, reason, message)
}

fn tar_entry(builder: &mut tar::Builder<Vec<u8>>, name: &str, data: &[u8]) -> Result<(), AppError> {
    let mut header = tar::Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o600);
    header.set_mtime(chrono::Utc::now().timestamp().max(0) as u64);
    header.set_cksum();
    builder.append_data(&mut header, name, data).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_ARCHIVE_BUILD",
            format!("写 tar 失败：{e}"),
        )
    })
}

/// 构建 `.crmdr`：先组 tar，再整段 age 加密；调用方先把 sidecar 发布到远端。
pub fn build_archive(
    header: &ArchiveHeader,
    backup_manifest: &BackupManifest,
    db_enc: &[u8],
    sidecar_json: &[u8],
    escrow: &[u8],
    recipients: &[String],
) -> Result<Vec<u8>, AppError> {
    let manifest_json = serde_json::to_vec(&ArchiveManifest {
        header: header.clone(),
        backup_manifest: backup_manifest.clone(),
    })
    .map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_ARCHIVE_BUILD",
            format!("序列化清单失败：{e}"),
        )
    })?;
    let header_json = serde_json::to_vec(header).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_ARCHIVE_BUILD",
            format!("序列化头失败：{e}"),
        )
    })?;
    if header_json.len() as u32 > MAX_HEADER_BYTES {
        return Err(archive_error("E_DR_HEADER_MISMATCH", "归档头超过 64KiB"));
    }
    let mut builder = tar::Builder::new(Vec::new());
    tar_entry(&mut builder, "manifest.json", &manifest_json)?;
    tar_entry(&mut builder, "db.enc", db_enc)?;
    tar_entry(&mut builder, "blobs.json", sidecar_json)?;
    tar_entry(&mut builder, "master-key.escrow", escrow)?;
    let tar_bytes = builder.into_inner().map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_ARCHIVE_BUILD",
            format!("tar 收尾失败：{e}"),
        )
    })?;
    let payload = keys::encrypt_to_recipients(recipients, &tar_bytes)?;
    let mut out = Vec::with_capacity(14 + header_json.len() + payload.len());
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.push(0); // flags 预留，当前必须为 0
    out.extend_from_slice(&(header_json.len() as u32).to_be_bytes());
    out.extend_from_slice(&header_json);
    out.extend_from_slice(&payload);
    Ok(out)
}

/// 解析密文层：magic/ver/flags/header_len/JSON + age magic；不校验实例。
pub fn parse_envelope(bytes: &[u8]) -> Result<ArchiveEnvelope<'_>, AppError> {
    if bytes.len() < 14 {
        return Err(archive_error("E_DR_TRUNCATED", "归档过短"));
    }
    if &bytes[..8] != MAGIC {
        return Err(archive_error("E_DR_VERIFY_FAILED", "归档 magic 不匹配"));
    }
    if bytes[8] != VERSION {
        return Err(archive_error(
            "E_DR_VERIFY_FAILED",
            format!("不支持的归档版本：{}", bytes[8]),
        ));
    }
    if bytes[9] != 0 {
        return Err(archive_error("E_DR_VERIFY_FAILED", "归档 flags 非 0"));
    }
    let header_len = u32::from_be_bytes([bytes[10], bytes[11], bytes[12], bytes[13]]);
    if header_len == 0 || header_len > MAX_HEADER_BYTES {
        return Err(archive_error("E_DR_HEADER_MISMATCH", "header_len 越界"));
    }
    let header_end = 14usize
        .checked_add(header_len as usize)
        .ok_or_else(|| archive_error("E_DR_HEADER_MISMATCH", "header_len 溢出"))?;
    if header_end > bytes.len() {
        return Err(archive_error("E_DR_TRUNCATED", "归档头被截断"));
    }
    let header: ArchiveHeader = serde_json::from_slice(&bytes[14..header_end])
        .map_err(|_| archive_error("E_DR_HEADER_MISMATCH", "归档头 JSON 非法"))?;
    let payload = &bytes[header_end..];
    if payload.is_empty() || !payload.starts_with(AGE_MAGIC) {
        return Err(archive_error("E_DR_VERIFY_FAILED", "归档载荷不是 age 密文"));
    }
    Ok(ArchiveEnvelope {
        header,
        header_json: &bytes[14..header_end],
        payload,
    })
}

pub fn verify_envelope(
    bytes: &[u8],
    expected_instance: Option<&str>,
) -> Result<ArchiveHeader, AppError> {
    let env = parse_envelope(bytes)?;
    if let Some(expected) = expected_instance {
        if env.header.instance_id != expected {
            return Err(archive_error(
                "E_DR_INSTANCE_MISMATCH",
                format!(
                    "归档 instance_id={} 与本站 {} 不一致",
                    env.header.instance_id, expected
                ),
            ));
        }
    }
    Ok(env.header)
}

/// 解密 + 解 tar + 校验头/清单/DB sha/escrow；输出到 `out_dir`（0600 密文文件）。
pub fn decrypt_and_extract(
    bytes: &[u8],
    identity_path: &Path,
    expected_instance: &str,
    out_dir: &Path,
) -> Result<ExtractedArchive, AppError> {
    let env = parse_envelope(bytes)?;
    if env.header.instance_id != expected_instance {
        return Err(archive_error(
            "E_DR_INSTANCE_MISMATCH",
            format!(
                "归档 instance_id={} 与本站 {} 不一致",
                env.header.instance_id, expected_instance
            ),
        ));
    }
    let tar_bytes = keys::decrypt_with_identity_file(identity_path, env.payload)?;
    let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut archive = tar::Archive::new(Cursor::new(tar_bytes));
    let iter = archive
        .entries()
        .map_err(|_| archive_error("E_DR_VERIFY_FAILED", "tar 头损坏"))?;
    for entry in iter {
        let mut entry = entry.map_err(|_| archive_error("E_DR_VERIFY_FAILED", "tar entry 损坏"))?;
        let path = entry
            .path()
            .map_err(|_| archive_error("E_DR_VERIFY_FAILED", "tar entry 路径非法"))?
            .to_string_lossy()
            .to_string();
        if !TAR_ENTRIES.contains(&path.as_str())
            || path.starts_with('/')
            || path.split('/').any(|c| c == ".." || c.is_empty())
        {
            return Err(archive_error(
                "E_DR_VERIFY_FAILED",
                format!("tar 含非固定 entry：{path}"),
            ));
        }
        if entries.contains_key(&path) {
            return Err(archive_error("E_DR_VERIFY_FAILED", "tar entry 重复"));
        }
        let mut data = Vec::new();
        entry
            .read_to_end(&mut data)
            .map_err(|_| archive_error("E_DR_VERIFY_FAILED", "tar entry 读取失败"))?;
        entries.insert(path, data);
    }
    for name in TAR_ENTRIES {
        if !entries.contains_key(name) {
            return Err(archive_error(
                "E_DR_HEADER_MISMATCH",
                format!("tar 缺少固定 entry：{name}"),
            ));
        }
    }
    let db_enc = entries.remove("db.enc").unwrap_or_default();
    let manifest_json = entries.remove("manifest.json").unwrap_or_default();
    let blobs_json = entries.remove("blobs.json").unwrap_or_default();
    let escrow = entries.remove("master-key.escrow").unwrap_or_default();
    if db_enc.len() as u64 != env.header.db_bytes || sha256_hex(&db_enc) != env.header.db_sha256 {
        return Err(archive_error(
            "E_DR_VERIFY_FAILED",
            "db.enc 的 sha/长度与归档头不一致",
        ));
    }
    if sha256_hex(&blobs_json) != env.header.blob_manifest_sha256 {
        return Err(archive_error(
            "E_DR_HEADER_MISMATCH",
            "blobs.json 的 sha 与归档头不一致",
        ));
    }
    let manifest: ArchiveManifest = serde_json::from_slice(&manifest_json)
        .map_err(|_| archive_error("E_DR_HEADER_MISMATCH", "manifest.json 非法"))?;
    let header_value = serde_json::to_value(&env.header)
        .map_err(|_| archive_error("E_DR_HEADER_MISMATCH", "头序列化失败"))?;
    let manifest_value = serde_json::to_value(&manifest.header)
        .map_err(|_| archive_error("E_DR_HEADER_MISMATCH", "清单序列化失败"))?;
    if header_value != manifest_value {
        return Err(archive_error(
            "E_DR_HEADER_MISMATCH",
            "归档头与 manifest.json 同名字段不一致",
        ));
    }
    let master_hex = keys::decrypt_with_identity_file(identity_path, &escrow)?;
    let master_hex = String::from_utf8(master_hex)
        .map_err(|_| archive_error("E_DR_KEY_MISMATCH", "escrow 明文不是 hex"))?;
    let master_key = MasterKey::from_hex(master_hex.trim())
        .map_err(|_| archive_error("E_DR_KEY_MISMATCH", "escrow 中的主密钥非法"))?;
    if keys::master_key_fp(&master_key) != env.header.master_key_fp {
        return Err(archive_error(
            "E_DR_KEY_MISMATCH",
            "escrow 主密钥指纹与归档头不一致",
        ));
    }
    let blobs: BlobSidecar = serde_json::from_slice(&blobs_json)
        .map_err(|_| archive_error("E_DR_VERIFY_FAILED", "blobs.json 非法"))?;
    std::fs::create_dir_all(out_dir).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("创建恢复目录失败：{e}"),
        )
    })?;
    let db_path = out_dir.join("db.enc");
    write_private(&db_path, &db_enc)?;
    Ok(ExtractedArchive {
        header: env.header,
        manifest,
        blobs,
        db_path,
        master_key,
        db_enc,
    })
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    use std::fs::OpenOptions;
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_VERIFY_FAILED",
                format!("写入 {} 失败：{e}", path.display()),
            )
        })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
    }
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_VERIFY_FAILED",
                format!("写入 {} 失败：{e}", path.display()),
            )
        })
}

/// 从快照副本查 live blob，生成 sidecar；无 `blob` 表（B2 未上线）时 blob_count=0。
pub fn sidecar_from_snapshot(
    db: &Db,
    instance_id: &str,
    archive_id: &str,
    slot: &str,
    kind: &str,
) -> Result<(BlobSidecar, Vec<u8>), AppError> {
    let table_exists: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='blob'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let mut blobs = Vec::new();
    let mut blob_epoch = 0i64;
    let mut blob_bytes = 0u64;
    if table_exists > 0 {
        let mut stmt = db
            .conn()
            .prepare(
                "SELECT content_hash,size_bytes,storage_key,key_id,epoch,visibility
                 FROM blob WHERE purged_at IS NULL AND state='complete'
                 ORDER BY content_hash",
            )
            .map_err(|e| {
                dr_error(
                    ErrorCode::Internal,
                    "E_DR_VERIFY_FAILED",
                    format!("查询 blob 失败：{e}"),
                )
            })?;
        let rows = stmt
            .query_map([], |r| {
                Ok(BlobRef {
                    content_hash: r.get(0)?,
                    size: r.get(1)?,
                    storage_key: r.get(2)?,
                    key_id: r.get(3)?,
                    epoch: r.get(4)?,
                    visibility: r.get(5)?,
                })
            })
            .map_err(|e| {
                dr_error(
                    ErrorCode::Internal,
                    "E_DR_VERIFY_FAILED",
                    format!("查询 blob 失败：{e}"),
                )
            })?;
        for row in rows {
            let item = row.map_err(|e| {
                dr_error(
                    ErrorCode::Internal,
                    "E_DR_VERIFY_FAILED",
                    format!("读取 blob 失败：{e}"),
                )
            })?;
            blob_epoch = blob_epoch.max(item.epoch);
            blob_bytes = blob_bytes.saturating_add(item.size.max(0) as u64);
            blobs.push(item);
        }
    }
    let sidecar = BlobSidecar {
        schema: 1,
        archive_id: archive_id.to_string(),
        instance_id: instance_id.to_string(),
        slot: slot.to_string(),
        kind: kind.to_string(),
        blob_epoch,
        blob_count: blobs.len() as i64,
        blob_bytes,
        blobs,
    };
    let json = serde_json::to_vec_pretty(&sidecar).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_ARCHIVE_BUILD",
            format!("序列化 sidecar 失败：{e}"),
        )
    })?;
    Ok((sidecar, json))
}

/// 原子写本地 sidecar（0640），供同 slot 重跑补传。
pub fn write_sidecar(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    use std::fs::OpenOptions;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_ARCHIVE_BUILD",
                format!("创建 sidecar 目录失败：{e}"),
            )
        })?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_ARCHIVE_BUILD",
                format!("写 sidecar 临时文件失败：{e}"),
            )
        })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o640));
    }
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_ARCHIVE_BUILD",
                format!("fsync sidecar 失败：{e}"),
            )
        })?;
    std::fs::rename(&tmp, path).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_ARCHIVE_BUILD",
            format!("rename sidecar 失败：{e}"),
        )
    })
}

pub fn escrow_master_key(master: &MasterKey, recipients: &[String]) -> Result<Vec<u8>, AppError> {
    keys::encrypt_to_recipients(recipients, master.to_hex().as_bytes())
}

pub fn sha256_file(path: &Path) -> Result<String, AppError> {
    let bytes = std::fs::read(path).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("读取文件失败：{e}"),
        )
    })?;
    Ok(sha256_hex(&bytes))
}

pub fn object_sha(meta: &ObjectMeta) -> &str {
    &meta.sha256
}
