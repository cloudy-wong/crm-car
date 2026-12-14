//! DR 配置：只从 `dr.toml` 读；identity/恢复码永不进配置、不进服务器常驻进程。

use crate::dr::backend::{BackendConfig, S3Config, SftpConfig};
use crate::dr::dr_error;
use crate::dr::keys;
use chrono::{Datelike, NaiveDate};
use crm_core::foundation::AppError;
use crm_core::ErrorCode;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// 一份 DR 站点配置（服务器侧只有 recipient 公钥）。
#[derive(Clone)]
pub struct DrConfig {
    pub instance_id: String,
    pub data_dir: PathBuf,
    pub staging_dir: PathBuf,
    pub db_path: PathBuf,
    pub app_version: String,
    pub backend: BackendConfig,
    pub recipients: Vec<String>,
    pub capacity_bytes: Option<u64>,
    pub min_free_bytes: u64,
    pub prune_enabled: bool,
}

impl DrConfig {
    pub fn from_file(path: &Path) -> Result<Self, AppError> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            dr_error(
                ErrorCode::NotFound,
                "E_DR_NOT_CONFIGURED",
                format!("读取 DR 配置失败（{}）：{e}", path.display()),
            )
        })?;
        Self::from_text(&text)
    }

    /// 极简 `key = value` 解析（不引入 toml 依赖）；`recipient` 可重复。
    pub fn from_text(text: &str) -> Result<Self, AppError> {
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        let mut recipients: Vec<String> = Vec::new();
        for (idx, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                return Err(dr_error(
                    ErrorCode::Validation,
                    "E_DR_NOT_CONFIGURED",
                    format!("dr.toml 第 {} 行缺少 '='", idx + 1),
                ));
            };
            let key = k.trim();
            let value = unquote(v.trim());
            if key == "recipient" {
                recipients.push(value);
            } else {
                map.insert(key.to_string(), value);
            }
        }
        let get = |k: &str, default: &str| {
            map.get(k)
                .cloned()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| default.to_string())
        };
        let backend_kind = get("backend", "memory").to_lowercase();
        let backend = match backend_kind.as_str() {
            "memory" => BackendConfig::Memory,
            "s3" => BackendConfig::S3(S3Config {
                endpoint: get("s3_endpoint", ""),
                bucket: get("s3_bucket", ""),
                region: get("s3_region", "us-east-1"),
                access_key: get("s3_access_key", ""),
                secret_key: get("s3_secret_key", ""),
                ca_pem: map.get("s3_ca_pem").cloned().filter(|v| !v.is_empty()),
                force_path_style: get("s3_path_style", "true") == "true",
            }),
            "sftp" => BackendConfig::Sftp(SftpConfig {
                host: get("sftp_host", ""),
                port: get("sftp_port", "22").parse().unwrap_or(22),
                username: get("sftp_user", ""),
                password: map.get("sftp_password").cloned().filter(|v| !v.is_empty()),
                key_file: map.get("sftp_key_file").cloned().filter(|v| !v.is_empty()),
                known_hosts: get("sftp_known_hosts", ""),
                root: get("sftp_root", "."),
            }),
            other => {
                return Err(dr_error(
                    ErrorCode::Validation,
                    "E_DR_NOT_CONFIGURED",
                    format!("未知 backend：{other}（仅 memory/s3/sftp）"),
                ))
            }
        };
        let config = DrConfig {
            instance_id: get("instance_id", ""),
            data_dir: PathBuf::from(get("data_dir", "data")),
            staging_dir: PathBuf::from(get("staging_dir", "data/dr-staging")),
            db_path: PathBuf::from(get("db_path", "data/crm-server.db")),
            app_version: get("app_version", env!("CARGO_PKG_VERSION")),
            backend,
            recipients,
            capacity_bytes: map.get("capacity_bytes").and_then(|v| v.parse().ok()),
            min_free_bytes: map
                .get("min_free_bytes")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1_073_741_824),
            prune_enabled: get("prune_enabled", "true") != "false",
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), AppError> {
        if self.instance_id.is_empty()
            || !self
                .instance_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(dr_error(
                ErrorCode::Validation,
                "E_DR_NOT_CONFIGURED",
                "instance_id 缺失或含非法字符（仅字母数字 - _）",
            ));
        }
        if self.recipients.is_empty() {
            return Err(dr_error(
                ErrorCode::Validation,
                "E_DR_NOT_CONFIGURED",
                "至少需要一个 age recipient",
            ));
        }
        for r in &self.recipients {
            keys::parse_recipient(r)?;
        }
        self.backend.validate()
    }

    pub fn archive_prefix(&self) -> String {
        format!("{}/archive/", self.instance_id)
    }

    pub fn blob_prefix(&self) -> String {
        format!("{}/blobs/", self.instance_id)
    }

    /// `<instance>/archive/<YYYY>/<MM>/<DD>/crm-<kind>-<slot>.crmdr`。
    pub fn archive_key(&self, kind: &str, slot: &str, date: NaiveDate) -> String {
        format!(
            "{}/archive/{}/{:02}/{:02}/crm-{}-{}.crmdr",
            self.instance_id,
            date.format("%Y"),
            date.month(),
            date.day(),
            kind,
            slot
        )
    }

    /// 与归档同目录的 sidecar：`crm-<kind>-<slot>.db.blobs.json`。
    pub fn sidecar_key(&self, kind: &str, slot: &str, date: NaiveDate) -> String {
        self.archive_key(kind, slot, date)
            .trim_end_matches(".crmdr")
            .to_string()
            + ".db.blobs.json"
    }

    /// 本地 sidecar（staging 内保留，供同 slot 重跑补传）。
    pub fn local_sidecar_path(&self, kind: &str, slot: &str) -> PathBuf {
        self.staging_dir
            .join("sidecar")
            .join(format!("crm-{kind}-{slot}.db.blobs.json"))
    }
}

fn unquote(v: &str) -> String {
    let bytes = v.as_bytes();
    if bytes.len() >= 2 {
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return v[1..v.len() - 1].to_string();
        }
    }
    v.to_string()
}
