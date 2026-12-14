use crate::error::{ApiError, ApiResult};
use crm_core::crypto::MasterKey;
use crm_core::metrics::MetricsCache;
use crm_core::ports::Files;
use crm_core::store::Db;
use crm_core::Clock;
use rusqlite::Connection;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;
use tokio::sync::Mutex as AsyncMutex;

/// 读池默认连接数（4C/8G/SSD），可用 `CRM_READ_POOL` 覆盖。
pub const DEFAULT_READ_POOL: usize = 4;
/// `PRAGMA busy_timeout` 默认 5000ms，可用 `CRM_BUSY_TIMEOUT_MS` 覆盖。
pub const DEFAULT_BUSY_TIMEOUT_MS: u64 = 5_000;
/// 写锁有界重试默认 7 次，可用 `CRM_BUSY_RETRIES` 覆盖。
pub const DEFAULT_BUSY_RETRIES: u32 = 7;
/// 重试指数退避基数默认 20ms（≈20+40+…+1280=2.54s 有界窗口），可用 `CRM_BUSY_BACKOFF_MS` 覆盖。
pub const DEFAULT_BUSY_BACKOFF_MS: u64 = 20;
/// 写连接 WAL 自动检查点页数默认 10000（约 40MB，与 `Db::open` 既有值一致）；`CRM_WAL_AUTOCHECKPOINT` 覆盖。
/// A/B 实测：1000 页 + 4 个长读连接会让检查点更频繁且难完成，写提交尾巴反而更大。
pub const DEFAULT_WAL_AUTOCHECKPOINT: u64 = 10_000;

/// 服务端共享状态：单进程**单写连接** + N 个只读连接（读池）+ 注入的文件/时钟端口。
///
/// 写仍串行：所有写 handler 通过 `write()` 取唯一写连接；只读 handler 通过 `read()`
/// 轮询读池。无路径的库（`Db::open_memory`）或读连接打开失败时，`read()` 退化为写连接。
#[derive(Clone)]
pub struct ServerState {
    pub db: Arc<Mutex<Db>>,
    pub files: Arc<dyn Files>,
    pub key: MasterKey,
    pub clock: Arc<dyn Clock>,
    /// 分析面板 5 分钟缓存；`cache_epoch('metrics')` 变化即失效。
    pub metrics_cache: Arc<Mutex<MetricsCache>>,
    /// S9.B2 附件 blob 根：`CRM_BLOB_DIR` → 库文件同目录 `blobs/` → 临时唯一目录。
    /// 业务表只存逻辑键；本字段不落库，仅服务端文件 I/O 使用。
    pub blob_root: PathBuf,
    read_pool: Arc<Vec<AsyncMutex<Db>>>,
    read_next: Arc<AtomicUsize>,
    pub wal_autocheckpoint: u64,
    pub busy_timeout_ms: u64,
    pub busy_retries: u32,
    pub busy_backoff_ms: u64,
    /// S9.B4 DR 配置位（dr.toml/instance/data/staging），只做端点定位，不建表。
    pub dr: DrSettings,
}

/// DR 运行时配置定位（无迁移；`CRM_DR_*` 环境变量覆盖）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DrSettings {
    pub enabled: bool,
    pub config_path: Option<PathBuf>,
    pub instance_id: Option<String>,
    pub data_dir: Option<PathBuf>,
    pub staging_dir: Option<PathBuf>,
}

impl DrSettings {
    pub fn from_env() -> Self {
        let config_path = env_string("CRM_DR_CONFIG").map(PathBuf::from);
        let instance_id = env_string("CRM_DR_INSTANCE_ID");
        let data_dir = env_string("CRM_DR_DATA_DIR").map(PathBuf::from);
        let staging_dir = env_string("CRM_DR_STAGING_DIR").map(PathBuf::from);
        let enabled = env_bool("CRM_DR_ENABLED")
            || config_path.is_some()
            || instance_id.is_some()
            || data_dir.is_some();
        DrSettings {
            enabled,
            config_path,
            instance_id,
            data_dir,
            staging_dir,
        }
    }

