//! 8 段恢复 / 双层校验（设计 §3.8/§3.9；DR-23/24/26/27/28/31/32/43/44）。
//!
//! 恢复只在管理员显式 `--identity` 时读取 identity；不写业务表、不刷 E19。
//! 目标库先写同目录临时文件，校验/清单比对通过后才 rename；任何失败都不产生
//! `crm.db`，也不留下明文 SQLite（`db.enc` 本身是 SQLCipher 密文）。

use crate::dr::backend::DrBackend;
use crate::dr::config::DrConfig;
use crate::dr::{archive, dr_error};
use chrono::Utc;
use crm_core::backup::{self, BackupManifest};
use crm_core::foundation::{sha256_hex, AppError};
use crm_core::store::Db;
use crm_core::ErrorCode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const REPORT_FILE: &str = "dr-restore-report.json";
pub const MARKER_FILE: &str = ".dr-restored";
/// 核心恢复预算（8 段合计，设计 §3.8）。
pub const RTO_CORE_BUDGET_SECS: u64 = 44 * 60;
/// RTO 目标上限（含附件并行）。
pub const RTO_TARGET_SECS: u64 = 120 * 60;

#[derive(Clone, Debug, Serialize)]
pub struct Segment {
    pub id: String,
    pub name: String,
    pub duration_ms: u64,
    pub ok: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RtoReport {
    pub budget_secs: u64,
    pub target_secs: u64,
    pub measured_secs: u64,
    pub within_budget: bool,
    pub within_target: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MissingBlob {
    pub content_hash: String,
    pub storage_key: String,
    pub size: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct RestoreReport {
    pub schema: u32,
    pub ok: bool,
    pub archive: String,
    pub archive_id: String,
    pub instance_id: String,
    pub slot: String,
    pub kind: String,
    pub target: String,
    pub data_dir: String,
    pub master_key_fp: String,
    pub dr_key_fps: Vec<String>,
    pub blob_count: i64,
    pub blob_bytes: u64,
    pub blob_pending: bool,
    pub blob_epoch: i64,
    pub manifest: BackupManifest,
    pub segments: Vec<Segment>,
    pub total_ms: u64,
    pub rto: RtoReport,
    pub degraded: bool,
    pub missing_blobs: Vec<MissingBlob>,
    pub warnings: Vec<String>,
}

struct DirGuard(PathBuf);
impl Drop for DirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct FileGuard(Option<PathBuf>);
impl FileGuard {
    fn disarm(&mut self) {
        self.0 = None;
    }
}
impl Drop for FileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

fn set_private(path: &Path) -> Result<(), AppError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_VERIFY_FAILED",
                format!("设置 {} 权限失败：{e}", path.display()),
            )
        })?;
    }
    Ok(())
}

/// 原子写 JSON（同目录 tmp + fsync + rename，0600）。
pub fn write_json_private(path: &Path, value: &impl Serialize) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_VERIFY_FAILED",
                format!("创建目录失败：{e}"),
            )
        })?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("序列化恢复报告失败：{e}"),
        )
    })?;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp).map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_VERIFY_FAILED",
                format!("写恢复报告失败：{e}"),
            )
        })?;
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|e| {
                dr_error(
                    ErrorCode::Internal,
                    "E_DR_VERIFY_FAILED",
                    format!("落盘恢复报告失败：{e}"),
                )
            })?;
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("rename 恢复报告失败：{e}"),
        )
    })
}

