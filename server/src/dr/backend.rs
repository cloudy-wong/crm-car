//! `DrBackend` 抽象 + 内存/S3/SFTP 实现。
//!
//! 语义（设计 §3.2）：同 key 同 sha→`ExistsSame`；同 key 不同 sha→`Conflict`
//! （`details.reason=E_DR_IMMUTABLE`，绝不覆盖）；`delete` 不存在视为成功。

use crate::dr::dr_error;
use chrono::{DateTime, Utc};
use crm_core::foundation::{sha256_hex, AppError};
use crm_core::ErrorCode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path as FsPath;
use std::sync::Mutex;

/// 远端对象元数据；`sha256` 为十六进制（SFTP 无旁车时为空，调用方需回读）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ObjectMeta {
    pub key: String,
    pub bytes: u64,
    pub sha256: String,
    pub modified: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PutOutcome {
    Created,
    ExistsSame,
}

#[derive(Clone, Debug, Default)]
pub struct Capacity {
    pub total_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
}

pub trait DrBackend: Send + Sync {
    fn put_if_absent(
        &self,
        key: &str,
        body: &mut dyn Read,
        len: u64,
        sha256: &str,
    ) -> Result<PutOutcome, AppError>;
    fn get(&self, key: &str, out: &mut dyn Write) -> Result<ObjectMeta, AppError>;
    fn head(&self, key: &str) -> Result<Option<ObjectMeta>, AppError>;
    fn list(&self, prefix: &str) -> Result<Vec<ObjectMeta>, AppError>;
    fn delete(&self, key: &str) -> Result<(), AppError>;
    fn capacity(&self) -> Result<Option<Capacity>, AppError> {
        Ok(None)
    }
    fn name(&self) -> &'static str;
}

fn read_all(body: &mut dyn Read, expect_len: u64) -> Result<Vec<u8>, AppError> {
    let mut bytes = Vec::with_capacity(expect_len.min(64 * 1024 * 1024) as usize);
    body.read_to_end(&mut bytes).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_BACKEND_UNAVAILABLE",
            format!("读取待上传数据失败：{e}"),
        )
    })?;
    if bytes.len() as u64 != expect_len {
        return Err(dr_error(
            ErrorCode::Validation,
            "E_DR_VERIFY_FAILED",
            "上传长度与声明不一致",
        ));
    }
    Ok(bytes)
}

// ---------------------------------------------------------------------------
// 内存后端（测试与本地演练）
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct MemObject {
    bytes: Vec<u8>,
    sha256: String,
    modified: DateTime<Utc>,
}

/// 内存实现：供测试与本地演练；真实后端无凭据时用它覆盖语义。
#[derive(Default)]
pub struct MemoryBackend {
    objects: Mutex<BTreeMap<String, MemObject>>,
}

impl MemoryBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn keys(&self) -> Vec<String> {
        self.objects
            .lock()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn get_bytes(&self, key: &str) -> Option<Vec<u8>> {
        self.objects
            .lock()
            .ok()
            .and_then(|m| m.get(key).map(|o| o.bytes.clone()))
    }

    /// 测试预置对象（绕过 put_if_absent，可指定修改时间）。
    pub fn put_direct(&self, key: &str, bytes: Vec<u8>, modified: DateTime<Utc>) {
        let sha = sha256_hex(&bytes);
        if let Ok(mut map) = self.objects.lock() {
            map.insert(
                key.to_string(),
                MemObject {
                    bytes,
                    sha256: sha,
                    modified,
                },
            );
        }
    }
}

