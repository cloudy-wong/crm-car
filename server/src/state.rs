use crm_core::crypto::MasterKey;
use crm_core::metrics::MetricsCache;
use crm_core::ports::Files;
use crm_core::store::Db;
use crm_core::Clock;
use std::sync::{Arc, Mutex};

/// 服务端共享状态：单进程单写连接 + 注入的文件/时钟端口。
#[derive(Clone)]
pub struct ServerState {
    pub db: Arc<Mutex<Db>>,
    pub files: Arc<dyn Files>,
    pub key: MasterKey,
    pub clock: Arc<dyn Clock>,
    /// 分析面板 5 分钟缓存；`cache_epoch('metrics')` 变化即失效。
    pub metrics_cache: Arc<Mutex<MetricsCache>>,
}

impl ServerState {
    pub fn new(db: Db, files: Arc<dyn Files>, key: MasterKey, clock: Arc<dyn Clock>) -> Self {
        ServerState {
            db: Arc::new(Mutex::new(db)),
            files,
            key,
            clock,
            metrics_cache: Arc::new(Mutex::new(MetricsCache::default())),
        }
    }

    pub fn now(&self) -> String {
        crm_core::foundation::iso(self.clock.now())
    }
}
