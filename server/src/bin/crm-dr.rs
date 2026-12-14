//! S9.B4 `crm-dr`：DR 运维/恢复 CLI。
//!
//! 退出码：0 成功；2 参数/校验/需要 identity；3 flock 冲突；4 运行/后端失败。
//! identity 只在 `verify/restore/blob-fetch` 由 `--identity` 显式读取，永不写日志/status。

use crm_core::crypto::MasterKey;
use crm_core::foundation::{sha256_hex, AppError};
use crm_core::ErrorCode;
use crm_server::bootstrap;
use crm_server::dr::archive;
use crm_server::dr::backend::{BackendConfig, DrBackend, MemoryBackend, S3Backend, SftpBackend};
use crm_server::dr::config::DrConfig;
use crm_server::dr::keys;
use crm_server::dr::run::{self, RunKind};
use crm_server::dr::status;
use crm_server::dr::{dr_error, reason_of};
use crm_server::dr::{drill, restore, retention};
use serde_json::json;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

struct CliError {
    exit: i32,
    error: AppError,
}

impl CliError {
    fn new(exit: i32, error: AppError) -> Self {
        CliError { exit, error }
    }
}

impl From<AppError> for CliError {
    fn from(error: AppError) -> Self {
        let exit = match error.code {
            ErrorCode::Validation | ErrorCode::Denied | ErrorCode::NotFound => 2,
            _ => 4,
        };
        CliError { exit, error }
    }
}

fn main() {
    match run() {
        Ok(value) => println!("{value}"),
        Err(e) => {
            let payload = json!({
                "ok": false,
                "error": {
                    "code": e.error.code.as_str(),
                    "reason": reason_of(&e.error).unwrap_or("E_DR_UNKNOWN"),
                    "message": e.error.message,
                }
            });
            eprintln!("{payload}");
            std::process::exit(e.exit);
        }
    }
}

fn usage() -> String {
    "用法：crm-dr keygen --offline [--out-dir DIR] [--recovery-code CODE] | key-fp (--recipient R | --config F) | \
     backup [--kind slot|daily] [--now RFC3339] [--config F] [--json] | prune [--now RFC3339] [--config F] [--json] | \
     verify --identity PATH [ARCHIVE] [--config F] | restore --identity PATH --target PATH [ARCHIVE] [--config F] | \
     blob-fetch --identity PATH [--missing] [--blob-root DIR] [--config F] | capacity [--config F] | status [--config F] | config-check [--config F] | \
     recover --recovery PATH (--passphrase PASS|--passphrase-file F) --out PATH | \
     drill --local [--out DIR] [--manifest-mismatch] [--degraded] [--bandwidth [MBPS]] [--verify-blobs] [--corrupt] [--smoke] [--onfailure]"
        .to_string()
}

fn run() -> Result<serde_json::Value, CliError> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("keygen") => cmd_keygen(&args),
        Some("key-fp") => cmd_key_fp(&args),
        Some("recover") => cmd_recover(&args),
        Some("backup") => cmd_backup(&args, false),
        Some("prune") => cmd_prune(&args),
        Some("verify") => cmd_verify(&args),
        Some("restore") => cmd_restore(&args),
        Some("blob-fetch") => cmd_blob_fetch(&args),
        Some("capacity") => cmd_capacity(&args),
        Some("status") => cmd_status(&args),
        Some("config-check") => cmd_config_check(&args),
        Some("drill") => cmd_drill(&args),
        _ => Err(CliError::new(
            2,
            dr_error(ErrorCode::Validation, "E_DR_USAGE", usage()),
        )),
    }
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn config_path(args: &[String]) -> String {
    arg_value(args, "--config")
        .or_else(|| std::env::var("CRM_DR_CONFIG").ok())
        .unwrap_or_else(|| "etc/crm/dr.toml".to_string())
}

fn load_config(args: &[String]) -> Result<DrConfig, CliError> {
    DrConfig::from_file(Path::new(&config_path(args))).map_err(CliError::from)
}

