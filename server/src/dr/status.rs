//! `data/dr-status.json`：原子写（tmp+fsync+rename，0640），绝不含密钥/口令/identity。

use crate::dr::dr_error;
use chrono::{DateTime, Utc};
use crm_core::foundation::AppError;
use crm_core::ErrorCode;
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const STATUS_FILE: &str = "dr-status.json";
pub const LEVEL_WARN_SECS: u64 = 30 * 60;
pub const LEVEL_CRITICAL_SECS: u64 = 60 * 60;

/// 设计 §3.9 字段；`temp_path` 仅在写入时使用。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DrStatus {
    pub schema: u32,
    pub instance_id: String,
    pub updated_at: String,
    #[serde(default)]
    pub last_run_at: Option<String>,
    #[serde(default)]
    pub last_ok_at: Option<String>,
    #[serde(default)]
    pub last_full_ok_at: Option<String>,
    #[serde(default)]
    pub rpo_state: String,
    #[serde(default)]
    pub slot: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub backend: String,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub dr_key_fps: Vec<String>,
    #[serde(default)]
    pub master_key_fp: String,
    #[serde(default)]
    pub archive: Option<String>,
    #[serde(default)]
    pub blob_epoch: i64,
    #[serde(default)]
    pub last_backup_epoch: i64,
    #[serde(default)]
    pub blob_pending: bool,
    #[serde(default)]
    pub blob_backlog_bytes: u64,
    #[serde(default)]
    pub oldest_blob_epoch: i64,
    #[serde(default)]
    pub estimated_drain_secs: u64,
    #[serde(default)]
    pub consecutive_failures: u32,
    #[serde(default)]
    pub last_error: Option<String>,
}

impl DrStatus {
    pub fn new(instance_id: &str, backend: &str) -> Self {
        DrStatus {
            schema: 1,
            instance_id: instance_id.to_string(),
            updated_at: Utc::now().to_rfc3339(),
            last_run_at: None,
            last_ok_at: None,
            last_full_ok_at: None,
            rpo_state: "ok".into(),
            slot: None,
            kind: None,
            backend: backend.into(),
            bytes: 0,
            duration_ms: 0,
            dr_key_fps: Vec::new(),
            master_key_fp: String::new(),
            archive: None,
            blob_epoch: 0,
            last_backup_epoch: 0,
            blob_pending: false,
            blob_backlog_bytes: 0,
            oldest_blob_epoch: 0,
            estimated_drain_secs: 0,
            consecutive_failures: 0,
            last_error: None,
        }
    }
}

/// 端点/CLI 读取视图：文件字段 + 计算的 `stale_secs/level`。
#[derive(Clone, Debug, Serialize)]
pub struct StatusView {
    #[serde(flatten)]
    pub status: DrStatus,
    pub stale_secs: u64,
    pub level: String,
}

pub fn status_path(data_dir: &Path) -> PathBuf {
    data_dir.join(STATUS_FILE)
}

pub fn read_status(path: &Path) -> Result<DrStatus, AppError> {
    if !path.exists() {
        return Err(dr_error(
            ErrorCode::NotFound,
            "E_DR_NO_STATUS",
            "DR 状态文件不存在",
        ));
    }
    let text = std::fs::read_to_string(path).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_STATUS_CORRUPT",
            format!("读取状态文件失败：{e}"),
        )
    })?;
    serde_json::from_str(&text).map_err(|_| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_STATUS_CORRUPT",
            "状态文件 JSON 损坏",
        )
    })
}

/// 原子写：tmp + fsync + rename，权限 0640；写前保证目录存在。
pub fn write_status(path: &Path, status: &DrStatus) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_STATUS_CORRUPT",
                format!("创建状态目录失败：{e}"),
            )
        })?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(status).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_STATUS_CORRUPT",
            format!("序列化状态失败：{e}"),
        )
    })?;
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_STATUS_CORRUPT",
                format!("写入状态临时文件失败：{e}"),
            )
        })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o640));
    }
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_STATUS_CORRUPT",
                format!("fsync 状态文件失败：{e}"),
            )
        })?;
    std::fs::rename(&tmp, path).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_STATUS_CORRUPT",
            format!("rename 状态文件失败：{e}"),
        )
    })?;
    if let Some(parent) = path.parent() {
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    Ok(())
}

/// 计算 `stale_secs/level`：>30min warn、>60min critical、连续失败≥3 critical；
/// 首个失败/漏槽即 `at_risk`，last_ok 超过 30min 视为 `breach`（RPO_db 15min + 上传/抖动）。
pub fn view(status: DrStatus, now: DateTime<Utc>) -> StatusView {
    let reference = status
        .last_ok_at
        .as_deref()
        .or(status.last_run_at.as_deref())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|| {
            DateTime::parse_from_rfc3339(&status.updated_at)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or(now)
        });
    let stale_secs = now.signed_duration_since(reference).num_seconds().max(0) as u64;
    let mut state = status.rpo_state.clone();
    if state == "ok" && stale_secs > LEVEL_WARN_SECS {
        state = "breach".into();
    }
    let level = if status.consecutive_failures >= 3
        || stale_secs > LEVEL_CRITICAL_SECS
        || state == "breach"
    {
        "critical"
    } else if stale_secs > LEVEL_WARN_SECS
        || status.blob_pending
        || state == "at_risk"
        || status.consecutive_failures > 0
        || status.last_error.is_some()
    {
        "warn"
    } else {
        "ok"
    };
    let mut status = status;
    status.rpo_state = state;
    StatusView {
        status,
        stale_secs,
        level: level.into(),
    }
}

/// 阈值告警（journald 一行；不阻断备份）。
pub fn alert_line(status: &DrStatus, now: DateTime<Utc>) -> Option<String> {
    let v = view(status.clone(), now);
    if v.level == "ok" {
        return None;
    }
    Some(format!(
        "dr.alert level={} instance={} stale_secs={} consecutive_failures={} rpo_state={} last_error={}",
        v.level,
        v.status.instance_id,
        v.stale_secs,
        v.status.consecutive_failures,
        v.status.rpo_state,
        v.status.last_error.as_deref().unwrap_or("-")
    ))
}
