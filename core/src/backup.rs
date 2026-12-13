//! 备份/恢复（M12）：`VACUUM INTO` 生成同密钥加密副本；清单校验行数与最新审计序号。
//!
//! 依赖 SQLCipher：`VACUUM INTO` 目标文件沿用源库密钥设置，仍为页级加密。
//! 恢复演练：`restore_to_path` 把备份复制到新路径，用同一主密钥打开并复核清单。

use crate::foundation::{AppError, Result};
use crate::store::Db;
use chrono::{DateTime, Timelike, Utc};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// 备份清单：恢复后逐项比对，任一差异即失败并保留原库。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupManifest {
    pub schema_version: i64,
    /// 业务/支撑表 → 行数（按表名排序，便于稳定比较）。
    pub tables: BTreeMap<String, i64>,
    /// change_log 最大 seq（同步游标）。
    pub change_log_seq: i64,
    /// audit_log 最大 rowid（只追加表的单调序号）。
    pub audit_seq: i64,
    /// audit_log 最新记录时间（空库为 None）。
    pub audit_latest_at: Option<String>,
}

/// 读取当前库的清单。表清单来自 sqlite_master，新增表无需改代码。
pub fn manifest(conn: &Connection) -> Result<BackupManifest> {
    let schema_version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )?;
    let names: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut tables = BTreeMap::new();
    for name in names {
        let count: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM \"{}\"", name.replace('"', "\"\"")),
            [],
            |r| r.get(0),
        )?;
        tables.insert(name, count);
    }
    let change_log_seq: i64 =
        conn.query_row("SELECT COALESCE(MAX(seq),0) FROM change_log", [], |r| {
            r.get(0)
        })?;
    let audit_seq: i64 =
        conn.query_row("SELECT COALESCE(MAX(rowid),0) FROM audit_log", [], |r| {
            r.get(0)
        })?;
    let audit_latest_at: Option<String> =
        conn.query_row("SELECT MAX(at) FROM audit_log", [], |r| r.get(0))?;
    Ok(BackupManifest {
        schema_version,
        tables,
        change_log_seq,
        audit_seq,
        audit_latest_at,
    })
}

fn validate_target(dest: &Path) -> Result<()> {
    if dest.exists() {
        return Err(AppError::validation(format!(
            "备份目标已存在，拒绝覆盖：{}",
            dest.display()
        )));
    }
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AppError::internal(format!("创建备份目录失败：{e}")))?;
        }
    }
    Ok(())
}

/// 生成加密备份并复核：源库清单与备份清单必须完全一致。
pub fn backup_to(db: &Db, dest: &Path) -> Result<BackupManifest> {
    validate_target(dest)?;
    db.conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    let escaped = dest.to_string_lossy().replace('\'', "''");
    db.conn()
        .execute_batch(&format!("VACUUM INTO '{}';", escaped))?;
    let source = manifest(db.conn())?;
    let copy = Db::open(dest, db.key())?;
    let copied = manifest(copy.conn())?;
    if source != copied {
        return Err(AppError::internal(
            "备份校验失败：行数/审计序号与源库不一致",
        ));
    }
    Ok(copied)
}

/// 只读校验一个备份文件（用主密钥打开并读清单）。
pub fn verify_backup(path: &Path, key: &crate::crypto::MasterKey) -> Result<BackupManifest> {
    if !path.exists() {
        return Err(AppError::not_found(format!(
            "备份文件不存在：{}",
            path.display()
        )));
    }
    let db = Db::open(path, key)?;
    manifest(db.conn())
}

/// 恢复演练：复制备份到新路径 → 用同一主密钥打开 → 复核清单。
/// 调用方负责确认目标路径不是正在使用的库（本函数不覆盖已存在的目标）。
pub fn restore_to_path(
    backup: &Path,
    dest: &Path,
    key: &crate::crypto::MasterKey,
) -> Result<BackupManifest> {
    if !backup.exists() {
        return Err(AppError::not_found(format!(
            "备份文件不存在：{}",
            backup.display()
        )));
    }
    if dest.exists() {
        return Err(AppError::validation(format!(
            "恢复目标已存在，拒绝覆盖：{}",
            dest.display()
        )));
    }
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AppError::internal(format!("创建恢复目录失败：{e}")))?;
        }
    }
    std::fs::copy(backup, dest).map_err(|e| AppError::internal(format!("复制备份失败：{e}")))?;
    let expected = verify_backup(backup, key)?;
    let restored = Db::open(dest, key)?;
    let actual = manifest(restored.conn())?;
    if actual != expected {
        return Err(AppError::internal(
            "恢复校验失败：行数/审计序号与备份清单不一致",
        ));
    }
    Ok(actual)
}

