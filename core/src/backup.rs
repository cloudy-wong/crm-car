//! 备份/恢复（M12）：`VACUUM INTO` 生成同密钥加密副本；清单校验行数与最新审计序号。
//!
//! 依赖 SQLCipher：`VACUUM INTO` 目标文件沿用源库密钥设置，仍为页级加密。
//! 恢复演练：`restore_to_path` 把备份复制到新路径，用同一主密钥打开并复核清单。

use crate::foundation::{AppError, Result};
use crate::store::Db;
use chrono::{DateTime, Timelike, Utc};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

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
    /// S9.B4：快照对应的 blob epoch（旧清单缺省 0）。
    #[serde(default)]
    pub blob_epoch: i64,
    /// 快照时的 live blob 数量（B2 未上线为 0）。
    #[serde(default)]
    pub blob_count: i64,
    /// 快照时的 live blob 总字节。
    #[serde(default)]
    pub blob_bytes: u64,
    /// `blob_manifest`（sidecar）的 sha256；旧清单为空。
    #[serde(default)]
    pub blob_manifest_hash: String,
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
        blob_epoch: 0,
        blob_count: 0,
        blob_bytes: 0,
        blob_manifest_hash: String::new(),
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

// ---------------------------------------------------------------------------
// S8.4-D：WAL 页级增量（base + WAL 后缀段）
//
// 设计：`docs/S8.4-D-页级增量设计.md`。关键点：
//   * base 必须是**原始主库文件 + 当时的 WAL**，不能用 `VACUUM INTO`（页布局会变）；
//   * 之后只复制 WAL 的后缀字节，恢复时把 base 主库与拼接后的 WAL 交给 SQLite 重放；
//   * checkpoint/salt 变化/跨日/段数上限时重建 base，旧链保留，不假装旧段可接新库。
// ---------------------------------------------------------------------------

const INCREMENTAL_VERSION: u32 = 1;
const INCREMENTAL_DIR: &str = "incremental";
const CURRENT_FILE: &str = "current";
const CHAIN_FILE: &str = "chain.json";
const BASE_DB_FILE: &str = "base.db";
const BASE_WAL_FILE: &str = "base.wal";
const CHAIN_PREFIX: &str = "chain-";

/// 单个 WAL 增量段。`offset` 是它在源 WAL 中的起始字节。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IncrementMeta {
    pub slot: String,
    pub at: String,
    pub file: String,
    pub offset: u64,
    pub bytes: u64,
    pub sha256: String,
    pub manifest: BackupManifest,
}

/// 一条 base + WAL 段链。元数据只含 salt/偏移/清单，不含业务明文或源库绝对路径。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IncrementalChain {
    pub version: u32,
    pub chain_id: String,
    pub created_at: String,
    /// UTC 日期（YYYYMMDD）；跨日强制重建 base。
    pub base_date: String,
    pub base_manifest: BackupManifest,
    pub page_size: u32,
    pub salt1: u32,
    pub salt2: u32,
    pub base_bytes: u64,
    pub base_wal_len: u64,
    pub last_offset: u64,
    pub last_slot: String,
    /// base 时刻主库文件的 SHA-256；用于识别“WAL 为空但主库已被外部 checkpoint 改写”。
    pub last_main_sha256: String,
    pub base_sha256: String,
    pub base_wal_sha256: String,
    pub increments: Vec<IncrementMeta>,
}

impl IncrementalChain {
    pub fn tip_manifest(&self) -> &BackupManifest {
        self.increments
            .last()
            .map(|i| &i.manifest)
            .unwrap_or(&self.base_manifest)
    }
}

/// 一次增量 tick 的结果。`kind` 只取 `base` / `increment`；base 明确表示重建了全量基座。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IncrementalTick {
    pub kind: String,
    pub chain: String,
    pub chain_dir: String,
    pub path: String,
    pub manifest: BackupManifest,
    pub skipped: bool,
    pub bytes: u64,
    pub reason: Option<String>,
    pub pruned: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WalInfo {
    page_size: u32,
    salt1: u32,
    salt2: u32,
}

fn wal_path(db: &Path) -> PathBuf {
    PathBuf::from(format!("{}-wal", db.display()))
}

fn chain_dir(root: &Path) -> PathBuf {
    root.join(INCREMENTAL_DIR)
}