fn stage_dir(cfg: &DrConfig, tag: &str) -> PathBuf {
    cfg.staging_dir.join(format!(
        "{tag}-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ))
}

fn seg(
    list: &mut Vec<Segment>,
    id: &str,
    name: &str,
    started: Instant,
    ok: bool,
    detail: impl Into<String>,
) {
    list.push(Segment {
        id: id.to_string(),
        name: name.to_string(),
        duration_ms: started.elapsed().as_millis() as u64,
        ok,
        detail: detail.into(),
    });
}

/// sidecar 引用集中本地 blob 根缺失的项（恢复不阻塞，写入报告供 `blob-fetch` 补传）。
pub fn missing_blobs(cfg: &DrConfig, sidecar: &archive::BlobSidecar) -> Vec<MissingBlob> {
    let root = cfg
        .db_path
        .parent()
        .map(|p| p.join("blobs"))
        .unwrap_or_else(|| PathBuf::from("blobs"));
    missing_blobs_at(&root, sidecar)
}

/// 指定 blob 根下的缺失引用（恢复按目标库同目录 `blobs/` 判断）。
pub fn missing_blobs_at(root: &Path, sidecar: &archive::BlobSidecar) -> Vec<MissingBlob> {
    sidecar
        .blobs
        .iter()
        .filter(|b| b.storage_key.trim().is_empty() || !root.join(&b.storage_key).exists())
        .map(|b| MissingBlob {
            content_hash: b.content_hash.clone(),
            storage_key: b.storage_key.clone(),
            size: b.size,
        })
        .collect()
}

fn blob_key(cfg: &DrConfig, hash: &str) -> String {
    format!(
        "{}/blobs/{}/{}/{}",
        cfg.instance_id,
        &hash[..2],
        &hash[2..4],
        hash
    )
}

/// 逐 hash 复核远端 blob（存在 + sha256 + 长度）。
pub fn verify_blob_objects(
    cfg: &DrConfig,
    backend: &dyn DrBackend,
    sidecar: &archive::BlobSidecar,
) -> Result<(usize, usize, Vec<MissingBlob>), AppError> {
    let mut verified = 0usize;
    let mut bad = Vec::new();
    for blob in &sidecar.blobs {
        let hash = blob.content_hash.to_lowercase();
        if hash.len() < 4 {
            bad.push(MissingBlob {
                content_hash: blob.content_hash.clone(),
                storage_key: blob.storage_key.clone(),
                size: blob.size,
            });
            continue;
        }
        let mut body = Vec::new();
        match backend.get(&blob_key(cfg, &hash), &mut body) {
            Ok(meta) => {
                let size_ok = blob.size < 0 || meta.bytes == blob.size as u64;
                if sha256_hex(&body) == hash && size_ok {
                    verified += 1;
                } else {
                    bad.push(MissingBlob {
                        content_hash: hash,
                        storage_key: blob.storage_key.clone(),
                        size: blob.size,
                    });
                }
            }
            Err(_) => bad.push(MissingBlob {
                content_hash: hash,
                storage_key: blob.storage_key.clone(),
                size: blob.size,
            }),
        }
    }
    Ok((verified, sidecar.blobs.len(), bad))
}

/// 完整 8 段恢复。失败返回 `E_DR_*`（Validation→CLI exit 2），且不产生目标库。
#[allow(clippy::too_many_arguments)]
pub fn restore_archive(
    cfg: &DrConfig,
    identity_path: &Path,
    archive_key: &str,
    bytes: &[u8],
    target: &Path,
) -> Result<RestoreReport, AppError> {
    let started = Instant::now();
    let mut segments: Vec<Segment> = Vec::new();

    // S1 授权/确认 slot：identity 必须由管理员显式提供且可读。
    let t = Instant::now();
    if !identity_path.is_file() {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_IDENTITY_REQUIRED",
            format!("identity 不存在或不可读：{}", identity_path.display()),
        ));
    }
    seg(
        &mut segments,
        "S1",
        "授权/确认 slot",
        t,
        true,
        format!("identity 可读：{}", identity_path.display()),
    );

    // S2 目标与配置：目标存在即拒绝，绝不覆盖。
    let t = Instant::now();
    cfg.validate()?;
    if target.exists() {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_RESTORE_EXISTS",
            format!("恢复目标已存在，拒绝覆盖：{}", target.display()),
        ));
    }
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                dr_error(
                    ErrorCode::Internal,
                    "E_DR_VERIFY_FAILED",
                    format!("创建恢复目标目录失败：{e}"),
                )
            })?;
        }
    }
    seg(
        &mut segments,
        "S2",
        "目标与配置",
        t,
        true,
        format!("目标不存在、配置通过：{}", target.display()),
    );

    // S3 读归档 + sidecar：解析明文头（只含路由/指纹/完整性）。
    let t = Instant::now();
    let header = archive::parse_envelope(bytes)
        .map_err(|e| {
            let reason = crate::dr::reason_of(&e).unwrap_or("E_DR_VERIFY_FAILED");
            dr_error(e.code, reason, e.message.clone())
        })?
        .header;
    seg(
        &mut segments,
        "S3",
        "读归档+sidecar",
        t,
        true,
        format!(
            "{} 字节，slot={} kind={}",
            bytes.len(),
            header.slot,
            header.kind
        ),
    );

    // S4 完整性校验：header/age magic/长度/instance。
    let t = Instant::now();
    let verified = archive::verify_envelope(bytes, Some(&cfg.instance_id))?;
    if verified.db_bytes == 0 || verified.db_sha256.len() != 64 {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_VERIFY_FAILED",
            "归档头 db_bytes/db_sha256 非法",
        ));
    }
    seg(
        &mut segments,
        "S4",
        "完整性校验",
        t,
        true,
        format!(
            "magic/version/header/age/长度 通过；db={}B",
            verified.db_bytes
        ),
    );

    // S5 age 解密 + escrow 还原 M。
    let stage = stage_dir(cfg, "restore");
    std::fs::create_dir_all(&stage).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("创建恢复临时目录失败：{e}"),
        )
    })?;
    let _cleanup = DirGuard(stage.clone());
    let t = Instant::now();
    let extracted = archive::decrypt_and_extract(bytes, identity_path, &cfg.instance_id, &stage)?;
    seg(
        &mut segments,
        "S5",
        "age 解密+escrow 还原 M",
        t,
        true,
        format!(
            "M 指纹一致（{}）；dr_key_fps={:?}",
            extracted.header.master_key_fp, extracted.header.dr_key_fps
        ),
    );

    // S6 DB 拷入目标（0600）+ verify_backup 清单比对；先写临时文件再 rename。
    let t = Instant::now();
    let file_name = target
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "crm.db".into());
    let tmp_target = target.with_file_name(format!(
        ".{file_name}.dr-restore-{}.tmp",
        std::process::id()
    ));
    let mut tmp_guard = FileGuard(Some(tmp_target.clone()));
    let manifest =
        match backup::restore_to_path(&extracted.db_path, &tmp_target, &extracted.master_key) {
            Ok(m) => m,
            Err(e) => {
                // db.enc 的 sha 已在 S5 校验；解不开只可能是 escrow 的 M 与 db.enc 不匹配。
                let reason =
                    if backup::verify_backup(&extracted.db_path, &extracted.master_key).is_err() {
                        "E_DR_KEY_MISMATCH"
                    } else {
                        "E_DR_VERIFY_FAILED"
                    };
                return Err(dr_error(
                    ErrorCode::Validation,
                    reason,
                    format!("S6 恢复失败：{}", e.message),
                ));
            }
        };
    if manifest != extracted.manifest.backup_manifest {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_VERIFY_FAILED",
            "恢复清单与归档 manifest 不一致（行数/审计序号）",
        ));
    }
    set_private(&tmp_target)?;
    std::fs::rename(&tmp_target, target).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("rename 恢复库失败：{e}"),
        )
    })?;
    tmp_guard.disarm();
    seg(
        &mut segments,
        "S6",
        "DB 拷入+清单比对",
        t,
        true,
        format!(
            "目标 0600；表 {} 张、audit_seq={}、change_log_seq={}",
            manifest.tables.len(),
            manifest.audit_seq,
            manifest.change_log_seq
        ),
    );

    // S7 启动前置检查：schema/user_version + 挂 blob 根。
    let t = Instant::now();
    let db = Db::open(target, &extracted.master_key).map_err(|_| {
        dr_error(
            ErrorCode::Validation,
            "E_DR_KEY_MISMATCH",
            "恢复库无法用 escrow 主密钥打开",
        )
    })?;
    let user_version: i64 = db
        .conn()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(-1);
    if user_version != header.schema_version {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_VERIFY_FAILED",
            format!(
                "schema/user_version 不一致：归档 {}，恢复库 {}",
                header.schema_version, user_version
            ),
        ));
    }
    let blob_root = cfg
        .db_path
        .parent()
        .map(|p| p.join("blobs"))
        .unwrap_or_else(|| cfg.data_dir.join("blobs"));
    std::fs::create_dir_all(&blob_root).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("挂载 blob 根失败：{e}"),
        )
    })?;
    seg(
        &mut segments,
        "S7",
        "启动前置检查",
        t,
        true,
        format!(
            "user_version={}，blob 根={}",
            user_version,
            blob_root.display()
        ),
    );

    // S8 冒烟：清单/审计序号/元数据（不要求附件 hash 在 2h 内可读）。
    let t = Instant::now();
    let actual = backup::manifest(db.conn())?;
    if actual.audit_seq != manifest.audit_seq
        || actual.change_log_seq != manifest.change_log_seq
        || actual.tables != manifest.tables
    {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_VERIFY_FAILED",
            "冒烟清单不一致：审计/游标/表行数",
        ));
    }
    drop(db);
    seg(
        &mut segments,
        "S8",
        "冒烟（清单/审计/元数据）",
        t,
        true,
        format!(
            "audit_seq={} change_log_seq={} audit_latest_at={}",
            actual.audit_seq,
            actual.change_log_seq,
            actual.audit_latest_at.as_deref().unwrap_or("-")
        ),
    );

    let missing = missing_blobs_at(&blob_root, &extracted.blobs);
    let blob_pending = !missing.is_empty();
    let mut warnings = Vec::new();
    if !missing.is_empty() {
        warnings.push(format!(
            "{} 个引用 blob 尚未恢复到本地，核心服务可先启动（E_BLOB_PENDING）",
            missing.len()
        ));
    }
    let now_iso = Utc::now().to_rfc3339();
    let total_ms = started.elapsed().as_millis() as u64;
    let report = RestoreReport {
        schema: 1,
        ok: true,
        archive: archive_key.to_string(),
        archive_id: header.archive_id.clone(),
        instance_id: header.instance_id.clone(),
        slot: header.slot.clone(),
        kind: header.kind.clone(),
        target: target.display().to_string(),
        data_dir: cfg.data_dir.display().to_string(),
        master_key_fp: header.master_key_fp.clone(),
        dr_key_fps: header.dr_key_fps.clone(),
        blob_count: header.blob_count,
        blob_bytes: header.blob_bytes,
        blob_pending,
        blob_epoch: header.blob_epoch,
        manifest,
        segments,
        total_ms,
        rto: RtoReport {
            budget_secs: RTO_CORE_BUDGET_SECS,
            target_secs: RTO_TARGET_SECS,
            measured_secs: total_ms / 1000,
            within_budget: total_ms / 1000 <= RTO_CORE_BUDGET_SECS,
            within_target: total_ms / 1000 <= RTO_TARGET_SECS,
        },
        degraded: !missing.is_empty(),
        missing_blobs: missing,
        warnings,
    };
    std::fs::create_dir_all(&cfg.data_dir).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("创建 data 目录失败：{e}"),
        )
    })?;
    write_json_private(&cfg.data_dir.join(REPORT_FILE), &report)?;
    // 恢复成功标记：防误当生产库双写。
    let marker = cfg.data_dir.join(MARKER_FILE);
    let marker_body = json!({
        "archive": archive_key,
        "archive_id": header.archive_id,
        "slot": header.slot,
        "restored_at": now_iso,
        "target": target.display().to_string(),
        "master_key_fp": header.master_key_fp,
    });
    write_json_private(&marker, &marker_body)?;
    Ok(report)
}