impl DrBackend for MemoryBackend {
    fn put_if_absent(
        &self,
        key: &str,
        body: &mut dyn Read,
        len: u64,
        sha256: &str,
    ) -> Result<PutOutcome, AppError> {
        let bytes = read_all(body, len)?;
        let actual = sha256_hex(&bytes);
        if actual != sha256 {
            return Err(dr_error(
                ErrorCode::Validation,
                "E_DR_VERIFY_FAILED",
                "上传体 sha256 与声明不一致",
            ));
        }
        let mut map = self.objects.lock().map_err(|_| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                "内存后端锁损坏",
            )
        })?;
        if let Some(existing) = map.get(key) {
            if existing.sha256 == actual {
                return Ok(PutOutcome::ExistsSame);
            }
            return Err(immutable_error(key));
        }
        map.insert(
            key.to_string(),
            MemObject {
                bytes,
                sha256: actual,
                modified: Utc::now(),
            },
        );
        Ok(PutOutcome::Created)
    }

    fn get(&self, key: &str, out: &mut dyn Write) -> Result<ObjectMeta, AppError> {
        self.head(key)?
            .ok_or_else(|| not_found(key))
            .and_then(|meta| {
                let bytes = self.get_bytes(key).ok_or_else(|| not_found(key))?;
                out.write_all(&bytes).map_err(|e| {
                    dr_error(
                        ErrorCode::Internal,
                        "E_DR_BACKEND_UNAVAILABLE",
                        format!("写出对象失败：{e}"),
                    )
                })?;
                Ok(meta)
            })
    }

    fn head(&self, key: &str) -> Result<Option<ObjectMeta>, AppError> {
        let map = self.objects.lock().map_err(|_| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                "内存后端锁损坏",
            )
        })?;
        Ok(map.get(key).map(|o| ObjectMeta {
            key: key.to_string(),
            bytes: o.bytes.len() as u64,
            sha256: o.sha256.clone(),
            modified: o.modified,
        }))
    }

    fn list(&self, prefix: &str) -> Result<Vec<ObjectMeta>, AppError> {
        let map = self.objects.lock().map_err(|_| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                "内存后端锁损坏",
            )
        })?;
        Ok(map
            .iter()
            .filter(|(k, _)| k.starts_with(prefix))
            .map(|(k, o)| ObjectMeta {
                key: k.clone(),
                bytes: o.bytes.len() as u64,
                sha256: o.sha256.clone(),
                modified: o.modified,
            })
            .collect())
    }

    fn delete(&self, key: &str) -> Result<(), AppError> {
        let mut map = self.objects.lock().map_err(|_| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                "内存后端锁损坏",
            )
        })?;
        map.remove(key);
        Ok(())
    }

    fn name(&self) -> &'static str {
        "memory"
    }
}

fn immutable_error(key: &str) -> AppError {
    dr_error(
        ErrorCode::Conflict,
        "E_DR_IMMUTABLE",
        format!("对象已存在且内容不同，拒绝覆盖：{key}"),
    )
}

fn not_found(key: &str) -> AppError {
    dr_error(
        ErrorCode::NotFound,
        "E_DR_OBJECT_MISSING",
        format!("对象不存在：{key}"),
    )
}

// ---------------------------------------------------------------------------
// 后端配置
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub enum BackendConfig {
    Memory,
    S3(S3Config),
    Sftp(SftpConfig),
}

impl BackendConfig {
    pub fn validate(&self) -> Result<(), AppError> {
        match self {
            BackendConfig::Memory => Ok(()),
            BackendConfig::S3(s3) => s3.validate(),
            BackendConfig::Sftp(sftp) => sftp.validate(),
        }
    }
}

#[derive(Clone)]
pub struct S3Config {
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    pub access_key: String,
    pub secret_key: String,
    pub ca_pem: Option<String>,
    pub force_path_style: bool,
}