fn now_from(args: &[String]) -> Result<chrono::DateTime<chrono::Utc>, CliError> {
    match arg_value(args, "--now") {
        Some(raw) => Ok(chrono::DateTime::parse_from_rfc3339(&raw)
            .map_err(|e| {
                CliError::new(
                    2,
                    dr_error(
                        ErrorCode::Validation,
                        "E_DR_USAGE",
                        format!("--now 不是 RFC3339：{e}"),
                    ),
                )
            })?
            .with_timezone(&chrono::Utc)),
        None => Ok(chrono::Utc::now()),
    }
}

fn master_key() -> Result<MasterKey, CliError> {
    let hex = bootstrap::key_hex_from_env()
        .map_err(|e| CliError::new(2, dr_error(ErrorCode::Validation, "E_DR_NOT_CONFIGURED", e)))?;
    MasterKey::from_hex(&hex).map_err(|e| CliError::from(e))
}

fn make_backend(cfg: &DrConfig) -> Result<Box<dyn DrBackend>, CliError> {
    match &cfg.backend {
        BackendConfig::Memory => Ok(Box::new(MemoryBackend::new())),
        BackendConfig::S3(s3) => Ok(Box::new(S3Backend::new(s3, &cfg.instance_id)?)),
        BackendConfig::Sftp(sftp) => Ok(Box::new(SftpBackend::new(sftp.clone())?)),
    }
}

/// flock LOCK_EX|LOCK_NB；失败退出码 3。FFI 直接调用，避免新增 crate。
#[cfg(unix)]
fn acquire_lock(data_dir: &Path) -> Result<std::fs::File, CliError> {
    use std::os::unix::io::AsRawFd;
    extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }
    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;
    std::fs::create_dir_all(data_dir).map_err(|e| {
        CliError::new(
            4,
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("创建 data 目录失败：{e}"),
            ),
        )
    })?;
    let path = data_dir.join("dr.lock");
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| {
            CliError::new(
                4,
                dr_error(
                    ErrorCode::Internal,
                    "E_DR_BACKEND_UNAVAILABLE",
                    format!("打开锁文件失败：{e}"),
                ),
            )
        })?;
    let rc = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
    if rc != 0 {
        return Err(CliError::new(
            3,
            dr_error(
                ErrorCode::Conflict,
                "E_DR_RUN_PENDING",
                "另一个 crm-dr 正在运行（flock 冲突），本轮退出",
            ),
        ));
    }
    Ok(file)
}

#[cfg(not(unix))]
fn acquire_lock(data_dir: &Path) -> Result<std::fs::File, CliError> {
    let _ = data_dir;
    Err(CliError::new(
        2,
        dr_error(
            ErrorCode::Validation,
            "E_DR_NOT_CONFIGURED",
            "crm-dr 仅支持 Unix flock",
        ),
    ))
}

fn write_mode(path: &Path, bytes: &[u8], mode: u32) -> Result<(), CliError> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|e| {
            CliError::new(
                2,
                dr_error(
                    ErrorCode::Validation,
                    "E_DR_IDENTITY_REQUIRED",
                    format!("写入 {} 失败：{e}", path.display()),
                ),
            )
        })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(mode));
    }
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| {
            CliError::new(
                2,
                dr_error(
                    ErrorCode::Validation,
                    "E_DR_IDENTITY_REQUIRED",
                    format!("写入 {} 失败：{e}", path.display()),
                ),
            )
        })
}

fn cmd_keygen(args: &[String]) -> Result<serde_json::Value, CliError> {
    if !has_flag(args, "--offline") {
        return Err(CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_IDENTITY_REQUIRED",
                "keygen 必须在离线工作站执行，必须显式传 --offline",
            ),
        ));
    }
    let out_dir = PathBuf::from(arg_value(args, "--out-dir").unwrap_or_else(|| ".".into()));
    let (identity, recipient) = keys::generate_identity();
    let fp = keys::fingerprint(&recipient);
    std::fs::create_dir_all(&out_dir).map_err(|e| {
        CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_IDENTITY_REQUIRED",
                format!("创建目录失败：{e}"),
            ),
        )
    })?;
    let identity_path = out_dir.join("dr-identity.agekey");
    write_mode(&identity_path, identity.as_bytes(), 0o600)?;
    write_mode(
        &out_dir.join("dr-recipient.txt"),
        format!("{recipient}\n").as_bytes(),
        0o644,
    )?;
    let mut out = json!({
        "ok": true,
        "command": "keygen",
        "offline": true,
        "recipient": recipient,
        "dr_key_fp": fp,
        "identity_file": identity_path.display().to_string(),
        "warning": "identity 离线双份保管；恢复码与 identity 分开放置；不得上传服务器/仓库/证据",
    });
    if let Some(code) = arg_value(args, "--recovery-code") {
        let blob = keys::wrap_identity_with_recovery(&identity, &code)?;
        let path = out_dir.join("dr-recovery.json");
        let bytes = serde_json::to_vec_pretty(&blob).map_err(|e| {
            CliError::new(
                2,
                dr_error(
                    ErrorCode::Validation,
                    "E_DR_RECOVERY_DENIED",
                    format!("序列化恢复码失败：{e}"),
                ),
            )
        })?;
        write_mode(&path, &bytes, 0o600)?;
        out["recovery_file"] = json!(path.display().to_string());
        out["recovery_fp"] = json!(fp);
    }
    Ok(out)
}