fn read_wal(db: &Path) -> Result<Vec<u8>> {
    let path = wal_path(db);
    match fs::read(&path) {
        Ok(bytes) => Ok(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(AppError::internal(format!(
            "读取 WAL 失败（{}）：{e}",
            path.display()
        ))),
    }
}

fn parse_wal_info(wal: &[u8]) -> Result<Option<WalInfo>> {
    if wal.is_empty() {
        return Ok(None);
    }
    if wal.len() < 32 {
        return Err(AppError::internal("WAL 头不完整，拒绝生成增量"));
    }
    let magic = u32::from_be_bytes([wal[0], wal[1], wal[2], wal[3]]);
    if magic != 0x377f_0682 && magic != 0x377f_0683 {
        return Err(AppError::internal("WAL magic 不匹配，拒绝生成增量"));
    }
    let page_size = u32::from_be_bytes([wal[8], wal[9], wal[10], wal[11]]);
    if page_size < 512 || page_size > 65_536 || !page_size.is_power_of_two() {
        return Err(AppError::internal(format!("WAL 页大小异常：{page_size}")));
    }
    let frame_size = 24 + page_size as usize;
    if (wal.len() - 32) % frame_size != 0 {
        return Err(AppError::internal(format!(
            "WAL 尾帧不完整（len={}，frame={frame_size}）",
            wal.len()
        )));
    }
    let salt1 = u32::from_be_bytes([wal[16], wal[17], wal[18], wal[19]]);
    let salt2 = u32::from_be_bytes([wal[20], wal[21], wal[22], wal[23]]);
    Ok(Some(WalInfo {
        page_size,
        salt1,
        salt2,
    }))
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn sha256_file(path: &Path) -> Result<String> {
    let file = fs::File::open(path)
        .map_err(|e| AppError::internal(format!("读取文件失败（{}）：{e}", path.display())))?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 1024 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| AppError::internal(format!("读取文件失败（{}）：{e}", path.display())))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            AppError::internal(format!("创建目录失败（{}）：{e}", parent.display()))
        })?;
    }
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::internal("备份文件名非法"))?;
    let tmp = path.with_file_name(format!(".{name}.tmp-{}", std::process::id()));
    fs::write(&tmp, bytes)
        .map_err(|e| AppError::internal(format!("写临时文件失败（{}）：{e}", tmp.display())))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        AppError::internal(format!("原子替换失败（{}）：{e}", path.display()))
    })?;
    Ok(())
}

fn copy_atomic(src: &Path, dest: &Path) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            AppError::internal(format!("创建目录失败（{}）：{e}", parent.display()))
        })?;
    }
    let name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::internal("备份文件名非法"))?;
    let tmp = dest.with_file_name(format!(".{name}.tmp-{}", std::process::id()));
    fs::copy(src, &tmp).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        AppError::internal(format!(
            "复制文件失败（{} → {}）：{e}",
            src.display(),
            tmp.display()
        ))
    })?;
    fs::rename(&tmp, dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        AppError::internal(format!("原子替换失败（{}）：{e}", dest.display()))
    })?;
    Ok(())
}

fn copy_and_hash(src: &Path, dest: &Path) -> Result<String> {
    use std::io::{BufWriter, Write};
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            AppError::internal(format!("创建目录失败（{}）：{e}", parent.display()))
        })?;
    }
    let name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::internal("备份文件名非法"))?;
    let tmp = dest.with_file_name(format!(".{name}.tmp-{}", std::process::id()));
    let file = fs::File::open(src)
        .map_err(|e| AppError::internal(format!("读取 base 失败（{}）：{e}", src.display())))?;
    let mut reader = BufReader::new(file);
    let mut writer = BufWriter::new(fs::File::create(&tmp).map_err(|e| {
        AppError::internal(format!("创建临时 base 失败（{}）：{e}", tmp.display()))
    })?);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 1024 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| AppError::internal(format!("复制 base 读取失败：{e}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        writer
            .write_all(&buf[..n])
            .map_err(|e| AppError::internal(format!("复制 base 写入失败：{e}")))?;
    }
    writer
        .flush()
        .map_err(|e| AppError::internal(format!("刷新 base 失败：{e}")))?;
    drop(writer);
    fs::rename(&tmp, dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        AppError::internal(format!("原子替换失败（{}）：{e}", dest.display()))
    })?;
    Ok(hex::encode(hasher.finalize()))
}