    pub fn is_configured(&self) -> bool {
        self.enabled
            && (self.config_path.is_some() || self.instance_id.is_some() || self.data_dir.is_some())
    }
}

/// 只读 handler 持有的连接：来自读池，或单连接退化时来自写连接。
pub enum ReadGuard<'a> {
    Pool(tokio::sync::MutexGuard<'a, Db>),
    Write(MutexGuard<'a, Db>),
}

impl Deref for ReadGuard<'_> {
    type Target = Db;

    fn deref(&self) -> &Db {
        match self {
            ReadGuard::Pool(guard) => guard,
            ReadGuard::Write(guard) => guard,
        }
    }
}

impl ServerState {
    pub fn new(db: Db, files: Arc<dyn Files>, key: MasterKey, clock: Arc<dyn Clock>) -> Self {
        Self::with_limits(
            db,
            files,
            key,
            clock,
            env_u32("CRM_BUSY_RETRIES", DEFAULT_BUSY_RETRIES),
            env_u64("CRM_BUSY_BACKOFF_MS", DEFAULT_BUSY_BACKOFF_MS),
        )
    }

    /// 测试/嵌入方可直接构造小预算状态（重试次数与退避可配）。
    pub fn with_limits(
        db: Db,
        files: Arc<dyn Files>,
        key: MasterKey,
        clock: Arc<dyn Clock>,
        busy_retries: u32,
        busy_backoff_ms: u64,
    ) -> Self {
        let busy_timeout_ms = env_u64("CRM_BUSY_TIMEOUT_MS", DEFAULT_BUSY_TIMEOUT_MS);
        let wal_autocheckpoint = env_u64("CRM_WAL_AUTOCHECKPOINT", DEFAULT_WAL_AUTOCHECKPOINT);
        apply_connection_pragmas(db.conn(), busy_timeout_ms, Some(wal_autocheckpoint));
        let read_pool = open_read_pool(&db, &key, busy_timeout_ms);
        let blob_root = default_blob_root_for(db.path());
        let _ = std::fs::create_dir_all(&blob_root);
        ServerState {
            db: Arc::new(Mutex::new(db)),
            files,
            key,
            clock,
            metrics_cache: Arc::new(Mutex::new(MetricsCache::default())),
            blob_root,
            read_pool: Arc::new(read_pool),
            read_next: Arc::new(AtomicUsize::new(0)),
            wal_autocheckpoint,
            busy_timeout_ms,
            busy_retries,
            busy_backoff_ms,
            dr: DrSettings::from_env(),
        }
    }

    /// 写连接：`try_lock` + 有界退避重试；超预算返回 503 `db_busy`。
    pub fn write(&self) -> ApiResult<MutexGuard<'_, Db>> {
        let mut attempt = 0u32;
        loop {
            match self.db.try_lock() {
                Ok(guard) => return Ok(guard),
                Err(TryLockError::Poisoned(poisoned)) => return Ok(poisoned.into_inner()),
                Err(TryLockError::WouldBlock) => {
                    if attempt >= self.busy_retries {
                        return Err(self.busy_error());
                    }
                    let delay = self
                        .busy_backoff_ms
                        .max(1)
                        .saturating_mul(1u64 << attempt.min(6));
                    std::thread::sleep(Duration::from_millis(delay));
                    attempt += 1;
                }
            }
        }
    }

    /// 只读连接：轮询读池；读池为空时退化为写连接。
    ///
    /// 读池全忙时用 `tokio::sync::Mutex` 异步排队，避免 30 个 VU 把 tokio worker
    /// 线程全阻塞在 std Mutex 上导致写请求被饿死；读请求不消耗写锁预算、不返回 503。
    pub async fn read(&self) -> ApiResult<ReadGuard<'_>> {
        if self.read_pool.is_empty() {
            return Ok(ReadGuard::Write(self.write()?));
        }
        let len = self.read_pool.len();
        let start = self.read_next.fetch_add(1, Ordering::Relaxed) % len;
        for offset in 0..len {
            if let Ok(guard) = self.read_pool[(start + offset) % len].try_lock() {
                return Ok(ReadGuard::Pool(guard));
            }
        }
        Ok(ReadGuard::Pool(self.read_pool[start].lock().await))
    }

    /// HTTP 503 + `DB_BUSY`，`details.code = "db_busy"`（便于压测与客户端识别/退避）。
    pub fn busy_error(&self) -> ApiError {
        let mut err = ApiError::new(crm_core::ErrorCode::Busy, "数据库繁忙，请稍后重试");
        err.0.details = Some(serde_json::json!({
            "code": "db_busy",
            "retries": self.busy_retries,
            "backoff_ms": self.busy_backoff_ms,
        }));
        err
    }

    pub fn read_pool_len(&self) -> usize {
        self.read_pool.len()
    }

    pub fn now(&self) -> String {
        crm_core::foundation::iso(self.clock.now())
    }

    /// 测试/嵌入方覆盖 DR 配置定位（S9.B4）；不触发迁移/联网。
    pub fn with_dr(mut self, dr: DrSettings) -> Self {
        self.dr = dr;
        self
    }

    /// DR 端点使用的 data 目录：显式配置 → 库文件同目录 `data/`；内存库返回 None。
    pub fn dr_data_dir(&self) -> Option<PathBuf> {
        if let Some(dir) = &self.dr.data_dir {
            return Some(dir.clone());
        }
        let db = self.db.lock().ok()?;
        db.path()
            .and_then(|p| p.parent())
            .map(|parent| parent.join("data"))
    }

    /// 测试/嵌入方覆盖附件 blob 根（S9.B2）；调用方保证目录可写。
    pub fn with_blob_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.blob_root = root.into();
        let _ = std::fs::create_dir_all(&self.blob_root);
        self
    }
}