impl S3Config {
    fn validate(&self) -> Result<(), AppError> {
        if self.bucket.is_empty() || self.access_key.is_empty() || self.secret_key.is_empty() {
            return Err(dr_error(
                ErrorCode::Validation,
                "E_DR_NOT_CONFIGURED",
                "S3 backend 缺少 bucket/access_key/secret_key",
            ));
        }
        if let Some(ca) = &self.ca_pem {
            if !FsPath::new(ca).is_file() {
                return Err(dr_error(
                    ErrorCode::Validation,
                    "E_DR_NOT_CONFIGURED",
                    format!("S3 CA 文件不存在：{ca}"),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct SftpConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: Option<String>,
    pub key_file: Option<String>,
    pub known_hosts: String,
    pub root: String,
}

impl SftpConfig {
    fn validate(&self) -> Result<(), AppError> {
        if self.host.is_empty() || self.username.is_empty() || self.known_hosts.is_empty() {
            return Err(dr_error(
                ErrorCode::Validation,
                "E_DR_NOT_CONFIGURED",
                "SFTP backend 缺少 host/user/known_hosts",
            ));
        }
        if self.password.is_none() && self.key_file.is_none() {
            return Err(dr_error(
                ErrorCode::Validation,
                "E_DR_NOT_CONFIGURED",
                "SFTP backend 需要 password 或 key_file",
            ));
        }
        if !FsPath::new(&self.known_hosts).is_file() {
            return Err(dr_error(
                ErrorCode::Validation,
                "E_DR_NOT_CONFIGURED",
                format!("known_hosts 不存在（拒绝 TOFU）：{}", self.known_hosts),
            ));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// S3 兼容（object_store 0.11，aws + rustls）
// ---------------------------------------------------------------------------

/// 注意：`object_store` 是异步库；本实现持有一个单线程 runtime，在同步 trait 内
/// `block_on`，只能从同步 CLI/测试上下文调用（不可在 tokio worker 内调用）。
pub struct S3Backend {
    store: std::sync::Arc<dyn object_store::ObjectStore>,
    runtime: tokio::runtime::Runtime,
    prefix: String,
}

impl S3Backend {
    pub fn new(cfg: &S3Config, instance_prefix: &str) -> Result<Self, AppError> {
        use object_store::aws::AmazonS3Builder;
        use object_store::ClientOptions;
        cfg.validate()?;
        let mut builder = AmazonS3Builder::new()
            .with_bucket_name(&cfg.bucket)
            .with_region(&cfg.region)
            .with_access_key_id(&cfg.access_key)
            .with_secret_access_key(&cfg.secret_key);
        if !cfg.endpoint.is_empty() {
            builder = builder
                .with_endpoint(&cfg.endpoint)
                .with_virtual_hosted_style_request(!cfg.force_path_style);
        }
        // 禁明文：object_store 默认 false，这里显式关掉，绝不回退 http。
        builder = builder.with_client_options(ClientOptions::new().with_allow_http(false));
        if let Some(ca) = &cfg.ca_pem {
            // object_store 0.11 仅接受 reqwest::Certificate，无法在本 crate 直接构造；
            // 配置层校验 CA 文件存在，部署时把同一 CA 装入系统信任库（证据注明）。
            let _ = ca;
        }
        let store = builder.build().map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("S3 客户端初始化失败：{e}"),
            )
        })?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| {
                dr_error(
                    ErrorCode::Internal,
                    "E_DR_BACKEND_UNAVAILABLE",
                    format!("S3 runtime 初始化失败：{e}"),
                )
            })?;
        Ok(S3Backend {
            store: std::sync::Arc::new(store),
            runtime,
            prefix: instance_prefix.trim_end_matches('/').to_string(),
        })
    }

    fn full_key(&self, key: &str) -> String {
        format!("{}/{}", self.prefix, key.trim_start_matches('/'))
    }
}

fn s3_err(e: object_store::Error) -> AppError {
    match &e {
        object_store::Error::NotFound { .. } => {
            dr_error(ErrorCode::NotFound, "E_DR_OBJECT_MISSING", "S3 对象不存在")
        }
        object_store::Error::AlreadyExists { .. } | object_store::Error::Precondition { .. } => {
            dr_error(ErrorCode::Conflict, "E_DR_IMMUTABLE", "S3 对象已存在")
        }
        _ => dr_error(
            ErrorCode::Internal,
            "E_DR_BACKEND_UNAVAILABLE",
            format!("S3 后端失败：{e}"),
        ),
    }
}

impl DrBackend for S3Backend {
    fn put_if_absent(
        &self,
        key: &str,
        body: &mut dyn Read,
        len: u64,
        sha256: &str,
    ) -> Result<PutOutcome, AppError> {
        use object_store::{PutMode, PutOptions, PutPayload};
        use std::sync::Arc;
        let bytes = read_all(body, len)?;
        let actual = sha256_hex(&bytes);
        if actual != sha256 {
            return Err(dr_error(
                ErrorCode::Validation,
                "E_DR_VERIFY_FAILED",
                "上传体 sha256 与声明不一致",
            ));
        }
        let path = object_store::path::Path::from(self.full_key(key));
        let payload = PutPayload::from(bytes);
        let store: Arc<dyn object_store::ObjectStore> = self.store.clone();
        let wanted = sha256.to_string();
        self.runtime.block_on(async move {
            let opts = PutOptions {
                mode: PutMode::Create,
                ..Default::default()
            };
            match store.put_opts(&path, payload, opts).await {
                Ok(_) => Ok(PutOutcome::Created),
                Err(object_store::Error::AlreadyExists { .. })
                | Err(object_store::Error::Precondition { .. }) => {
                    // 412：不覆盖，head 取回比对 sha 后判定 ExistsSame / Conflict。
                    let result = store.get(&path).await.map_err(s3_err)?;
                    let existing = result.bytes().await.map_err(s3_err)?;
                    if sha256_hex(&existing) == wanted {
                        Ok(PutOutcome::ExistsSame)
                    } else {
                        Err(immutable_error(key))
                    }
                }
                Err(e) => Err(s3_err(e)),
            }
        })
    }

    fn get(&self, key: &str, out: &mut dyn Write) -> Result<ObjectMeta, AppError> {
        use futures_util::StreamExt;
        let path = object_store::path::Path::from(self.full_key(key));
        let store = self.store.clone();
        let meta = self.runtime.block_on(async move {
            let result = store.get(&path).await.map_err(s3_err)?;
            let size = result.meta.size as u64;
            let modified = result.meta.last_modified;
            let mut stream = result.into_stream();
            let mut total = 0u64;
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(s3_err)?;
                out.write_all(&chunk).map_err(|e| {
                    dr_error(
                        ErrorCode::Internal,
                        "E_DR_BACKEND_UNAVAILABLE",
                        format!("写出 S3 对象失败：{e}"),
                    )
                })?;
                total += chunk.len() as u64;
            }
            if total != size {
                return Err(dr_error(
                    ErrorCode::Internal,
                    "E_DR_VERIFY_FAILED",
                    "S3 下载长度与元数据不一致",
                ));
            }
            Ok(ObjectMeta {
                key: key.to_string(),
                bytes: size,
                // 流式写出后无法回读；sha 由 head/独立读取提供，调用方按需校验。
                sha256: String::new(),
                modified,
            })
        })?;
        Ok(meta)
    }

    fn head(&self, key: &str) -> Result<Option<ObjectMeta>, AppError> {
        let path = object_store::path::Path::from(self.full_key(key));
        let store = self.store.clone();
        self.runtime.block_on(async move {
            match store.head(&path).await {
                Ok(meta) => Ok(Some(ObjectMeta {
                    key: key.to_string(),
                    bytes: meta.size as u64,
                    sha256: String::new(),
                    modified: meta.last_modified,
                })),
                Err(object_store::Error::NotFound { .. }) => Ok(None),
                Err(e) => Err(s3_err(e)),
            }
        })
    }

    fn list(&self, prefix: &str) -> Result<Vec<ObjectMeta>, AppError> {
        use futures_util::StreamExt;
        let full = self.full_key(prefix);
        let store = self.store.clone();
        self.runtime.block_on(async move {
            let mut out = Vec::new();
            let mut stream = store.list(Some(&object_store::path::Path::from(full)));
            while let Some(item) = stream.next().await {
                let meta = item.map_err(s3_err)?;
                out.push(ObjectMeta {
                    key: meta.location.to_string(),
                    bytes: meta.size as u64,
                    sha256: String::new(),
                    modified: meta.last_modified,
                });
            }
            Ok(out)
        })
    }

    fn delete(&self, key: &str) -> Result<(), AppError> {
        let path = object_store::path::Path::from(self.full_key(key));
        let store = self.store.clone();
        self.runtime.block_on(async move {
            match store.delete(&path).await {
                Ok(_) | Err(object_store::Error::NotFound { .. }) => Ok(()),
                Err(e) => Err(s3_err(e)),
            }
        })
    }

    fn name(&self) -> &'static str {
        "s3"
    }
}

// ---------------------------------------------------------------------------
// SFTP（ssh2，known_hosts 固定，拒绝 TOFU）
// ---------------------------------------------------------------------------

pub struct SftpBackend {
    cfg: SftpConfig,
}

impl SftpBackend {
    pub fn new(cfg: SftpConfig) -> Result<Self, AppError> {
        cfg.validate()?;
        Ok(SftpBackend { cfg })
    }

    fn connect(&self) -> Result<(ssh2::Session, ssh2::Sftp), AppError> {
        use std::net::TcpStream;
        let tcp = TcpStream::connect((self.cfg.host.as_str(), self.cfg.port)).map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("SFTP 连接失败：{e}"),
            )
        })?;
        let mut session = ssh2::Session::new().map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("SSH 会话创建失败：{e}"),
            )
        })?;
        session.set_tcp_stream(tcp);
        session.set_timeout(30_000);
        session.handshake().map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("SSH 握手失败：{e}"),
            )
        })?;
        let key = session.host_key().map(|(k, _)| k.to_vec()).ok_or_else(|| {
            dr_error(
                ErrorCode::Denied,
                "E_DR_HOSTKEY",
                "SSH 服务端未提供 host key",
            )
        })?;
        let mut known = session.known_hosts().map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("读取 known_hosts 失败：{e}"),
            )
        })?;
        known
            .read_file(
                FsPath::new(&self.cfg.known_hosts),
                ssh2::KnownHostFileKind::OpenSSH,
            )
            .map_err(|e| {
                dr_error(
                    ErrorCode::Internal,
                    "E_DR_BACKEND_UNAVAILABLE",
                    format!("解析 known_hosts 失败：{e}"),
                )
            })?;
        if !matches!(
            known.check_port(&self.cfg.host, self.cfg.port, &key),
            ssh2::CheckResult::Match
        ) {
            return Err(dr_error(
                ErrorCode::Denied,
                "E_DR_HOSTKEY",
                "SFTP host key 不匹配或不在 known_hosts（拒绝 TOFU）",
            ));
        }
        if let Some(password) = &self.cfg.password {
            session
                .userauth_password(&self.cfg.username, password)
                .map_err(|e| {
                    dr_error(
                        ErrorCode::Denied,
                        "E_DR_FORBIDDEN",
                        format!("SFTP 口令认证失败：{e}"),
                    )
                })?;
        } else if let Some(key_file) = &self.cfg.key_file {
            session
                .userauth_pubkey_file(&self.cfg.username, None, FsPath::new(key_file), None)
                .map_err(|e| {
                    dr_error(
                        ErrorCode::Denied,
                        "E_DR_FORBIDDEN",
                        format!("SFTP 公钥认证失败：{e}"),
                    )
                })?;
        }
        if !session.authenticated() {
            return Err(dr_error(
                ErrorCode::Denied,
                "E_DR_FORBIDDEN",
                "SFTP 认证未通过",
            ));
        }
        let sftp = session.sftp().map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("打开 SFTP 子系统失败：{e}"),
            )
        })?;
        Ok((session, sftp))
    }

    fn remote(&self, key: &str) -> std::path::PathBuf {
        FsPath::new(&self.cfg.root).join(key.trim_start_matches('/'))
    }

    fn mkdirs(&self, sftp: &ssh2::Sftp, path: &FsPath) {
        if let Some(parent) = path.parent() {
            let mut cur = std::path::PathBuf::new();
            for comp in parent.components() {
                cur.push(comp);
                if cur.as_os_str().is_empty() {
                    continue;
                }
                let _ = sftp.mkdir(&cur, 0o755);
            }
        }
    }

    fn write_file(&self, sftp: &ssh2::Sftp, path: &FsPath, bytes: &[u8]) -> Result<(), AppError> {
        let mut file = sftp.create(path).map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("SFTP 创建文件失败：{e}"),
            )
        })?;
        file.write_all(bytes).map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("SFTP 写入失败：{e}"),
            )
        })?;
        file.close().map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("SFTP 关闭文件失败：{e}"),
            )
        })
    }

    fn read_file(&self, sftp: &ssh2::Sftp, path: &FsPath) -> Result<Option<Vec<u8>>, AppError> {
        let mut file = match sftp.open(path) {
            Ok(f) => f,
            Err(e) if is_no_such_file(&e) => return Ok(None),
            Err(e) => {
                return Err(dr_error(
                    ErrorCode::Internal,
                    "E_DR_BACKEND_UNAVAILABLE",
                    format!("SFTP 打开文件失败：{e}"),
                ))
            }
        };
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("SFTP 读取失败：{e}"),
            )
        })?;
        Ok(Some(bytes))
    }

    fn stat(&self, sftp: &ssh2::Sftp, path: &FsPath) -> Result<Option<ssh2::FileStat>, AppError> {
        match sftp.stat(path) {
            Ok(stat) => Ok(Some(stat)),
            Err(e) if is_no_such_file(&e) => Ok(None),
            Err(e) => Err(dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("SFTP stat 失败：{e}"),
            )),
        }
    }
}