fn read_chain(dir: &Path) -> Result<IncrementalChain> {
    let path = dir.join(CHAIN_FILE);
    let raw = fs::read(&path)
        .map_err(|e| AppError::internal(format!("读取链元数据失败（{}）：{e}", path.display())))?;
    let chain: IncrementalChain = serde_json::from_slice(&raw)
        .map_err(|e| AppError::internal(format!("链元数据损坏（{}）：{e}", path.display())))?;
    if chain.version != INCREMENTAL_VERSION {
        return Err(AppError::internal(format!(
            "不支持的增量链版本：{}",
            chain.version
        )));
    }
    Ok(chain)
}

fn write_chain(dir: &Path, chain: &IncrementalChain) -> Result<()> {
    let raw = serde_json::to_vec_pretty(chain)
        .map_err(|e| AppError::internal(format!("序列化链元数据失败：{e}")))?;
    write_atomic(&dir.join(CHAIN_FILE), &raw)
}

fn load_current(root: &Path) -> Option<PathBuf> {
    let pointer = chain_dir(root).join(CURRENT_FILE);
    let name = fs::read_to_string(pointer).ok()?;
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') || name == ".." {
        return None;
    }
    let dir = chain_dir(root).join(name);
    if dir.is_dir() {
        Some(dir)
    } else {
        None
    }
}

fn set_current(root: &Path, dir: &Path) -> Result<()> {
    let name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::internal("增量链目录名非法"))?;
    write_atomic(
        &chain_dir(root).join(CURRENT_FILE),
        format!("{name}\n").as_bytes(),
    )
}

fn new_chain_dir(root: &Path, now: DateTime<Utc>) -> Result<PathBuf> {
    let parent = chain_dir(root);
    fs::create_dir_all(&parent)
        .map_err(|e| AppError::internal(format!("创建增量目录失败：{e}")))?;
    let stamp = now.format("%Y%m%dT%H%M%SZ").to_string();
    for n in 1..10_000u32 {
        let dir = parent.join(format!("{CHAIN_PREFIX}{stamp}-{n}"));
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(AppError::internal(format!(
                    "创建增量链目录失败（{}）：{e}",
                    dir.display()
                )))
            }
        }
    }
    Err(AppError::internal("增量链目录命名冲突过多"))
}

fn prune_chains(root: &Path, keep: usize, current: &Path) -> Result<Vec<String>> {
    if keep == 0 {
        return Err(AppError::validation("增量链保留数必须 ≥1"));
    }
    let parent = chain_dir(root);
    let mut dirs: Vec<PathBuf> = Vec::new();
    for entry in
        fs::read_dir(&parent).map_err(|e| AppError::internal(format!("读取增量目录失败：{e}")))?
    {
        let entry = entry.map_err(|e| AppError::internal(format!("读取增量目录项失败：{e}")))?;
        let path = entry.path();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if path.is_dir() && name.starts_with(CHAIN_PREFIX) {
            dirs.push(path);
        }
    }
    dirs.sort();
    let mut pruned = Vec::new();
    while dirs.len() > keep {
        let old = dirs.remove(0);
        if old == current {
            continue;
        }
        fs::remove_dir_all(&old).map_err(|e| {
            AppError::internal(format!("删除旧增量链失败（{}）：{e}", old.display()))
        })?;
        pruned.push(old.display().to_string());
    }
    Ok(pruned)
}

fn slot_name(now: DateTime<Utc>, slot_minutes: u32) -> String {
    let minute = (now.minute() / slot_minutes) * slot_minutes;
    format!("{}{:02}", now.format("%Y%m%dT%H"), minute)
}

fn validate_incremental_args(
    chains_keep: usize,
    slots_keep: usize,
    slot_minutes: u32,
) -> Result<()> {
    if chains_keep == 0 {
        return Err(AppError::validation("增量链保留数必须 ≥1"));
    }
    if slots_keep == 0 {
        return Err(AppError::validation("增量段保留数必须 ≥1"));
    }
    if slot_minutes == 0 || slot_minutes > 60 || 60 % slot_minutes != 0 {
        return Err(AppError::validation("slot_minutes 必须是 1–60 且整除 60"));
    }
    Ok(())
}

