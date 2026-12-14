//! `DiskFiles`：把内容寻址 blob 落到本地磁盘的 `Files` 端口实现。
//!
//! 约束：
//! - 数据库只存 `content_hash` / `storage_key` / `storage_kind`（K1），本模块只把
//!   `storage_key` 映射成磁盘路径，数据库里不出现绝对路径；
//! - `storage_key` 形如 `blob/ab/cd/<sha256>`，拒绝绝对路径、`..`、反斜杠与空段；
//! - 文件内容由应用层（`store::upload_attachment`）先做 AES-256-GCM 再写入，
//!   本模块不感知明文，也不在磁盘上留下明文；
//! - 写入采用同目录临时文件 + `rename`，属主可读写（0600），避免半截文件。

use crate::foundation::{sha256_hex, AppError, Result};
use crate::ports::Files;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// 内容寻址磁盘存储。`root` 是宿主数据目录下的 blobs 根，不写入业务库。
pub struct DiskFiles {
    root: PathBuf,
    tmp_seq: AtomicU64,
}

impl DiskFiles {
    /// 打开/创建磁盘 blob 根目录。
    pub fn new(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root).map_err(|e| {
            AppError::internal(format!("创建附件目录失败（{}）：{e}", root.display()))
        })?;
        Ok(Self {
            root,
            tmp_seq: AtomicU64::new(0),
        })
    }

    /// 生产默认根：`CRM_BLOB_DIR` → `$XDG_DATA_HOME/crm-car/blobs`
    /// → `$HOME/.local/share/crm-car/blobs`。
    pub fn open_default() -> Result<Self> {
        Self::new(default_blob_root())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path_for(&self, storage_key: &str) -> Result<PathBuf> {
        resolve_storage_path(&self.root, storage_key)
    }

    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| AppError::internal("附件路径缺少父目录"))?;
        fs::create_dir_all(parent).map_err(|e| {
            AppError::internal(format!("创建附件子目录失败（{}）：{e}", parent.display()))
        })?;
        let seq = self.tmp_seq.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(".tmp-{}-{seq}", std::process::id()));
        let result = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&tmp)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)?;
            Ok(())
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(&tmp);
            return Err(AppError::internal(format!(
                "写入附件失败（{}）：{e}",
                path.display()
            )));
        }
        Ok(())
    }

    fn prune_empty_dirs(&self, path: &Path) {
        let mut current = path.parent();
        while let Some(dir) = current {
            if dir == self.root || !dir.starts_with(&self.root) {
                break;
            }
            if fs::remove_dir(dir).is_err() {
                break;
            }
            current = dir.parent();
        }
    }

    fn dir_total_bytes(root: &Path) -> u64 {
        let mut total = 0u64;
        let Ok(entries) = fs::read_dir(root) else {
            return 0;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                total = total.saturating_add(Self::dir_total_bytes(&entry.path()));
            } else if file_type.is_file() {
                if let Ok(meta) = entry.metadata() {
                    total = total.saturating_add(meta.len());
                }
            }
        }
        total
    }
}

impl Files for DiskFiles {
    fn put_blob(&self, bytes: &[u8]) -> Result<String> {
        let hash = sha256_hex(bytes);
        let key = format!("blob/{}/{}/{}", &hash[0..2], &hash[2..4], hash);
        self.put_blob_at(&key, bytes)?;
        Ok(key)
    }

    fn put_blob_at(&self, storage_key: &str, bytes: &[u8]) -> Result<()> {
        let path = self.path_for(storage_key)?;
        self.write_atomic(&path, bytes)
    }

    fn read_blob(&self, storage_key: &str) -> Result<Vec<u8>> {
        let path = self.path_for(storage_key)?;
        match fs::read(&path) {
            Ok(bytes) => Ok(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(AppError::not_found(format!("blob 不存在：{storage_key}")))
            }
            Err(e) => Err(AppError::internal(format!(
                "读取附件失败（{}）：{e}",
                path.display()
            ))),
        }
    }

    fn exists(&self, storage_key: &str) -> bool {
        self.path_for(storage_key)
            .map(|path| path.is_file())
            .unwrap_or(false)
    }

    fn total_bytes(&self) -> u64 {
        Self::dir_total_bytes(&self.root)
    }