/// 定时备份结果：`kind` 为 `daily`（每日全量）、`hourly`（每小时快照）或 `slot`（自定义分钟槽快照）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScheduledBackup {
    pub kind: String,
    pub path: String,
    pub manifest: BackupManifest,
    /// 同一小时重复触发时返回 true，不再生成第二个文件。
    pub skipped: bool,
    /// 本次按保留策略删除的旧备份。
    pub pruned: Vec<String>,
}

/// 默认每小时备份（兼容旧调用）。
pub fn scheduled_tick(
    db: &Db,
    root: &Path,
    now: DateTime<Utc>,
    daily_keep: usize,
    hourly_keep: usize,
) -> Result<ScheduledBackup> {
    scheduled_slot_tick(db, root, now, daily_keep, hourly_keep, 60)
}

/// 备份调度的一步（cron/systemd timer 每个 slot 调用一次）：
/// - 当日还没有 `daily/crm-YYYYMMDD.db` 时，先做**每日全量**；
/// - 否则为当前 slot 生成 `hourly/`（60 分钟）或 `slots/`（15 分钟等）快照；
/// - 同一小时重复执行会校验已有文件并跳过（幂等）；
/// - 只清理本函数命名规则下的文件，保留最近 `daily_keep` / `slots_keep` 份。
///
/// 时间一律用 UTC 命名，避免时区/夏令时歧义。`slot_minutes` 必须是 60 的约数（1–60）。
/// 快照是**全量副本**，不是页级增量；RPO 由调度频率决定（15 分钟槽正常时 ≤15min）。
pub fn scheduled_slot_tick(
    db: &Db,
    root: &Path,
    now: DateTime<Utc>,
    daily_keep: usize,
    slots_keep: usize,
    slot_minutes: u32,
) -> Result<ScheduledBackup> {
    if daily_keep == 0 || slots_keep == 0 {
        return Err(AppError::validation("保留份数必须 ≥1"));
    }
    if slot_minutes == 0 || slot_minutes > 60 || 60 % slot_minutes != 0 {
        return Err(AppError::validation("slot_minutes 必须是 1–60 且整除 60"));
    }
    let daily_dir = root.join("daily");
    let (slot_dir, slot_name) = if slot_minutes == 60 {
        (root.join("hourly"), now.format("%Y%m%dT%H").to_string())
    } else {
        let minute = (now.minute() / slot_minutes) * slot_minutes;
        (
            root.join("slots"),
            format!("{}{:02}", now.format("%Y%m%dT%H"), minute),
        )
    };
    std::fs::create_dir_all(&daily_dir)
        .map_err(|e| AppError::internal(format!("创建每日备份目录失败：{e}")))?;
    std::fs::create_dir_all(&slot_dir)
        .map_err(|e| AppError::internal(format!("创建 slot 备份目录失败：{e}")))?;

    let daily = daily_dir.join(format!("crm-{}.db", now.format("%Y%m%d")));
    let slot = slot_dir.join(format!("crm-{slot_name}.db"));

    if !daily.exists() {
        let manifest = backup_to(db, &daily)?;
        let pruned = prune_backup_dir(&daily_dir, daily_keep, &daily)?;
        return Ok(ScheduledBackup {
            kind: "daily".into(),
            path: daily.display().to_string(),
            manifest,
            skipped: false,
            pruned,
        });
    }

    if slot.exists() {
        let manifest = verify_backup(&slot, db.key())?;
        return Ok(ScheduledBackup {
            kind: if slot_minutes == 60 { "hourly" } else { "slot" }.into(),
            path: slot.display().to_string(),
            manifest,
            skipped: true,
            pruned: vec![],
        });
    }

    let manifest = backup_to(db, &slot)?;
    let pruned = prune_backup_dir(&slot_dir, slots_keep, &slot)?;
    Ok(ScheduledBackup {
        kind: if slot_minutes == 60 { "hourly" } else { "slot" }.into(),
        path: slot.display().to_string(),
        manifest,
        skipped: false,
        pruned,
    })
}

fn prune_backup_dir(dir: &Path, keep: usize, current: &Path) -> Result<Vec<String>> {
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in
        std::fs::read_dir(dir).map_err(|e| AppError::internal(format!("读取备份目录失败：{e}")))?
    {
        let entry = entry.map_err(|e| AppError::internal(format!("读取备份目录项失败：{e}")))?;
        let path = entry.path();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if path.is_file() && name.starts_with("crm-") && name.ends_with(".db") {
            files.push(path);
        }
    }
    files.sort();
    let mut pruned = Vec::new();
    while files.len() > keep {
        let old = files.remove(0);
        if old == current {
            continue;
        }
        std::fs::remove_file(&old)
            .map_err(|e| AppError::internal(format!("删除旧备份失败（{}）：{e}", old.display())))?;
        pruned.push(old.display().to_string());
    }
    Ok(pruned)
}