fn base_reason(
    chain: &IncrementalChain,
    info: Option<WalInfo>,
    wal_len: u64,
    now: DateTime<Utc>,
    slots_keep: usize,
    slot: &str,
) -> Option<String> {
    if chain.base_date != now.format("%Y%m%d").to_string() {
        return Some("daily_rollover".into());
    }
    if chain.increments.len() >= slots_keep {
        return Some("slots_limit".into());
    }
    if slot < chain.last_slot.as_str() {
        return Some("clock_rollback".into());
    }
    match info {
        None => {
            if chain.last_offset > 0 {
                Some("wal_reset".into())
            } else {
                None
            }
        }
        Some(info) => {
            if info.page_size != chain.page_size && chain.page_size != 0 {
                return Some("page_size_changed".into());
            }
            if chain.salt1 != 0 && (info.salt1 != chain.salt1 || info.salt2 != chain.salt2) {
                return Some("salt_changed".into());
            }
            if wal_len < chain.last_offset {
                return Some("wal_rewound".into());
            }
            None
        }
    }
}

fn verify_segment(dir: &Path, meta: &IncrementMeta) -> Result<()> {
    let path = dir.join(&meta.file);
    let raw = fs::read(&path)
        .map_err(|e| AppError::not_found(format!("增量段缺失（{}）：{e}", path.display())))?;
    if raw.len() as u64 != meta.bytes {
        return Err(AppError::internal(format!(
            "增量段长度不符（{}）：期望 {}，实际 {}",
            path.display(),
            meta.bytes,
            raw.len()
        )));
    }
    if sha256_bytes(&raw) != meta.sha256 {
        return Err(AppError::internal(format!(
            "增量段 SHA-256 校验失败：{}",
            path.display()
        )));
    }
    Ok(())
}

/// 读取链元数据（供诊断/测试）。
pub fn load_incremental_chain(dir: &Path) -> Result<IncrementalChain> {
    read_chain(dir)
}