fn is_no_such_file(e: &ssh2::Error) -> bool {
    matches!(e.code(), ssh2::ErrorCode::SFTP(2))
}

fn sftp_modified(stat: &ssh2::FileStat) -> DateTime<Utc> {
    stat.mtime
        .and_then(|secs| DateTime::<Utc>::from_timestamp(secs as i64, 0))
        .unwrap_or_else(Utc::now)
}

fn walk_sftp(
    backend: &SftpBackend,
    sftp: &ssh2::Sftp,
    rel_dir: &str,
    out: &mut Vec<ObjectMeta>,
) -> Result<(), AppError> {
    let remote_dir = backend.remote(rel_dir);
    let entries = match sftp.readdir(&remote_dir) {
        Ok(v) => v,
        Err(e) if is_no_such_file(&e) => return Ok(()),
        Err(e) => {
            return Err(dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("SFTP readdir 失败：{e}"),
            ))
        }
    };
    for (path, stat) in entries {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == "." || name == ".." {
            continue;
        }
        let rel = if rel_dir.is_empty() {
            name.to_string()
        } else {
            format!("{rel_dir}/{name}")
        };
        if stat.is_dir() {
            walk_sftp(backend, sftp, &rel, out)?;
        } else {
            let remote = backend.remote(&rel);
            let sha = match backend.read_file(sftp, &sha_sidecar(&remote)) {
                Ok(Some(bytes)) => String::from_utf8_lossy(&bytes).trim().to_string(),
                _ => String::new(),
            };
            out.push(ObjectMeta {
                key: rel,
                bytes: stat.size.unwrap_or(0),
                sha256: sha,
                modified: sftp_modified(&stat),
            });
        }
    }
    Ok(())
}

