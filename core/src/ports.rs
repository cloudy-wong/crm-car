use crate::foundation::{AppError, Clock, Id, Result};
use crate::models::Actor;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub use crate::files::{default_blob_root, DiskFiles};

/// 6 个端口由宿主注入（K2）。领域/应用层只依赖 trait，不依赖 Tauri/axum/浏览器。
pub trait Notifier: Send + Sync {
    fn notify(&self, user_id: &Id, title: &str, body: &str, rule_key: Option<&str>) -> Result<()>;
}

pub trait Files: Send + Sync {
    /// 写入内容寻址 blob，返回逻辑键 `blob/ab/cd/<hash>`（K1：禁绝对路径）。
    fn put_blob(&self, bytes: &[u8]) -> Result<String>;
    /// 按给定逻辑键写入（附件密文的键来自明文 content_hash，不能对密文再算哈希）。
    fn put_blob_at(&self, storage_key: &str, bytes: &[u8]) -> Result<()>;
    fn read_blob(&self, storage_key: &str) -> Result<Vec<u8>>;
    fn exists(&self, storage_key: &str) -> bool;
    fn total_bytes(&self) -> u64;
    /// 物理清理无引用 blob；默认实现供只读/内存实现复用。
    fn remove_blob(&self, _storage_key: &str) -> Result<()> {
        Ok(())
    }
}

pub trait Identity: Send + Sync {
    fn current_actor(&self) -> Result<Actor>;
}

pub trait Repository: Send + Sync {
    /// 端口只暴露按 id 读取的只读能力，跨模块写入必须回到应用服务。
    fn account_exists(&self, id: &Id) -> Result<bool>;
}

pub trait Fx: Send + Sync {
    /// 返回 1 单位 base 折合多少 quote，放大 1e6；缺失返回 None（M-03/M-07 单列不合并）。
    fn rate_micro(&self, base: &str, quote: &str, date_iso: &str) -> Result<Option<i64>>;
}

// ---------------------------------------------------------------------------
// 测试与本地开发用实现（证明 6 端口可注入 mock）
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct MemoryNotifier {
    pub sent: Mutex<Vec<(Id, String, String)>>,
}

impl Notifier for MemoryNotifier {
    fn notify(&self, user_id: &Id, title: &str, body: &str, _rule_key: Option<&str>) -> Result<()> {
        self.sent.lock().expect("notifier lock").push((
            user_id.clone(),
            title.to_string(),
            body.to_string(),
        ));
        Ok(())
    }
}

#[derive(Default)]
pub struct MemoryFiles {
    blobs: Mutex<HashMap<String, Vec<u8>>>,
}

impl MemoryFiles {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Files for MemoryFiles {
    fn put_blob(&self, bytes: &[u8]) -> Result<String> {
        let hash = crate::foundation::sha256_hex(bytes);
        let key = format!("blob/{}/{}/{}", &hash[0..2], &hash[2..4], hash);
        self.blobs
            .lock()
            .expect("files lock")
            .insert(key.clone(), bytes.to_vec());
        Ok(key)
    }

    fn put_blob_at(&self, storage_key: &str, bytes: &[u8]) -> Result<()> {
        self.blobs
            .lock()
            .expect("files lock")
            .insert(storage_key.to_string(), bytes.to_vec());
        Ok(())
    }

    fn read_blob(&self, storage_key: &str) -> Result<Vec<u8>> {
        self.blobs
            .lock()
            .expect("files lock")
            .get(storage_key)
            .cloned()
            .ok_or_else(|| AppError::not_found(format!("blob 不存在：{storage_key}")))
    }

    fn exists(&self, storage_key: &str) -> bool {
        self.blobs
            .lock()
            .expect("files lock")
            .contains_key(storage_key)
    }

    fn total_bytes(&self) -> u64 {
        self.blobs
            .lock()
            .expect("files lock")
            .values()
            .map(|v| v.len() as u64)
            .sum()
    }