fn cmd_recover(args: &[String]) -> Result<serde_json::Value, CliError> {
    let blob_path = PathBuf::from(arg_value(args, "--recovery").ok_or_else(|| {
        CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_USAGE",
                "recover 需要 --recovery <dr-recovery.json>",
            ),
        )
    })?);
    let passphrase = match arg_value(args, "--passphrase") {
        Some(code) => code,
        None => match arg_value(args, "--passphrase-file") {
            Some(path) => std::fs::read_to_string(&path)
                .map_err(|e| {
                    CliError::new(
                        2,
                        dr_error(
                            ErrorCode::Validation,
                            "E_DR_RECOVERY_DENIED",
                            format!("读取口令文件失败：{e}"),
                        ),
                    )
                })?
                .trim()
                .to_string(),
            None => {
                return Err(CliError::new(
                    2,
                    dr_error(
                        ErrorCode::Validation,
                        "E_DR_USAGE",
                        "recover 需要 --passphrase 或 --passphrase-file",
                    ),
                ))
            }
        },
    };
    let out = PathBuf::from(arg_value(args, "--out").ok_or_else(|| {
        CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_USAGE",
                "recover 需要 --out <identity path>",
            ),
        )
    })?);
    if out.exists() {
        return Err(CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_USAGE",
                "identity 输出已存在，拒绝覆盖",
            ),
        ));
    }
    let bytes = std::fs::read(&blob_path).map_err(|e| {
        CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_RECOVERY_DENIED",
                format!("读取恢复码文件失败：{e}"),
            ),
        )
    })?;
    let blob: keys::DrRecoveryBlob = serde_json::from_slice(&bytes).map_err(|e| {
        CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_RECOVERY_DENIED",
                format!("恢复码文件非法：{e}"),
            ),
        )
    })?;
    // 只解出 identity 写 0600 文件；不打印 identity/明文到 stdout/stderr。
    let identity = keys::unwrap_identity_with_recovery(&blob, &passphrase)?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).ok();
        }
    }
    write_mode(&out, identity.as_bytes(), 0o600)?;
    Ok(json!({
        "ok": true,
        "command": "recover",
        "identity_out": out.display().to_string(),
        "mode": "0600",
        "warning": "identity 离线双份保管；恢复码与 identity 分开放置；不得上传服务器/仓库/证据",
    }))
}

fn cmd_key_fp(args: &[String]) -> Result<serde_json::Value, CliError> {
    let recipients: Vec<String> = if let Some(raw) = arg_value(args, "--recipient") {
        vec![raw]
    } else if let Some(file) = arg_value(args, "--recipient-file") {
        std::fs::read_to_string(&file)
            .map_err(|e| {
                CliError::new(
                    2,
                    dr_error(
                        ErrorCode::Validation,
                        "E_DR_NOT_CONFIGURED",
                        format!("读取 recipient 失败：{e}"),
                    ),
                )
            })?
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect()
    } else {
        load_config(args)?.recipients
    };
    if recipients.is_empty() {
        return Err(CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_NOT_CONFIGURED",
                "没有 recipient",
            ),
        ));
    }
    let fps: Vec<String> = recipients.iter().map(|r| keys::fingerprint(r)).collect();
    Ok(json!({"ok": true, "command": "key-fp", "dr_key_fps": fps}))
}