impl DrBackend for SftpBackend {
    fn put_if_absent(
        &self,
        key: &str,
        body: &mut dyn Read,
        len: u64,
        sha256: &str,
    ) -> Result<PutOutcome, AppError> {
        let bytes = read_all(body, len)?;
        let actual = sha256_hex(&bytes);
        if actual != sha256 {
            return Err(dr_error(
                ErrorCode::Validation,
                "E_DR_VERIFY_FAILED",
                "上传体 sha256 与声明不一致",
            ));
        }
        let (_session, sftp) = self.connect()?;
        let remote = self.remote(key);
        self.mkdirs(&sftp, &remote);
        let sha_path = sha_sidecar(&remote);
        if let Some(stat) = self.stat(&sftp, &remote)? {
            // 先只读比对，绝不 rename 覆盖。
            let existing_sha = match self.read_file(&sftp, &sha_path)? {
                Some(raw) => String::from_utf8_lossy(&raw).trim().to_string(),
                None => match self.read_file(&sftp, &remote)? {
                    Some(raw) => sha256_hex(&raw),
                    None => String::new(),
                },
            };
            if existing_sha == actual && stat.size.unwrap_or(0) == bytes.len() as u64 {
                return Ok(PutOutcome::ExistsSame);
            }
            return Err(immutable_error(key));
        }
        let suffix = format!(
            "{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        );
        let tmp_sha = std::path::PathBuf::from(format!("{}.sha256.tmp-{suffix}", remote.display()));
        let tmp_body = std::path::PathBuf::from(format!("{}.tmp-{suffix}", remote.display()));
        self.write_file(&sftp, &tmp_sha, actual.as_bytes())?;
        self.write_file(&sftp, &tmp_body, &bytes)?;
        // 先落旁车，再 rename 正文；rename 后 stat+回读 sha。
        sftp.rename(&tmp_sha, &sha_path, None).map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("SFTP rename 旁车失败：{e}"),
            )
        })?;
        sftp.rename(&tmp_body, &remote, None).map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("SFTP rename 正文失败：{e}"),
            )
        })?;
        let stat = self.stat(&sftp, &remote)?.ok_or_else(|| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_VERIFY_FAILED",
                "SFTP rename 后对象不可见",
            )
        })?;
        let readback = self.read_file(&sftp, &remote)?.ok_or_else(|| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_VERIFY_FAILED",
                "SFTP rename 后回读失败",
            )
        })?;
        if stat.size.unwrap_or(0) != bytes.len() as u64 || sha256_hex(&readback) != actual {
            return Err(dr_error(
                ErrorCode::Internal,
                "E_DR_VERIFY_FAILED",
                "SFTP 写入后回读 sha 不一致",
            ));
        }
        Ok(PutOutcome::Created)
    }

    fn get(&self, key: &str, out: &mut dyn Write) -> Result<ObjectMeta, AppError> {
        let (_session, sftp) = self.connect()?;
        let remote = self.remote(key);
        let stat = self.stat(&sftp, &remote)?.ok_or_else(|| not_found(key))?;
        let bytes = self
            .read_file(&sftp, &remote)?
            .ok_or_else(|| not_found(key))?;
        out.write_all(&bytes).map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("写出 SFTP 对象失败：{e}"),
            )
        })?;
        Ok(ObjectMeta {
            key: key.to_string(),
            bytes: bytes.len() as u64,
            sha256: sha256_hex(&bytes),
            modified: sftp_modified(&stat),
        })
    }

    fn head(&self, key: &str) -> Result<Option<ObjectMeta>, AppError> {
        let (_session, sftp) = self.connect()?;
        let remote = self.remote(key);
        let Some(stat) = self.stat(&sftp, &remote)? else {
            return Ok(None);
        };
        let sha = self
            .read_file(&sftp, &sha_sidecar(&remote))?
            .map(|b| String::from_utf8_lossy(&b).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_default();
        Ok(Some(ObjectMeta {
            key: key.to_string(),
            bytes: stat.size.unwrap_or(0),
            sha256: sha,
            modified: sftp_modified(&stat),
        }))
    }

    fn list(&self, prefix: &str) -> Result<Vec<ObjectMeta>, AppError> {
        let (_session, sftp) = self.connect()?;
        let dir = prefix.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let mut out = Vec::new();
        let base = if dir.is_empty() || dir == "." {
            ""
        } else {
            dir
        };
        walk_sftp(self, &sftp, base, &mut out)?;
        out.retain(|m| m.key.starts_with(prefix));
        Ok(out)
    }

    fn delete(&self, key: &str) -> Result<(), AppError> {
        let (_session, sftp) = self.connect()?;
        let remote = self.remote(key);
        match sftp.unlink(&remote) {
            Ok(_) => {}
            Err(e) if is_no_such_file(&e) => {}
            Err(e) => {
                return Err(dr_error(
                    ErrorCode::Internal,
                    "E_DR_BACKEND_UNAVAILABLE",
                    format!("SFTP 删除失败：{e}"),
                ))
            }
        }
        let _ = sftp.unlink(&sha_sidecar(&remote));
        Ok(())
    }

    fn capacity(&self) -> Result<Option<Capacity>, AppError> {
        let output = std::process::Command::new("df")
            .args(["-B1", "--output=avail", &self.cfg.root])
            .output();
        let Ok(output) = output else {
            return Ok(None);
        };
        let text = String::from_utf8_lossy(&output.stdout);
        let available = text
            .lines()
            .nth(1)
            .and_then(|l| l.trim().parse::<u64>().ok());
        Ok(Some(Capacity {
            total_bytes: None,
            available_bytes: available,
        }))
    }

    fn name(&self) -> &'static str {
        "sftp"
    }
}

/// SFTP 旁车命名为 `<key>.sha256`（不是替换扩展名）。
fn sha_sidecar(remote: &FsPath) -> std::path::PathBuf {
    std::path::PathBuf::from(format!("{}.sha256", remote.display()))
}