/// `verify --identity`：密文层（header/magic/长度）+ 明文层（解密后 verify_backup 清单）。
pub fn verify_archive(
    cfg: &DrConfig,
    identity_path: &Path,
    archive_key: &str,
    bytes: &[u8],
) -> Result<Value, AppError> {
    let started = Instant::now();
    if !identity_path.is_file() {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_IDENTITY_REQUIRED",
            "verify 需要可读的 --identity 文件",
        ));
    }
    let header = archive::verify_envelope(bytes, Some(&cfg.instance_id))?;
    if header.db_bytes == 0 || header.db_sha256.len() != 64 {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_VERIFY_FAILED",
            "归档头 db_bytes/db_sha256 非法",
        ));
    }
    let ciphertext = json!({
        "ok": true,
        "magic": "CRMDR1",
        "version": 1,
        "bytes": bytes.len(),
        "age_magic": true,
        "instance_match": true,
        "db_bytes": header.db_bytes,
        "db_sha256": header.db_sha256,
        "blob_manifest_sha256": header.blob_manifest_sha256,
    });

    let stage = stage_dir(cfg, "verify");
    std::fs::create_dir_all(&stage).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("创建校验临时目录失败：{e}"),
        )
    })?;
    let _cleanup = DirGuard(stage.clone());
    let extracted = archive::decrypt_and_extract(bytes, identity_path, &cfg.instance_id, &stage)?;
    let actual = backup::verify_backup(&extracted.db_path, &extracted.master_key)?;
    if actual != extracted.manifest.backup_manifest {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_VERIFY_FAILED",
            "明文层清单与归档 manifest 不一致",
        ));
    }
    let db = Db::open(&extracted.db_path, &extracted.master_key)?;
    let user_version: i64 = db
        .conn()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(-1);
    if user_version != header.schema_version {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_VERIFY_FAILED",
            "明文层 user_version 与归档头不一致",
        ));
    }
    drop(db);
    Ok(json!({
        "ok": true,
        "command": "verify",
        "archive": archive_key,
        "archive_id": header.archive_id,
        "slot": header.slot,
        "kind": header.kind,
        "instance_id": header.instance_id,
        "dr_key_fps": header.dr_key_fps,
        "master_key_fp": header.master_key_fp,
        "blob_count": extracted.blobs.blob_count,
        "blob_bytes": extracted.blobs.blob_bytes,
        "ciphertext": ciphertext,
        "plaintext": {
            "ok": true,
            "manifest_match": true,
            "user_version": user_version,
            "manifest": actual,
        },
        "total_ms": started.elapsed().as_millis() as u64,
    }))
}