/// 附件 blob 根优先级：`CRM_BLOB_DIR` → 库文件同目录 `blobs/` → 进程临时唯一目录。
/// 测试夹具的库在 TempDir 内，因此天然获得隔离目录。
fn default_blob_root_for(db_path: Option<&Path>) -> PathBuf {
    if let Ok(dir) = std::env::var("CRM_BLOB_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Some(parent) = db_path.and_then(|p| p.parent()) {
        return parent.join("blobs");
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("crm-car-blobs-{}-{nanos}", std::process::id()))
}

fn env_string(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn env_bool(name: &str) -> bool {
    matches!(
        std::env::var(name).ok().as_deref(),
        Some("1") | Some("true") | Some("yes")
    )
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(default)
}

fn env_u32(name: &str, default: u32) -> u32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(default)
}

fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(default)
}

/// WAL + NORMAL + FK + busy_timeout；`Db::open` 已设前三项，这里补 busy_timeout 并统一读连接。
fn apply_connection_pragmas(
    conn: &Connection,
    busy_timeout_ms: u64,
    wal_autocheckpoint: Option<u64>,
) {
    let _ = conn.busy_timeout(Duration::from_millis(busy_timeout_ms));
    let mut sql = format!(
        "PRAGMA busy_timeout = {busy_timeout_ms};
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;"
    );
    if let Some(pages) = wal_autocheckpoint {
        sql.push_str(&format!(" PRAGMA wal_autocheckpoint = {pages};"));
    }
    let _ = conn.execute_batch(&sql);
}

/// 从同一路径 + 同一 key 开只读连接；内存库（无路径）返回空池，读退化为单连接。
fn open_read_pool(db: &Db, key: &MasterKey, busy_timeout_ms: u64) -> Vec<AsyncMutex<Db>> {
    let Some(path) = db.path() else {
        return Vec::new();
    };
    let target = env_usize("CRM_READ_POOL", DEFAULT_READ_POOL);
    let mut pool = Vec::with_capacity(target);
    for _ in 0..target {
        match Db::open(path, key) {
            Ok(conn) => {
                apply_connection_pragmas(conn.conn(), busy_timeout_ms, None);
                // 读连接物理只读：任何误写立即失败，不会绕过单写连接。
                let _ = conn.conn().execute_batch("PRAGMA query_only = ON;");
                pool.push(AsyncMutex::new(conn));
            }
            Err(err) => eprintln!("读池连接打开失败（降级继续）：{}", err.message),
        }
    }
    pool
}
