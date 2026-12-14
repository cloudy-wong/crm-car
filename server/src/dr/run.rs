//! 备份运行：slot/daily → 本地快照 → sidecar → `.crmdr` → 发布 → blob 复制 → 状态/prune。
//!
//! 单轮重试 3 次退避 1s/5s/30s（sleeper 可注入）；403/凭据错误不重试；
//! 失败保留旧归档、不 prune；自动运行不写 E19。

use crate::dr::archive::{self, ArchiveHeader};
use crate::dr::backend::{DrBackend, ObjectMeta, PutOutcome};
use crate::dr::config::DrConfig;
use crate::dr::keys;
use crate::dr::retention;
use crate::dr::status::{self, DrStatus};
use crate::dr::{dr_error, reason_of};
use chrono::{DateTime, Duration as ChronoDuration, FixedOffset, Timelike, Utc};
use crm_core::backup;
use crm_core::crypto::MasterKey;
use crm_core::foundation::{sha256_hex, AppError};
use crm_core::store::Db;
use crm_core::ErrorCode;
use serde::Serialize;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const BACKOFF: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(30),
];
const DRAIN_BYTES_PER_SEC: u64 = 2_500_000; // 20Mbps

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    Slot,
    Daily,
}

impl RunKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            RunKind::Slot => "slot",
            RunKind::Daily => "daily",
        }
    }
}

pub trait Sleeper: Send + Sync {
    fn sleep(&self, duration: Duration);
}

pub struct SystemSleeper;

