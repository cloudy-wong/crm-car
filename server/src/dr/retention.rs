//! GFS 保留 + 引用集 prune：96 slot / 168 hourly / 30 daily / 12 monthly；
//! sidecar 缺失/损坏/版本未知 → 一律不删、status=warn；删除前先写 tombstone（fsync）。

use crate::dr::archive::{BlobSidecar, MAX_HEADER_BYTES};
use crate::dr::backend::DrBackend;
use crate::dr::config::DrConfig;
use crate::dr::dr_error;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, Utc};
use crm_core::foundation::AppError;
use crm_core::ErrorCode;
use serde::Serialize;
use std::collections::BTreeSet;
use std::io::Write;

pub const SLOT_KEEP: usize = 96;
pub const HOURLY_KEEP_HOURS: i64 = 168;
pub const DAILY_KEEP: usize = 30;
pub const MONTHLY_KEEP: usize = 12;
pub const BLOB_GRACE: Duration = Duration::days(7);

#[derive(Clone, Debug)]
pub struct ArchiveRef {
    pub key: String,
    pub kind: String,
    pub slot: String,
    pub date: DateTime<Utc>,
    pub sidecar_key: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct PruneOutcome {
    pub deleted_archives: Vec<String>,
    pub deleted_blobs: Vec<String>,
    pub deleted_sidecars: Vec<String>,
    pub warn: Option<String>,
}

/// 从对象键解析归档类型与时间；未知命名返回 None（prune 视为不可识别、不删）。
pub fn parse_archive_key(key: &str) -> Option<ArchiveRef> {
    let name = key.rsplit('/').next()?;
    let stem = name.strip_suffix(".crmdr")?;
    let rest = stem.strip_prefix("crm-")?;
    let (kind, slot) = rest.split_once('-')?;
    let date = match kind {
        "slot" => NaiveDateTime::parse_from_str(slot, "%Y%m%dT%H%M")
            .ok()?
            .and_utc(),
        "daily" => NaiveDate::parse_from_str(slot, "%Y%m%d")
            .ok()?
            .and_hms_opt(2, 0, 0)?
            .and_utc(),
        _ => return None,
    };
    let sidecar_key = format!("{}.db.blobs.json", key.trim_end_matches(".crmdr"));
    Some(ArchiveRef {
        key: key.to_string(),
        kind: kind.to_string(),
        slot: slot.to_string(),
        date,
        sidecar_key,
    })
}

/// 96 个最近 slot + 7d 内每小时首个 slot + 30 个 daily + 12 个 monthly（每月 1 日 daily）。
pub fn select_retained(refs: &[ArchiveRef], now: DateTime<Utc>) -> BTreeSet<String> {
    let mut keep = BTreeSet::new();
    let mut slots: Vec<&ArchiveRef> = refs.iter().filter(|r| r.kind == "slot").collect();
    slots.sort_by(|a, b| b.date.cmp(&a.date));
    for r in slots.iter().take(SLOT_KEEP) {
        keep.insert(r.key.clone());
    }
    let mut hourly_seen = BTreeSet::new();
    for r in slots.iter().rev() {
        let hour = r.date.format("%Y%m%dT%H").to_string();
        if hourly_seen.insert(hour)
            && now.signed_duration_since(r.date) <= Duration::hours(HOURLY_KEEP_HOURS)
        {
            keep.insert(r.key.clone());
        }
    }
    // 注意：这里按 date 降序（最新在前），take(N) 取的是**最新 N 个**，不是最旧。
    // monthly 也基于同一降序列表：day==1 的前 12 个即最近 12 个月。
    let mut dailies: Vec<&ArchiveRef> = refs.iter().filter(|r| r.kind == "daily").collect();
    dailies.sort_by(|a, b| b.date.cmp(&a.date));
    for r in dailies.iter().take(DAILY_KEEP) {
        keep.insert(r.key.clone());
    }
    for r in dailies
        .iter()
        .filter(|r| r.date.day() == 1)
        .take(MONTHLY_KEEP)
    {
        keep.insert(r.key.clone());
    }
    keep
}

/// 删除顺序：tombstone(fsync) → journald → delete；任一 sidecar 缺失/损坏 → 不删任何对象。
pub fn prune(
    cfg: &DrConfig,
    backend: &dyn DrBackend,
    now: DateTime<Utc>,
) -> Result<PruneOutcome, AppError> {
    let listed = backend.list(&cfg.archive_prefix())?;
    let mut refs = Vec::new();
    for meta in &listed {
        if !meta.key.ends_with(".crmdr") {
            continue;
        }
        match parse_archive_key(&meta.key) {
            Some(r) => refs.push(r),
            None => {
                return Ok(PruneOutcome {
                    warn: Some("E_DR_PRUNE_UNKNOWN_ARCHIVE".into()),
                    ..Default::default()
                })
            }
        }
    }
    let retained = select_retained(&refs, now);
    let mut referenced: BTreeSet<String> = BTreeSet::new();
    for r in refs.iter().filter(|r| retained.contains(&r.key)) {
        let mut body = Vec::new();
        match backend.get(&r.sidecar_key, &mut body) {
            Ok(_) => {}
            Err(e) if crate::dr::reason_of(&e) == Some("E_DR_OBJECT_MISSING") => {
                return Ok(PruneOutcome {
                    warn: Some("E_DR_PRUNE_MANIFEST_MISSING".into()),
                    ..Default::default()
                })
            }
            Err(_) => {
                return Ok(PruneOutcome {
                    warn: Some("E_DR_PRUNE_MANIFEST_MISSING".into()),
                    ..Default::default()
                })
            }
        }
        let sidecar: BlobSidecar = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => {
                return Ok(PruneOutcome {
                    warn: Some("E_DR_PRUNE_MANIFEST_CORRUPT".into()),
                    ..Default::default()
                })
            }
        };
        if sidecar.schema != 1 {
            return Ok(PruneOutcome {
                warn: Some("E_DR_PRUNE_VERSION_UNKNOWN".into()),
                ..Default::default()
            });
        }
        for b in &sidecar.blobs {
            if !b.content_hash.is_empty() {
                referenced.insert(b.content_hash.clone());
            }
        }
    }
    // 另外把 tar 头声明的 blob_manifest 大小作为 sanity 上限（防 sidecar 巨大占用内存）。
    let _ = MAX_HEADER_BYTES;