    fn remove_blob(&self, storage_key: &str) -> Result<()> {
        let path = self.path_for(storage_key)?;
        match fs::remove_file(&path) {
            Ok(()) => {
                self.prune_empty_dirs(&path);
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(AppError::internal(format!(
                "删除附件失败（{}）：{e}",
                path.display()
            ))),
        }
    }
}

/// 纯函数形式的根目录决策，便于单测覆盖优先级而无需改进程环境变量。
pub fn blob_root_from(
    crm_blob_dir: Option<&str>,
    xdg_data_home: Option<&str>,
    home: Option<&str>,
) -> PathBuf {
    if let Some(dir) = crm_blob_dir.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(dir);
    }
    let base = xdg_data_home
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            home.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|h| PathBuf::from(h).join(".local").join("share"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("crm-car").join("blobs")
}

pub fn default_blob_root() -> PathBuf {
    blob_root_from(
        std::env::var("CRM_BLOB_DIR").ok().as_deref(),
        std::env::var("XDG_DATA_HOME").ok().as_deref(),
        std::env::var("HOME").ok().as_deref(),
    )
}

// ---------------------------------------------------------------------------
// S9.B2 blob 布局助手（K1 逻辑键；不把绝对路径写入业务表）
// ---------------------------------------------------------------------------

/// 校验逻辑存储键：拒绝空、绝对路径、反斜杠、`..`/`.`/空段（与 `DiskFiles` 同口径）。
pub fn validate_storage_key(storage_key: &str) -> Result<()> {
    let key = storage_key.trim();
    if key.is_empty() {
        return Err(AppError::validation("附件存储键为空"));
    }
    if key.contains('\\') || key.contains('\0') {
        return Err(AppError::validation("附件存储键含非法字符"));
    }
    if key.starts_with('/') || Path::new(key).is_absolute() {
        return Err(AppError::validation("附件存储键禁止绝对路径（K1）"));
    }
    for part in key.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(AppError::validation("附件存储键含非法路径段"));
        }
    }
    Ok(())
}

/// 把逻辑键解析为 `<root>/<key>`；仅做路径拼接，不做 I/O。
pub fn resolve_storage_path(root: &Path, storage_key: &str) -> Result<PathBuf> {
    validate_storage_key(storage_key)?;
    let mut path = root.to_path_buf();
    for part in storage_key.trim().split('/') {
        path.push(part);
    }
    Ok(path)
}

/// 内容寻址 blob 键：`blob/<ab>/<cd>/<hash>`；内部附件加 `.internal`（D5 不互认去重域）。
pub fn blob_storage_key(content_hash: &str, internal: bool) -> String {
    let hash = content_hash.trim().to_lowercase();
    if hash.len() < 4 {
        return String::new();
    }
    let suffix = if internal { ".internal" } else { "" };
    format!("blob/{}/{}/{}{}", &hash[0..2], &hash[2..4], hash, suffix)
}

/// 上传会话分块密文键：`sessions/<upload_id>/<idx>.part`。
pub fn session_part_key(upload_id: &str, idx: u32) -> String {
    format!("sessions/{upload_id}/{idx}.part")
}

/// 上传会话目录键：`sessions/<upload_id>`。
pub fn session_dir_key(upload_id: &str) -> String {
    format!("sessions/{upload_id}")
}

/// 客户端下载续传 partial 逻辑键：`partials/<content_hash>.part`。
///
/// partial 内容为分块 AES-256-GCM 密文（无明文），仍走 `Files`，不进数据库路径。
pub fn partial_storage_key(content_hash: &str) -> String {
    format!("partials/{}.part", content_hash.trim().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_blob_root_priority() {
        assert_eq!(
            blob_root_from(Some("/data/blobs"), Some("/xdg"), Some("/home/u")),
            PathBuf::from("/data/blobs")
        );
        assert_eq!(
            blob_root_from(Some("  "), Some("/xdg"), Some("/home/u")),
            PathBuf::from("/xdg/crm-car/blobs")
        );
        assert_eq!(
            blob_root_from(None, None, Some("/home/u")),
            PathBuf::from("/home/u/.local/share/crm-car/blobs")
        );
    }

    #[test]
    fn test_path_rejects_traversal_and_absolute() {
        let dir = tempfile::tempdir().unwrap();
        let files = DiskFiles::new(dir.path()).unwrap();
        for key in [
            "/etc/passwd",
            "../escape",
            "blob/../../escape",
            "blob//x",
            "blob\\x",
            "",
        ] {
            assert!(files.path_for(key).is_err(), "应拒绝存储键 {key:?}");
        }
        assert!(files.path_for("blob/ab/cd/hash").is_ok());
    }
}