/// 生成一个 15 分钟 slot 的页级增量。base 只在链失效时创建，且结果里明确标记 `kind=base`。
pub fn incremental_slot_tick(
    db: &Db,
    root: &Path,
    now: DateTime<Utc>,
    chains_keep: usize,
    slots_keep: usize,
    slot_minutes: u32,
) -> Result<IncrementalTick> {
    validate_incremental_args(chains_keep, slots_keep, slot_minutes)?;
    let source = db
        .path()
        .ok_or_else(|| AppError::validation("内存库不能做页级增量备份"))?
        .to_path_buf();
    fs::create_dir_all(chain_dir(root))
        .map_err(|e| AppError::internal(format!("创建增量目录失败：{e}")))?;
    db.conn()
        .busy_timeout(Duration::from_secs(5))
        .map_err(|e| AppError::internal(format!("设置 busy_timeout 失败：{e}")))?;
    // 本连接不自动 checkpoint；否则复制完 WAL 后可能马上被重置。
    db.conn()
        .execute_batch("PRAGMA wal_autocheckpoint=0; BEGIN IMMEDIATE;")
        .map_err(|e| AppError::internal(format!("获取备份写锁失败：{e}")))?;
    let result = (|| -> Result<IncrementalTick> {
        let slot = slot_name(now, slot_minutes);
        let wal = read_wal(&source)?;
        let info = parse_wal_info(&wal)?;
        let wal_len = wal.len() as u64;
        let current = load_current(root);
        let loaded = current
            .as_deref()
            .and_then(|dir| read_chain(dir).ok().map(|chain| (dir.to_path_buf(), chain)));
        let mut forced_reason: Option<String> = None;
        if let Some((dir, chain)) = loaded.as_ref() {
            if chain.last_slot == slot {
                let (kind, path, bytes) = if let Some(last) = chain.increments.last() {
                    if last.slot == slot {
                        verify_segment(dir, last)?;
                        ("increment", dir.join(&last.file), last.bytes)
                    } else {
                        ("base", dir.to_path_buf(), chain.base_bytes)
                    }
                } else {
                    ("base", dir.to_path_buf(), chain.base_bytes)
                };
                return Ok(IncrementalTick {
                    kind: kind.into(),
                    chain: chain.chain_id.clone(),
                    chain_dir: dir.display().to_string(),
                    path: path.display().to_string(),
                    manifest: chain.tip_manifest().clone(),
                    skipped: true,
                    bytes,
                    reason: Some("same_slot".into()),
                    pruned: vec![],
                });
            }
            let mut reason = base_reason(chain, info, wal_len, now, slots_keep, &slot);
            if reason.is_none() && wal.is_empty() && chain.last_offset == 0 {
                // base 的 WAL 为空时，外部进程可能已经写入并 checkpoint 回主库；
                // 此时 WAL 仍为 0，只有主库 hash 变化能证明旧 base 已过期。
                if sha256_file(&source)? != chain.last_main_sha256 {
                    reason = Some("main_changed_without_wal".into());
                }
            }
            if reason.is_none() {
                let offset = chain.last_offset;
                let suffix = wal
                    .get(offset as usize..)
                    .ok_or_else(|| AppError::internal("WAL 偏移越界"))?;
                let file = format!("inc-{slot}.wal");
                write_atomic(&dir.join(&file), suffix)?;
                let manifest_now = manifest(db.conn())?;
                let meta = IncrementMeta {
                    slot: slot.clone(),
                    at: now.to_rfc3339(),
                    file: file.clone(),
                    offset,
                    bytes: suffix.len() as u64,
                    sha256: sha256_bytes(suffix),
                    manifest: manifest_now.clone(),
                };
                let mut chain = chain.clone();
                if let Some(info) = info {
                    chain.page_size = info.page_size;
                    chain.salt1 = info.salt1;
                    chain.salt2 = info.salt2;
                }
                chain.last_offset = wal_len;
                chain.last_slot = slot;
                chain.increments.push(meta);
                write_chain(dir, &chain)?;
                return Ok(IncrementalTick {
                    kind: "increment".into(),
                    chain: chain.chain_id.clone(),
                    chain_dir: dir.display().to_string(),
                    path: dir.join(&file).display().to_string(),
                    manifest: manifest_now,
                    skipped: false,
                    bytes: suffix.len() as u64,
                    reason: None,
                    pruned: vec![],
                });
            }
            forced_reason = reason;
        }

        // 重建 base：复制原始主库 + 当前 WAL；旧链不动。
        let reason = forced_reason.unwrap_or_else(|| {
            if current.is_some() {
                "chain_invalid".into()
            } else {
                "no_chain".into()
            }
        });
        let dir = new_chain_dir(root, now)?;
        let base_db = dir.join(BASE_DB_FILE);
        let base_wal = dir.join(BASE_WAL_FILE);
        // 先读清单（缓存还热），再复制大文件；两者都在同一写锁内，状态一致。
        let manifest_now = manifest(db.conn())?;
        let base_sha256 = copy_and_hash(&source, &base_db)?;
        write_atomic(&base_wal, &wal)?;
        let base_bytes = fs::metadata(&base_db)
            .map_err(|e| AppError::internal(format!("读取 base 大小失败：{e}")))?
            .len();
        let chain = IncrementalChain {
            version: INCREMENTAL_VERSION,
            chain_id: dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string(),
            created_at: now.to_rfc3339(),
            base_date: now.format("%Y%m%d").to_string(),
            base_manifest: manifest_now.clone(),
            page_size: info.map(|i| i.page_size).unwrap_or(0),
            salt1: info.map(|i| i.salt1).unwrap_or(0),
            salt2: info.map(|i| i.salt2).unwrap_or(0),
            base_bytes,
            base_wal_len: wal_len,
            last_offset: wal_len,
            last_slot: slot.clone(),
            last_main_sha256: base_sha256.clone(),
            base_sha256,
            base_wal_sha256: sha256_bytes(&wal),
            increments: vec![],
        };
        write_chain(&dir, &chain)?;
        set_current(root, &dir)?;
        Ok(IncrementalTick {
            kind: "base".into(),
            chain: chain.chain_id.clone(),
            chain_dir: dir.display().to_string(),
            path: dir.display().to_string(),
            manifest: manifest_now,
            skipped: false,
            bytes: base_bytes + wal_len,
            reason: Some(reason),
            pruned: vec![],
        })
    })();

    match result {
        Ok(mut tick) => {
            if let Err(e) = db.conn().execute_batch("COMMIT;") {
                let _ = db.conn().execute_batch("ROLLBACK;");
                return Err(AppError::internal(format!("提交备份事务失败：{e}")));
            }
            if let Some(dir) = load_current(root) {
                tick.pruned = prune_chains(root, chains_keep, &dir)?;
            }
            Ok(tick)
        }
        Err(e) => {
            let _ = db.conn().execute_batch("ROLLBACK;");
            Err(e)
        }
    }
}