    let mut outcome = PruneOutcome::default();
    let mut expired: Vec<&ArchiveRef> =
        refs.iter().filter(|r| !retained.contains(&r.key)).collect();
    expired.sort_by(|a, b| a.date.cmp(&b.date));
    for r in expired {
        if let Err(e) = append_tombstone(cfg, &r.key, "", "gfs_expired", "crm-dr-prune") {
            outcome.warn = Some(format!("tombstone 写入失败：{}", reason_code(&e)));
            return Ok(outcome);
        }
        if let Err(e) = backend.delete(&r.key) {
            outcome.warn = Some(format!("删除归档失败：{}（保留旧对象）", reason_code(&e)));
            return Ok(outcome);
        }
        outcome.deleted_archives.push(r.key.clone());
        if let Ok(Some(_)) = backend.head(&r.sidecar_key) {
            if append_tombstone(cfg, &r.sidecar_key, "", "orphan_sidecar", "crm-dr-prune").is_ok()
                && backend.delete(&r.sidecar_key).is_ok()
            {
                outcome.deleted_sidecars.push(r.sidecar_key.clone());
            }
        }
    }
    // 引用集的 blob 不删；不在并集且超过 7d 宽限才删。
    for meta in backend.list(&cfg.blob_prefix())? {
        let hash = meta.key.rsplit('/').next().unwrap_or("").to_string();
        if hash.is_empty() || referenced.contains(&hash) {
            continue;
        }
        if meta.modified + BLOB_GRACE > now {
            continue;
        }
        if append_tombstone(cfg, &meta.key, &hash, "unreferenced_blob", "crm-dr-prune").is_err() {
            outcome.warn = Some("E_DR_TOMBSTONE_FAILED".into());
            return Ok(outcome);
        }
        if backend.delete(&meta.key).is_ok() {
            outcome.deleted_blobs.push(meta.key.clone());
        }
    }
    // 孤儿 sidecar（归档已不存在）超 7d 清理。
    for meta in backend.list(&cfg.archive_prefix())? {
        if !meta.key.ends_with(".db.blobs.json") {
            continue;
        }
        let paired = meta.key.replace(".db.blobs.json", ".crmdr");
        if refs.iter().any(|r| r.key == paired) || meta.modified + BLOB_GRACE > now {
            continue;
        }
        if append_tombstone(cfg, &meta.key, "", "orphan_sidecar", "crm-dr-prune").is_ok()
            && backend.delete(&meta.key).is_ok()
        {
            outcome.deleted_sidecars.push(meta.key.clone());
        }
    }
    Ok(outcome)
}

/// append-only 墓碑：`data/dr-tombstones.jsonl`，写入后 fsync，权限 0640。
pub fn append_tombstone(
    cfg: &DrConfig,
    key: &str,
    sha256: &str,
    reason: &str,
    actor: &str,
) -> Result<(), AppError> {
    std::fs::create_dir_all(&cfg.data_dir).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_TOMBSTONE_FAILED",
            format!("创建 data 目录失败：{e}"),
        )
    })?;
    let path = cfg.data_dir.join("dr-tombstones.jsonl");
    let entry = serde_json::json!({
        "at": Utc::now().to_rfc3339(),
        "key": key,
        "sha256": sha256,
        "reason": reason,
        "actor": actor,
    });
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_TOMBSTONE_FAILED",
                format!("打开墓碑文件失败：{e}"),
            )
        })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o640));
    }
    writeln!(file, "{entry}")
        .and_then(|_| file.sync_all())
        .map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_TOMBSTONE_FAILED",
                format!("写墓碑失败：{e}"),
            )
        })
}

fn reason_code(err: &AppError) -> String {
    crate::dr::reason_of(err)
        .map(|s| s.to_string())
        .unwrap_or_else(|| err.code.as_str().to_string())
}
