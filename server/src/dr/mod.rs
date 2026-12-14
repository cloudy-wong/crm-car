//! S9.B4 异地容灾（DR）：远端不可变后端、`.crmdr` 加密归档、GFS 保留、状态文件。
//!
//! 本模块只做旁路备份：不写业务表、不经过 M7→M10→M11 写入链、不新增迁移。
//! 自动运行只写 `dr-status.json` / journald / `dr-tombstones.jsonl`，不刷 E19。

pub mod archive;
pub mod backend;
pub mod config;
pub mod drill;
pub mod keys;
pub mod restore;
pub mod retention;
pub mod run;
pub mod status;

use crm_core::foundation::AppError;
use crm_core::ErrorCode;
use serde_json::json;

/// 既有 `ErrorCode` + `details.reason=E_DR_*`；不新增顶层错误码。
pub fn dr_error(code: ErrorCode, reason: &str, message: impl Into<String>) -> AppError {
    AppError::new(code, message).with_details(json!({ "reason": reason }))
}

/// 提取 `details.reason`（CLI/日志白名单只允许该字段）。
pub fn reason_of(err: &AppError) -> Option<&str> {
    err.details
        .as_ref()
        .and_then(|d| d.get("reason"))
        .and_then(|v| v.as_str())
}

pub use backend::{DrBackend, MemoryBackend, ObjectMeta, PutOutcome};
pub use config::DrConfig;
pub use run::{run_backup, BackupOutcome, RunKind, Sleeper, SystemSleeper};
pub use status::DrStatus;