fn cmd_backup(args: &[String], _prune_only: bool) -> Result<serde_json::Value, CliError> {
    let cfg = load_config(args)?;
    let now = now_from(args)?;
    let kind = match arg_value(args, "--kind")
        .unwrap_or_else(|| "slot".into())
        .as_str()
    {
        "slot" => RunKind::Slot,
        "daily" => RunKind::Daily,
        other => {
            return Err(CliError::new(
                2,
                dr_error(
                    ErrorCode::Validation,
                    "E_DR_USAGE",
                    format!("--kind 仅 slot|daily：{other}"),
                ),
            ))
        }
    };
    let _lock = acquire_lock(&cfg.data_dir)?;
    let key = master_key()?;
    let backend = make_backend(&cfg)?;
    let outcome = run::run_backup(&cfg, backend.as_ref(), &key, now, kind, &run::SystemSleeper)?;
    Ok(json!({
        "ok": true,
        "command": "backup",
        "skipped": outcome.skipped,
        "archive_id": outcome.archive_id,
        "archive": outcome.archive_key,
        "bytes": outcome.archive_bytes,
        "dr_key_fps": outcome.dr_key_fps,
        "blob_count": outcome.blob_count,
        "blob_bytes": outcome.blob_bytes,
        "blob_pending": outcome.blob_pending,
        "pruned_archives": outcome.prune.deleted_archives,
        "pruned_blobs": outcome.prune.deleted_blobs,
        "prune_warn": outcome.prune.warn,
        "status": outcome.status,
    }))
}

fn cmd_prune(args: &[String]) -> Result<serde_json::Value, CliError> {
    let cfg = load_config(args)?;
    let now = now_from(args)?;
    let _lock = acquire_lock(&cfg.data_dir)?;
    let backend = make_backend(&cfg)?;
    let outcome = retention::prune(&cfg, backend.as_ref(), now)?;
    Ok(json!({
        "ok": true,
        "command": "prune",
        "deleted_archives": outcome.deleted_archives,
        "deleted_blobs": outcome.deleted_blobs,
        "deleted_sidecars": outcome.deleted_sidecars,
        "warn": outcome.warn,
    }))
}

fn latest_archive(cfg: &DrConfig, backend: &dyn DrBackend) -> Result<(String, Vec<u8>), CliError> {
    let items = backend.list(&cfg.archive_prefix())?;
    let key = items
        .iter()
        .filter(|m| m.key.ends_with(".crmdr"))
        .map(|m| m.key.clone())
        .max()
        .ok_or_else(|| {
            CliError::new(
                2,
                dr_error(ErrorCode::NotFound, "E_DR_NO_ARCHIVE", "远端没有任何归档"),
            )
        })?;
    let mut body = Vec::new();
    backend.get(&key, &mut body)?;
    Ok((key, body))
}

fn temp_dir(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "crm-dr-{tag}-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ))
}

fn cmd_verify(args: &[String]) -> Result<serde_json::Value, CliError> {
    let cfg = load_config(args)?;
    let identity = arg_value(args, "--identity").ok_or_else(|| {
        CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_IDENTITY_REQUIRED",
                "verify 需要 --identity <path>",
            ),
        )
    })?;
    let backend = make_backend(&cfg)?;
    let (archive_key, bytes) = match arg_value(args, "--archive") {
        Some(path) => (
            path.clone(),
            std::fs::read(&path).map_err(|e| {
                CliError::new(
                    2,
                    dr_error(
                        ErrorCode::Validation,
                        "E_DR_NO_ARCHIVE",
                        format!("读取归档失败：{e}"),
                    ),
                )
            })?,
        ),
        None => latest_archive(&cfg, backend.as_ref())?,
    };
    // 密文层（header/magic/长度）+ 明文层（解密后 verify_backup 清单比对）。
    let value = restore::verify_archive(&cfg, Path::new(&identity), &archive_key, &bytes)?;
    Ok(value)
}