impl Sleeper for SystemSleeper {
    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct BackupOutcome {
    pub skipped: bool,
    pub archive_key: String,
    pub archive_bytes: u64,
    pub archive_id: String,
    pub dr_key_fps: Vec<String>,
    pub blob_count: i64,
    pub blob_bytes: u64,
    pub blob_pending: bool,
    pub status: DrStatus,
    pub prune: retention::PruneOutcome,
}

fn slot_for(now: DateTime<Utc>, kind: RunKind) -> (String, chrono::NaiveDate) {
    match kind {
        RunKind::Slot => {
            let minute = (now.minute() / 15) * 15;
            let floored = now
                .with_minute(minute)
                .and_then(|t| t.with_second(0))
                .and_then(|t| t.with_nanosecond(0))
                .unwrap_or(now);
            (
                floored.format("%Y%m%dT%H%M").to_string(),
                floored.date_naive(),
            )
        }
        RunKind::Daily => {
            // Asia/Shanghai 无夏令时，用固定 +08:00 求业务日 D（不得落 D-1）。
            let offset = FixedOffset::east_opt(8 * 3600)
                .unwrap_or_else(|| FixedOffset::east_opt(0).unwrap());
            let d = now.with_timezone(&offset).date_naive();
            (d.format("%Y%m%d").to_string(), d)
        }
    }
}

fn available_bytes(path: &Path) -> Option<u64> {
    let output = std::process::Command::new("df")
        .args(["-B1", "--output=avail", &path.to_string_lossy()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .nth(1)
        .and_then(|l| l.trim().parse::<u64>().ok())
}

/// 可观测字段：桶容量/可用空间（0=未知）；<20% 由 status.view 判 critical。
fn fill_observability(cfg: &DrConfig, st: &mut DrStatus) {
    st.capacity_bytes = cfg.capacity_bytes.unwrap_or(0);
    st.available_bytes = available_bytes(&cfg.staging_dir).unwrap_or(0);
}

/// journald 一行告警（stderr 由 systemd 收）；webhook 失败只记录、不阻断备份（DR-38）。
fn emit_alert(st: &DrStatus, now: DateTime<Utc>) {
    if let Some(line) = status::alert_line(st, now) {
        tracing::warn!("{line}");
        notify_webhook(&line);
    }
}

fn notify_webhook(line: &str) {
    let Ok(url) = std::env::var("DR_WEBHOOK_URL") else {
        return;
    };
    if url.trim().is_empty() {
        return;
    }
    match post_http(url.trim(), line) {
        Ok(()) => tracing::warn!("dr.alert webhook=ok"),
        Err(err) => tracing::warn!("dr.alert webhook_failed={err}（不阻断备份）"),
    }
}

/// 极简 HTTP POST（5s 超时、1 次）；https 由反代终止，本进程不伪造 TLS。
fn post_http(url: &str, line: &str) -> Result<(), String> {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| "仅支持 http://（https 未测）".to_string())?;
    let (hostport, path) = match rest.split_once('/') {
        Some((host, path)) => (host, format!("/{path}")),
        None => (rest, "/".to_string()),
    };
    let addr = if hostport.contains(':') {
        hostport.to_string()
    } else {
        format!("{hostport}:80")
    };
    let socket: std::net::SocketAddr =
        addr.parse().map_err(|e| format!("webhook 地址非法：{e}"))?;
    let mut stream = TcpStream::connect_timeout(&socket, Duration::from_secs(5))
        .map_err(|e| format!("连接失败：{e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let body = line.as_bytes();
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {hostport}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .and_then(|_| stream.write_all(body))
        .map_err(|e| format!("发送失败：{e}"))?;
    let mut buf = [0u8; 64];
    let n = stream.read(&mut buf).unwrap_or(0);
    let head = String::from_utf8_lossy(&buf[..n]);
    if head.starts_with("HTTP/1.") {
        Ok(())
    } else {
        Err("非 HTTP 响应".into())
    }
}

fn blob_root_for(db_path: &Path) -> PathBuf {
    if let Ok(dir) = std::env::var("CRM_BLOB_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    db_path
        .parent()
        .map(|p| p.join("blobs"))
        .unwrap_or_else(|| PathBuf::from("blobs"))
}

fn blob_meta_value(db: &Db, key: &str) -> i64 {
    db.conn()
        .query_row("SELECT value FROM blob_meta WHERE key=?1", [key], |r| {
            r.get(0)
        })
        .unwrap_or(0)
}

fn advance_blob_epoch(db: &Db, epoch: i64) -> Result<(), AppError> {
    let has_table: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='blob_meta'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if has_table == 0 {
        return Ok(());
    }
    db.conn()
        .execute(
            "UPDATE blob_meta SET value=?1 WHERE key='last_backup_epoch' AND value < ?1",
            [epoch],
        )
        .map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("推进 blob epoch 失败：{e}"),
            )
        })?;
    Ok(())
}

fn retryable(err: &AppError) -> bool {
    matches!(
        reason_of(err),
        Some("E_DR_BACKEND_UNAVAILABLE") | Some("E_DR_TIMEOUT")
    )
}

fn put_retry(
    backend: &dyn DrBackend,
    key: &str,
    bytes: &[u8],
    sleeper: &dyn Sleeper,
) -> Result<PutOutcome, AppError> {
    let sha = sha256_hex(bytes);
    let mut attempt = 0usize;
    loop {
        let mut cursor = Cursor::new(bytes);
        match backend.put_if_absent(key, &mut cursor, bytes.len() as u64, &sha) {
            // Created 与 ExistsSame 都视为成功（同 key 同 sha 幂等，不覆盖）。
            Ok(outcome) => return Ok(outcome),
            Err(err) if attempt < BACKOFF.len() && retryable(&err) => {
                sleeper.sleep(BACKOFF[attempt]);
                attempt += 1;
            }
            Err(err) => return Err(err),
        }
    }
}

fn get_bytes(backend: &dyn DrBackend, key: &str) -> Result<Option<Vec<u8>>, AppError> {
    let mut body = Vec::new();
    match backend.get(key, &mut body) {
        Ok(_) => Ok(Some(body)),
        Err(e) if reason_of(&e) == Some("E_DR_OBJECT_MISSING") => Ok(None),
        Err(e) => Err(e),
    }
}

fn previous_status(cfg: &DrConfig) -> DrStatus {
    status::read_status(&status::status_path(&cfg.data_dir))
        .unwrap_or_else(|_| DrStatus::new(&cfg.instance_id, "unknown"))
}

fn error_label(err: &AppError) -> String {
    format!(
        "{}:{}",
        err.code.as_str(),
        reason_of(err).unwrap_or("E_DR_UNKNOWN")
    )
}

/// 运行一次备份；失败时写 status（failed/at_risk）但不发布归档、不 prune、不动旧对象。
pub fn run_backup(
    cfg: &DrConfig,
    backend: &dyn DrBackend,
    master: &MasterKey,
    now: DateTime<Utc>,
    kind: RunKind,
    sleeper: &dyn Sleeper,
) -> Result<BackupOutcome, AppError> {
    cfg.validate()?;
    let (slot, date) = slot_for(now, kind);
    let result = run_inner(cfg, backend, master, now, kind, sleeper, &slot, date);
    if let Err(err) = &result {
        let mut st = previous_status(cfg);
        st.updated_at = now.to_rfc3339();
        st.last_run_at = Some(now.to_rfc3339());
        st.kind = Some(kind.as_str().into());
        st.slot = Some(slot.clone());
        st.backend = backend.name().into();
        st.consecutive_failures = st.consecutive_failures.saturating_add(1);
        st.rpo_state = "at_risk".into();
        st.last_error = Some(error_label(err));
        st.dr_key_fps = keys::recipients_fps(&cfg.recipients);
        st.master_key_fp = keys::master_key_fp(master);
        fill_observability(cfg, &mut st);
        st.cipher_verify_failed = st
            .last_error
            .as_deref()
            .map(|e| {
                e.contains("E_DR_VERIFY")
                    || e.contains("E_DR_HEADER")
                    || e.contains("E_DR_DECRYPT")
                    || e.contains("E_DR_TRUNCATED")
            })
            .unwrap_or(false);
        let _ = status::write_status(&status::status_path(&cfg.data_dir), &st);
        emit_alert(&st, now);
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn run_inner(
    cfg: &DrConfig,
    backend: &dyn DrBackend,
    master: &MasterKey,
    now: DateTime<Utc>,
    kind: RunKind,
    sleeper: &dyn Sleeper,
    slot: &str,
    date: chrono::NaiveDate,
) -> Result<BackupOutcome, AppError> {
    let started = Instant::now();
    std::fs::create_dir_all(&cfg.staging_dir).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_SPACE_LOW",
            format!("创建 staging 失败：{e}"),
        )
    })?;
    if let Some(avail) = available_bytes(&cfg.staging_dir) {
        if avail < cfg.min_free_bytes {
            return Err(dr_error(
                ErrorCode::Conflict,
                "E_DR_SPACE_LOW",
                format!(
                    "本地剩余空间 {avail}B 低于阈值 {}B，拒绝生成半成品",
                    cfg.min_free_bytes
                ),
            ));
        }
    }
    let archive_key = cfg.archive_key(kind.as_str(), slot, date);
    let sidecar_key = cfg.sidecar_key(kind.as_str(), slot, date);

    if let Some(_meta) = backend.head(&archive_key)? {
        // 存在即 skipped，不覆盖；daily 额外做密文层校验。
        if kind == RunKind::Daily {
            if let Some(bytes) = get_bytes(backend, &archive_key)? {
                archive::verify_envelope(&bytes, Some(&cfg.instance_id))?;
            }
        }
        let mut sidecar_present = backend.head(&sidecar_key)?.is_some();
        // 设计 §3.1 step2：归档已存在（skipped）时，若本地 sidecar 仍在则补传/校验。
        if !sidecar_present {
            let local = cfg.local_sidecar_path(kind.as_str(), slot);
            if let Ok(bytes) = std::fs::read(&local) {
                match put_retry(backend, &sidecar_key, &bytes, sleeper) {
                    Ok(_) => sidecar_present = true,
                    Err(err) => {
                        let _ = err;
                    }
                }
            }
        }
        let mut st = previous_status(cfg);
        st.updated_at = now.to_rfc3339();
        st.last_run_at = Some(now.to_rfc3339());
        st.last_ok_at = Some(now.to_rfc3339());
        st.kind = Some(kind.as_str().into());
        st.slot = Some(slot.to_string());
        st.backend = backend.name().into();
        st.rpo_state = "ok".into();
        st.archive = Some(archive_key.clone());
        st.dr_key_fps = keys::recipients_fps(&cfg.recipients);
        st.master_key_fp = keys::master_key_fp(master);
        st.consecutive_failures = 0;
        st.last_error = if sidecar_present {
            None
        } else {
            Some("E_DR_SIDECAR_MISSING".into())
        };
        if kind == RunKind::Daily {
            st.last_full_ok_at = Some(now.to_rfc3339());
        }
        fill_observability(cfg, &mut st);
        status::write_status(&status::status_path(&cfg.data_dir), &st)?;
        emit_alert(&st, now);
        return Ok(BackupOutcome {
            skipped: true,
            archive_key,
            archive_bytes: 0,
            archive_id: String::new(),
            dr_key_fps: st.dr_key_fps.clone(),
            blob_count: 0,
            blob_bytes: 0,
            blob_pending: false,
            status: st,
            prune: retention::PruneOutcome::default(),
        });
    }

    let db = Db::open(&cfg.db_path, master)?;
    let snapshot_dir = cfg.staging_dir.join("snapshots");
    std::fs::create_dir_all(&snapshot_dir).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_SPACE_LOW",
            format!("创建快照目录失败：{e}"),
        )
    })?;
    let snapshot = snapshot_dir.join(format!("crm-{kind}-{slot}.db", kind = kind.as_str()));
    let manifest = if snapshot.exists() {
        backup::verify_backup(&snapshot, master)?
    } else {
        backup::backup_to(&db, &snapshot)?
    };
    let db_enc = std::fs::read(&snapshot).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("读取快照失败：{e}"),
        )
    })?;
    let db_sha = sha256_hex(&db_enc);

    let snapshot_db = Db::open(&snapshot, master)?;
    // archive_id 必须由 (instance_id, kind, slot) 确定性派生：sidecar 先发布、归档上传失败后
    // 同 slot 重跑要得到同 key/同内容（ExistsSame），否则会永久 E_DR_IMMUTABLE。
    let archive_id = {
        let seed = format!("{}|{}|{}", cfg.instance_id, kind.as_str(), slot);
        format!("dr-{}", &sha256_hex(seed.as_bytes())[..24])
    };
    let (sidecar, sidecar_json) = archive::sidecar_from_snapshot(
        &snapshot_db,
        &cfg.instance_id,
        &archive_id,
        slot,
        kind.as_str(),
    )?;
    drop(snapshot_db);
    archive::write_sidecar(&cfg.local_sidecar_path(kind.as_str(), slot), &sidecar_json)?;

    let dr_key_fps = keys::recipients_fps(&cfg.recipients);
    let master_fp = keys::master_key_fp(master);
    let header = ArchiveHeader {
        archive_id: archive_id.clone(),
        instance_id: cfg.instance_id.clone(),
        slot: slot.to_string(),
        kind: kind.as_str().to_string(),
        created_at: now.to_rfc3339(),
        schema_version: manifest.schema_version,
        app_version: cfg.app_version.clone(),
        dr_key_fps: dr_key_fps.clone(),
        master_key_fp: master_fp.clone(),
        db_sha256: db_sha,
        db_bytes: db_enc.len() as u64,
        blob_manifest_sha256: sha256_hex(&sidecar_json),
        blob_epoch: sidecar.blob_epoch,
        blob_count: sidecar.blob_count,
        blob_bytes: sidecar.blob_bytes,
    };
    let escrow = archive::escrow_master_key(master, &cfg.recipients)?;
    let archive_bytes = archive::build_archive(
        &header,
        &manifest,
        &db_enc,
        &sidecar_json,
        &escrow,
        &cfg.recipients,
    )?;
    // 发布顺序：sidecar → DB 归档 → blob；同 key 同 sha 幂等。
    put_retry(backend, &sidecar_key, &sidecar_json, sleeper)?;
    put_retry(backend, &archive_key, &archive_bytes, sleeper)?;

    // blob 独立复制：只传 epoch > last_backup_epoch；缺文件/失败不推进 epoch。
    let last_epoch = blob_meta_value(&db, "last_backup_epoch");
    let blob_root = blob_root_for(&cfg.db_path);
    let mut pending_count = 0usize;
    let mut pending_bytes = 0u64;
    let mut oldest_pending = i64::MAX;
    for blob in sidecar.blobs.iter().filter(|b| b.epoch > last_epoch) {
        let local = blob_root.join(&blob.storage_key);
        let Ok(bytes) = std::fs::read(&local) else {
            pending_count += 1;
            pending_bytes = pending_bytes.saturating_add(blob.size.max(0) as u64);
            oldest_pending = oldest_pending.min(blob.epoch);
            continue;
        };
        let hash = blob.content_hash.to_lowercase();
        if hash.len() < 4 {
            pending_count += 1;
            pending_bytes = pending_bytes.saturating_add(bytes.len() as u64);
            continue;
        }
        let blob_key = format!(
            "{}blobs/{}/{}/{}",
            format!("{}/", cfg.instance_id),
            &hash[..2],
            &hash[2..4],
            hash
        );
        match put_retry(backend, &blob_key, &bytes, sleeper) {
            Ok(_) => {}
            Err(err) if reason_of(&err) == Some("E_DR_FORBIDDEN") => {
                pending_count += 1;
                pending_bytes = pending_bytes.saturating_add(bytes.len() as u64);
                oldest_pending = oldest_pending.min(blob.epoch);
                break;
            }
            Err(_) => {
                pending_count += 1;
                pending_bytes = pending_bytes.saturating_add(bytes.len() as u64);
                oldest_pending = oldest_pending.min(blob.epoch);
            }
        }
    }
    let blob_pending = pending_count > 0;
    if !blob_pending {
        advance_blob_epoch(&db, sidecar.blob_epoch)?;
    }
    let last_backup_epoch = if blob_pending {
        last_epoch
    } else {
        sidecar.blob_epoch
    };

    let mut prune_outcome = retention::PruneOutcome::default();
    // blob_pending 时禁止 prune：附件未全部异地复制前删除归档，可能使唯一引用丢失。
    // 状态保持 warn（E_DR_BLOB_PENDING），下轮 blob 补齐后再 prune。
    if cfg.prune_enabled && !blob_pending {
        prune_outcome = retention::prune(cfg, backend, now)?;
    }

    let mut st = previous_status(cfg);
    st.updated_at = now.to_rfc3339();
    st.last_run_at = Some(now.to_rfc3339());
    st.last_ok_at = Some(now.to_rfc3339());
    if kind == RunKind::Daily {
        st.last_full_ok_at = Some(now.to_rfc3339());
    }
    st.rpo_state = "ok".into();
    st.kind = Some(kind.as_str().into());
    st.slot = Some(slot.to_string());
    st.backend = backend.name().into();
    st.bytes = archive_bytes.len() as u64;
    st.duration_ms = started.elapsed().as_millis() as u64;
    st.dr_key_fps = dr_key_fps.clone();
    st.master_key_fp = master_fp;
    st.archive = Some(archive_key.clone());
    st.blob_epoch = sidecar.blob_epoch;
    st.last_backup_epoch = last_backup_epoch;
    st.blob_pending = blob_pending;
    st.blob_backlog_bytes = pending_bytes;
    st.oldest_blob_epoch = if oldest_pending == i64::MAX {
        0
    } else {
        oldest_pending
    };
    st.estimated_drain_secs = pending_bytes / DRAIN_BYTES_PER_SEC;
    st.consecutive_failures = 0;
    st.last_error = prune_outcome.warn.clone().or_else(|| {
        if blob_pending {
            Some("E_DR_BLOB_PENDING".into())
        } else {
            None
        }
    });
    fill_observability(cfg, &mut st);
    status::write_status(&status::status_path(&cfg.data_dir), &st)?;
    emit_alert(&st, now);
    eprintln!(
        "dr.run kind={} slot={} archive={} bytes={} blob_pending={} prune_deleted={}",
        kind.as_str(),
        slot,
        archive_key,
        archive_bytes.len(),
        blob_pending,
        prune_outcome.deleted_archives.len()
    );
    let _ = std::fs::remove_file(&snapshot);
    Ok(BackupOutcome {
        skipped: false,
        archive_key,
        archive_bytes: archive_bytes.len() as u64,
        archive_id,
        dr_key_fps,
        blob_count: pending_count as i64,
        blob_bytes: pending_bytes,
        blob_pending,
        status: st,
        prune: prune_outcome,
    })
}

/// 供 CLI/测试读取对象（不暴露给在线服务）。
pub fn list_archives(backend: &dyn DrBackend, prefix: &str) -> Result<Vec<ObjectMeta>, AppError> {
    let mut items = backend.list(prefix)?;
    items.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(items)
}

pub fn days_since(now: DateTime<Utc>, then: DateTime<Utc>) -> i64 {
    now.signed_duration_since(then).num_days()
}

pub fn date_of(now: DateTime<Utc>) -> chrono::NaiveDate {
    now.date_naive()
}

pub fn kind_of(now: DateTime<Utc>, kind: RunKind) -> (String, chrono::NaiveDate) {
    slot_for(now, kind)
}

pub fn slot_minutes(m: u32) -> ChronoDuration {
    ChronoDuration::minutes(m as i64)
}
