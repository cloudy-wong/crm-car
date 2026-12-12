//! 备份/恢复（M12）：`VACUUM INTO` 生成同密钥加密副本；清单校验行数与最新审计序号。
//!
//! 依赖 SQLCipher：`VACUUM INTO` 目标文件沿用源库密钥设置，仍为页级加密。
//! 恢复演练：`restore_to_path` 把备份复制到新路径，用同一主密钥打开并复核清单。

use crate::foundation::{AppError, Result};
use crate::store::Db;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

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
        let count: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM \"{}\"", name.replace('"', "\"\"")), [], |r| r.get(0))?;
        tables.insert(name, count);
    }
    let change_log_seq: i64 = conn.query_row("SELECT COALESCE(MAX(seq),0) FROM change_log", [], |r| r.get(0))?;
    let audit_seq: i64 = conn.query_row("SELECT COALESCE(MAX(rowid),0) FROM audit_log", [], |r| r.get(0))?;
    let audit_latest_at: Option<String> = conn.query_row("SELECT MAX(at) FROM audit_log", [], |r| r.get(0))?;
    Ok(BackupManifest { schema_version, tables, change_log_seq, audit_seq, audit_latest_at })
}

fn validate_target(dest: &Path) -> Result<()> {
    if dest.exists() {
        return Err(AppError::validation(format!("备份目标已存在，拒绝覆盖：{}", dest.display())));
    }
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| AppError::internal(format!("创建备份目录失败：{e}")))?;
        }
    }
    Ok(())
}

/// 生成加密备份并复核：源库清单与备份清单必须完全一致。
pub fn backup_to(db: &Db, dest: &Path) -> Result<BackupManifest> {
    validate_target(dest)?;
    db.conn().execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    let escaped = dest.to_string_lossy().replace('\'', "''");
    db.conn().execute_batch(&format!("VACUUM INTO '{}';", escaped))?;
    let source = manifest(db.conn())?;
    let copy = Db::open(dest, db.key())?;
    let copied = manifest(copy.conn())?;
    if source != copied {
        return Err(AppError::internal("备份校验失败：行数/审计序号与源库不一致"));
    }
    Ok(copied)
}

/// 只读校验一个备份文件（用主密钥打开并读清单）。
pub fn verify_backup(path: &Path, key: &crate::crypto::MasterKey) -> Result<BackupManifest> {
    if !path.exists() {
        return Err(AppError::not_found(format!("备份文件不存在：{}", path.display())));
    }
    let db = Db::open(path, key)?;
    manifest(db.conn())
}

/// 恢复演练：复制备份到新路径 → 用同一主密钥打开 → 复核清单。
/// 调用方负责确认目标路径不是正在使用的库（本函数不覆盖已存在的目标）。
pub fn restore_to_path(backup: &Path, dest: &Path, key: &crate::crypto::MasterKey) -> Result<BackupManifest> {
    if !backup.exists() {
        return Err(AppError::not_found(format!("备份文件不存在：{}", backup.display())));
    }
    if dest.exists() {
        return Err(AppError::validation(format!("恢复目标已存在，拒绝覆盖：{}", dest.display())));
    }
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| AppError::internal(format!("创建恢复目录失败：{e}")))?;
        }
    }
    std::fs::copy(backup, dest).map_err(|e| AppError::internal(format!("复制备份失败：{e}")))?;
    let expected = verify_backup(backup, key)?;
    let restored = Db::open(dest, key)?;
    let actual = manifest(restored.conn())?;
    if actual != expected {
        return Err(AppError::internal("恢复校验失败：行数/审计序号与备份清单不一致"));
    }
    Ok(actual)
}