fn cmd_restore(args: &[String]) -> Result<serde_json::Value, CliError> {
    let cfg = load_config(args)?;
    let identity = arg_value(args, "--identity").ok_or_else(|| {
        CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_IDENTITY_REQUIRED",
                "restore 需要 --identity <path>",
            ),
        )
    })?;
    let target = PathBuf::from(arg_value(args, "--target").ok_or_else(|| {
        CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_USAGE",
                "restore 需要 --target <db path>",
            ),
        )
    })?);
    if target.exists() {
        return Err(CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_RESTORE_EXISTS",
                "恢复目标已存在，拒绝覆盖",
            ),
        ));
    }
    let backend = make_backend(&cfg)?;
    let (archive_key, bytes) = match arg_value(args, "--archive") {
        Some(path) => (
            path.clone(),
            std::fs::read(&path).map_err(|e| {
                CliError::new(
                    2,
                    dr_error(
                        ErrorCode::Validation,
                        "E_DR_NO_ARCHIVE",
                        format!("读取归档失败：{e}"),
                    ),
                )
            })?,
        ),
        None => latest_archive(&cfg, backend.as_ref())?,
    };
    let report =
        restore::restore_archive(&cfg, Path::new(&identity), &archive_key, &bytes, &target)?;
    let mut value = serde_json::to_value(&report).map_err(|e| {
        CliError::new(
            4,
            dr_error(
                ErrorCode::Internal,
                "E_DR_VERIFY_FAILED",
                format!("序列化恢复报告失败：{e}"),
            ),
        )
    })?;
    value["command"] = json!("restore");
    Ok(value)
}

fn cmd_blob_fetch(args: &[String]) -> Result<serde_json::Value, CliError> {
    let cfg = load_config(args)?;
    let identity = arg_value(args, "--identity").ok_or_else(|| {
        CliError::new(
            2,
            dr_error(
                ErrorCode::Validation,
                "E_DR_IDENTITY_REQUIRED",
                "blob-fetch 需要 --identity <path>",
            ),
        )
    })?;
    let blob_root = PathBuf::from(
        arg_value(args, "--blob-root")
            .or_else(|| std::env::var("CRM_BLOB_DIR").ok())
            .unwrap_or_else(|| "data/blobs".into()),
    );
    let missing_mode = has_flag(args, "--missing");
    let backend = make_backend(&cfg)?;
    let referenced: Vec<restore::MissingBlob> = if missing_mode {
        // 以恢复报告为准补传：只处理本次恢复缺失的引用，复核 sha256。
        let path = cfg.data_dir.join(restore::REPORT_FILE);
        let text = std::fs::read_to_string(&path).map_err(|e| {
            CliError::new(
                2,
                dr_error(
                    ErrorCode::NotFound,
                    "E_DR_NO_RESTORE_REPORT",
                    format!("读取 {} 失败：{e}", path.display()),
                ),
            )
        })?;
        let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
            CliError::new(
                2,
                dr_error(
                    ErrorCode::Validation,
                    "E_DR_VERIFY_FAILED",
                    format!("恢复报告非法：{e}"),
                ),
            )
        })?;
        serde_json::from_value::<Vec<restore::MissingBlob>>(
            value.get("missing_blobs").cloned().unwrap_or(json!([])),
        )
        .map_err(|e| {
            CliError::new(
                2,
                dr_error(
                    ErrorCode::Validation,
                    "E_DR_VERIFY_FAILED",
                    format!("恢复报告 missing_blobs 非法：{e}"),
                ),
            )
        })?
    } else {
        let (archive_key, bytes) = latest_archive(&cfg, backend.as_ref())?;
        let out_dir = temp_dir("blobfetch");
        let extracted =
            archive::decrypt_and_extract(&bytes, Path::new(&identity), &cfg.instance_id, &out_dir)?;
        let refs = extracted
            .blobs
            .blobs
            .iter()
            .map(|b| restore::MissingBlob {
                content_hash: b.content_hash.clone(),
                storage_key: b.storage_key.clone(),
                size: b.size,
            })
            .collect();
        let _ = std::fs::remove_dir_all(&out_dir);
        let _ = archive_key;
        refs
    };
    let mut fetched = 0usize;
    let mut missing = 0usize;
    let mut mismatched = 0usize;
    let mut skipped = 0usize;
    for blob in &referenced {
        let storage_key = if blob.storage_key.trim().is_empty() {
            let hash = blob.content_hash.to_lowercase();
            format!("blobs/{}/{}/{}", &hash[..2], &hash[2..4], hash)
        } else {
            blob.storage_key.clone()
        };
        let target = blob_root.join(&storage_key);
        if target.exists() {
            skipped += 1;
            continue;
        }
        let hash = blob.content_hash.to_lowercase();
        if hash.len() < 4 {
            missing += 1;
            continue;
        }
        let key = format!(
            "{}/blobs/{}/{}/{}",
            cfg.instance_id,
            &hash[..2],
            &hash[2..4],
            hash
        );
        let mut body = Vec::new();
        match backend.get(&key, &mut body) {
            Ok(meta) => {
                let size_ok = blob.size < 0 || meta.bytes == blob.size as u64;
                if !size_ok || sha256_hex(&body) != hash {
                    mismatched += 1;
                    continue;
                }
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent).ok();
                }
                write_mode(&target, &body, 0o600)?;
                fetched += 1;
            }
            Err(_) => missing += 1,
        }
    }
    Ok(json!({
        "ok": true,
        "command": "blob-fetch",
        "mode": if missing_mode { "missing" } else { "all" },
        "referenced": referenced.len(),
        "fetched": fetched,
        "skipped": skipped,
        "missing": missing,
        "mismatched": mismatched,
        "blob_root": blob_root.display().to_string(),
    }))
}