fn validate_chain_files(dir: &Path, chain: &IncrementalChain) -> Result<()> {
    let base_db = dir.join(BASE_DB_FILE);
    let base_wal = dir.join(BASE_WAL_FILE);
    let base_bytes = fs::metadata(&base_db)
        .map_err(|e| AppError::not_found(format!("base 主库缺失（{}）：{e}", base_db.display())))?
        .len();
    if base_bytes != chain.base_bytes {
        return Err(AppError::internal(format!(
            "base 主库长度不符：期望 {}，实际 {base_bytes}",
            chain.base_bytes
        )));
    }
    if sha256_file(&base_db)? != chain.base_sha256 {
        return Err(AppError::internal("base 主库 SHA-256 校验失败"));
    }
    let base_wal_raw = fs::read(&base_wal).map_err(|e| {
        AppError::not_found(format!("base WAL 缺失（{}）：{e}", base_wal.display()))
    })?;
    if base_wal_raw.len() as u64 != chain.base_wal_len {
        return Err(AppError::internal(format!(
            "base WAL 长度不符：期望 {}，实际 {}",
            chain.base_wal_len,
            base_wal_raw.len()
        )));
    }
    if sha256_bytes(&base_wal_raw) != chain.base_wal_sha256 {
        return Err(AppError::internal("base WAL SHA-256 校验失败"));
    }
    let mut expected_offset = chain.base_wal_len;
    for meta in &chain.increments {
        let path = dir.join(&meta.file);
        let raw = fs::read(&path)
            .map_err(|e| AppError::not_found(format!("增量段缺失（{}）：{e}", path.display())))?;
        if raw.len() as u64 != meta.bytes {
            return Err(AppError::internal(format!(
                "增量段长度不符（{}）：期望 {}，实际 {}",
                path.display(),
                meta.bytes,
                raw.len()
            )));
        }
        if meta.offset != expected_offset {
            return Err(AppError::internal(format!(
                "增量段偏移不连续（{}）：期望 {}，实际 {}",
                path.display(),
                expected_offset,
                meta.offset
            )));
        }
        if sha256_bytes(&raw) != meta.sha256 {
            return Err(AppError::internal(format!(
                "增量段 SHA-256 校验失败：{}",
                path.display()
            )));
        }
        expected_offset = expected_offset
            .checked_add(meta.bytes)
            .ok_or_else(|| AppError::internal("增量段偏移溢出"))?;
    }
    Ok(())
}

/// base + 增量段恢复到新路径；逐段校验 SHA-256/偏移，重开比对清单。
pub fn restore_incremental(
    dir: &Path,
    dest: &Path,
    key: &crate::crypto::MasterKey,
) -> Result<BackupManifest> {
    if dest.exists() {
        return Err(AppError::validation(format!(
            "恢复目标已存在，拒绝覆盖：{}",
            dest.display()
        )));
    }
    let chain = read_chain(dir)?;
    validate_chain_files(dir, &chain)?;
    let expected = chain.tip_manifest().clone();
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| AppError::internal(format!("创建恢复目录失败：{e}")))?;
        }
    }
    copy_atomic(&dir.join(BASE_DB_FILE), dest)?;
    let mut wal = fs::read(dir.join(BASE_WAL_FILE))
        .map_err(|e| AppError::not_found(format!("base WAL 缺失：{e}")))?;
    for meta in &chain.increments {
        let raw = fs::read(dir.join(&meta.file))
            .map_err(|e| AppError::not_found(format!("增量段缺失（{}）：{e}", meta.file)))?;
        wal.extend_from_slice(&raw);
    }
    if !wal.is_empty() {
        let dest_wal = PathBuf::from(format!("{}-wal", dest.display()));
        write_atomic(&dest_wal, &wal)?;
    }
    let restored = Db::open(dest, key)?;
    let actual = manifest(restored.conn())?;
    if actual != expected {
        return Err(AppError::internal(
            "增量恢复校验失败：行数/审计序号与链清单不一致",
        ));
    }
    Ok(actual)
}

/// 只读校验一条增量链：在临时目录恢复一遍，不触碰用户目标。
pub fn verify_incremental(dir: &Path, key: &crate::crypto::MasterKey) -> Result<BackupManifest> {
    let tmp = tempfile::TempDir::new()
        .map_err(|e| AppError::internal(format!("创建临时目录失败：{e}")))?;
    restore_incremental(dir, &tmp.path().join("verify.db"), key)
}
