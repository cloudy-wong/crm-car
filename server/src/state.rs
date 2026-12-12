use crm_core::crypto::MasterKey;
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
}

impl ServerState {
    pub fn new(db: Db, files: Arc<dyn Files>, key: MasterKey, clock: Arc<dyn Clock>) -> Self {
        ServerState { db: Arc::new(Mutex::new(db)), files, key, clock }
    }

    pub fn now(&self) -> String {
        crm_core::foundation::iso(self.clock.now())
    }
}