fn cmd_drill(args: &[String]) -> Result<serde_json::Value, CliError> {
    if !has_flag(args, "--local") {
        return Err(CliError::new(
            2,
            dr_error(ErrorCode::Validation, "E_DR_USAGE", "drill 需要 --local"),
        ));
    }
    let out_dir =
        PathBuf::from(arg_value(args, "--out").unwrap_or_else(|| "s9/evidence/b4/drill".into()));
    let bandwidth_mbps = if has_flag(args, "--bandwidth") {
        let pos = args.iter().position(|a| a == "--bandwidth").unwrap_or(0);
        Some(
            args.get(pos + 1)
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(100.0),
        )
    } else {
        None
    };
    let opts = drill::DrillOptions {
        out_dir,
        manifest_mismatch: has_flag(args, "--manifest-mismatch"),
        degraded: has_flag(args, "--degraded"),
        bandwidth_mbps,
        verify_blobs: has_flag(args, "--verify-blobs"),
        corrupt: has_flag(args, "--corrupt"),
        smoke: has_flag(args, "--smoke"),
        onfailure: has_flag(args, "--onfailure"),
    };
    let value = drill::run_local(&opts)?;
    if value.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(CliError::new(
            4,
            dr_error(ErrorCode::Internal, "E_DR_DRILL_FAILED", "演练存在失败模式"),
        ));
    }
    Ok(value)
}

fn cmd_capacity(args: &[String]) -> Result<serde_json::Value, CliError> {
    let cfg = load_config(args)?;
    let backend = make_backend(&cfg)?;
    let cap = backend.capacity()?;
    Ok(json!({
        "ok": true,
        "command": "capacity",
        "backend": backend.name(),
        "configured_capacity_bytes": cfg.capacity_bytes,
        "total_bytes": cap.as_ref().and_then(|c| c.total_bytes),
        "available_bytes": cap.as_ref().and_then(|c| c.available_bytes),
        "note": "S3 容量需 MinIO admin/quota（batch B）；本命令不伪造不可得数据",
    }))
}

fn cmd_status(args: &[String]) -> Result<serde_json::Value, CliError> {
    let cfg = load_config(args)?;
    let st = status::read_status(&status::status_path(&cfg.data_dir))?;
    let view = status::view(st, chrono::Utc::now());
    Ok(json!({"ok": true, "command": "status", "status": view}))
}

fn cmd_config_check(args: &[String]) -> Result<serde_json::Value, CliError> {
    let cfg = load_config(args)?;
    cfg.validate()?;
    let backend = make_backend(&cfg)?;
    Ok(json!({
        "ok": true,
        "command": "config-check",
        "instance_id": cfg.instance_id,
        "backend": backend.name(),
        "dr_key_fps": keys::recipients_fps(&cfg.recipients),
        "recipients": cfg.recipients.len(),
        "db_path": cfg.db_path.display().to_string(),
        "data_dir": cfg.data_dir.display().to_string(),
        "staging_dir": cfg.staging_dir.display().to_string(),
        "min_free_bytes": cfg.min_free_bytes,
        "prune_enabled": cfg.prune_enabled,
    }))
}
