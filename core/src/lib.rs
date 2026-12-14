//! CRM-Car 领域核（K2：不依赖任何 UI/OS 类型）。
//!
//! 分层：
//! - `foundation`：ULID、金额、时间、错误码、locale 展示；
//! - `models`：22 实体的领域结构与枚举；
//! - `rules`：状态机、校验、去重、合并、指标（纯函数优先）；
//! - `ports`：仓储/通知/时钟/文件/身份/汇率 6 个端口；
//! - `store`：SQLCipher 存储、迁移、统一写入链 M7→M10→M11；
//! - `app`：用例（客户/商机/合同/任务/自定义字段/视图/批量/导入）；
//! - `sync`：协议 v1 的 push/pull 应用层；
//! - `crypto`：库密钥、附件 AES-256-GCM、恢复码；
//! - `metrics`：M-01…M-12；
//! - `testkit`：集成测试与性能脚本共用的造数夹具。

pub mod app;
pub mod attachment_client;
pub mod backup;
pub mod crypto;
pub mod files;
pub mod followup;
pub mod foundation;
pub mod import;
pub mod metrics;
pub mod models;
pub mod ports;
pub mod profile;
pub mod rules;
pub mod search;
pub mod store;
pub mod sync;
pub mod sync_client;
pub mod testkit;

pub use foundation::{AppError, Clock, Currency, ErrorCode, FixedClock, Id, Money, SystemClock};
pub use models::*;
pub use store::Db;