    fn remove_blob(&self, storage_key: &str) -> Result<()> {
        self.blobs.lock().expect("files lock").remove(storage_key);
        Ok(())
    }
}

pub struct FixedIdentity(pub Actor);

impl Identity for FixedIdentity {
    fn current_actor(&self) -> Result<Actor> {
        Ok(self.0.clone())
    }
}

#[derive(Default)]
pub struct StaticFx {
    pub rates: HashMap<(String, String), i64>,
}

impl StaticFx {
    pub fn with(mut self, base: &str, quote: &str, micro: i64) -> Self {
        self.rates
            .insert((base.to_string(), quote.to_string()), micro);
        self
    }
}

impl Fx for StaticFx {
    fn rate_micro(&self, base: &str, quote: &str, _date_iso: &str) -> Result<Option<i64>> {
        if base == quote {
            return Ok(Some(1_000_000));
        }
        Ok(self
            .rates
            .get(&(base.to_string(), quote.to_string()))
            .copied())
    }
}

// ---------------------------------------------------------------------------
// S9.B3 附件下载传输端口（宿主注入 HTTP，测试注入内存脚本）
// ---------------------------------------------------------------------------

/// 一次附件内容 GET 的结果；`body` 是已收到的**明文**字节。
#[derive(Debug, Clone)]
pub struct BlobReply {
    /// 200/206/403/404/409/422…（与 server 既有错误映射一致）。
    pub status: u16,
    pub body: Vec<u8>,
    /// 206 时服务端回显的起点（`Content-Range: bytes N-...`）。
    pub content_range_start: Option<u64>,
    /// false = 连接中断/body 只是部分。
    pub complete: bool,
    pub retry_after: Option<u64>,
}

/// 附件内容传输端口：桌面用 ureq，测试用 `MemoryTransport`。
pub trait AttachmentTransport: Send + Sync {
    /// `range_from=Some(n)` 表示断点续传，请求 `Range: bytes=n-`。
    fn download(&self, attachment_id: &str, range_from: Option<u64>) -> Result<BlobReply>;
    fn is_online(&self) -> bool {
        true
    }
}

/// 可编排的传输 mock：按 `push` 顺序返回回复，并记录每次调用 `(id, range)`。
#[derive(Default)]
pub struct MemoryTransport {
    replies: Mutex<VecDeque<Result<BlobReply>>>,
    calls: Mutex<Vec<(String, Option<u64>)>>,
    online: AtomicBool,
}

impl MemoryTransport {
    pub fn new() -> Self {
        Self {
            replies: Mutex::new(VecDeque::new()),
            calls: Mutex::new(Vec::new()),
            online: AtomicBool::new(true),
        }
    }

    /// `Err` 表示网络错误（连接中断/超时），不消耗任何已下载字节。
    pub fn push(&self, reply: Result<BlobReply>) {
        self.replies
            .lock()
            .expect("transport replies lock")
            .push_back(reply);
    }

    pub fn set_online(&self, on: bool) {
        self.online.store(on, Ordering::SeqCst);
    }

    pub fn calls(&self) -> Vec<(String, Option<u64>)> {
        self.calls.lock().expect("transport calls lock").clone()
    }
}

impl AttachmentTransport for MemoryTransport {
    fn download(&self, attachment_id: &str, range_from: Option<u64>) -> Result<BlobReply> {
        self.calls
            .lock()
            .expect("transport calls lock")
            .push((attachment_id.to_string(), range_from));
        self.replies
            .lock()
            .expect("transport replies lock")
            .pop_front()
            .unwrap_or_else(|| Err(AppError::internal("MemoryTransport 无脚本回复")))
    }

    fn is_online(&self) -> bool {
        self.online.load(Ordering::SeqCst)
    }
}

/// 一个只读内存仓储，用于单元测试端口注入。
#[derive(Default)]
pub struct MemoryRepository {
    pub accounts: Mutex<Vec<Id>>,
}

impl Repository for MemoryRepository {
    fn account_exists(&self, id: &Id) -> Result<bool> {
        Ok(self
            .accounts
            .lock()
            .expect("repo lock")
            .iter()
            .any(|a| a == id))
    }
}

/// 6 端口集合：宿主（Tauri / axum）构造一次注入应用层。
pub struct Ports {
    pub notifier: Arc<dyn Notifier>,
    pub files: Arc<dyn Files>,
    pub clock: Arc<dyn Clock>,
    pub identity: Arc<dyn Identity>,
    pub fx: Arc<dyn Fx>,
    pub repository: Arc<dyn Repository>,
}

impl Ports {
    pub fn mock(actor: Actor) -> Self {
        Ports {
            notifier: Arc::new(MemoryNotifier::default()),
            files: Arc::new(MemoryFiles::new()),
            clock: Arc::new(crate::foundation::SystemClock),
            identity: Arc::new(FixedIdentity(actor)),
            fx: Arc::new(
                StaticFx::default()
                    .with("USD", "CNY", 7_100_000)
                    .with("EUR", "CNY", 7_800_000),
            ),
            repository: Arc::new(MemoryRepository::default()),
        }
    }
}
