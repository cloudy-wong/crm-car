//! S9.B3 附件下载客户端：按需下载、断点续传、离线队列、退避、SHA-256 校验、
//! 配额/GC，以及「内部附件不落盘」的在线只读语义。
//!
//! 状态持久化复用既有 `sync_state`（不新增表）：
//! - `att_state:<attachment_id>` → [`DownloadState`] JSON；
//! - `att_prefetch` = `0|1`；
//! - `att_cache:<content_hash>` → `{size_bytes,last_used_at}`。
//!
//! 每次写入都是一条 autocommit `INSERT ... ON CONFLICT` 语句，不持有长事务。

use crate::crypto::{decrypt_attachment, encrypt_attachment, MasterKey};
use crate::files::{self, validate_storage_key};
use crate::foundation::{iso, sha256_hex, AppError, Clock, Result};
use crate::models::{Actor, RoleCode};
use crate::ports::{AttachmentTransport, BlobReply, Files};
use crate::store::Db;
use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use chrono::Duration;
use rand::RngCore;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const E_INTERNAL_ATTACHMENT: &str = "E_INTERNAL_ATTACHMENT";
pub const E_NEED_ONLINE: &str = "E_NEED_ONLINE";
pub const E_OFFLINE: &str = "E_OFFLINE";
pub const E_HASH_MISMATCH: &str = "E_HASH_MISMATCH";
pub const E_BLOB_CORRUPT: &str = "E_BLOB_CORRUPT";

const ATT_STATE_PREFIX: &str = "att_state:";
const ATT_CACHE_PREFIX: &str = "att_cache:";
const ATT_PREFETCH_KEY: &str = "att_prefetch";

/// partial 明文分块大小（密文仍按块落盘，避免整文件明文驻留磁盘）。
const PARTIAL_CHUNK: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentClientConfig {
    pub cache_quota_bytes: u64,
    pub max_concurrent: usize,
    pub max_attempts: u32,
    pub base_backoff_ms: u64,
    pub max_backoff_ms: u64,
}

impl Default for AttachmentClientConfig {
    fn default() -> Self {
        Self {
            cache_quota_bytes: 2 * 1024 * 1024 * 1024,
            max_concurrent: 2,
            max_attempts: 8,
            base_backoff_ms: 1_000,
            max_backoff_ms: 60_000,
        }
    }
}

/// 单附件下载状态；`state ∈ pending|downloading|ready|failed|blocked|blocked_online|evicted`。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DownloadState {
    pub attachment_id: String,
    pub state: String,
    pub last_error: Option<String>,
    pub bytes_done: u64,
    pub attempts: u32,
    pub hash_attempts: u32,
    pub next_retry_at: Option<String>,
    pub updated_at: String,
    pub content_hash: String,
}

impl DownloadState {
    fn new(attachment_id: &str, content_hash: &str, now: &str) -> Self {
        Self {
            attachment_id: attachment_id.to_string(),
            state: "pending".into(),
            last_error: None,
            bytes_done: 0,
            attempts: 0,
            hash_attempts: 0,
            next_retry_at: None,
            updated_at: now.to_string(),
            content_hash: content_hash.to_string(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct AttachmentRunReport {
    pub processed: usize,
    pub ready: usize,
    pub failed: usize,
    pub pending: usize,
    pub blocked: usize,
    pub bytes_downloaded: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GcReport {
    pub removed: usize,
    pub kept: usize,
    pub bytes_after: u64,
    /// 引用中的 blob 超过缓存配额（按设计引用中的 blob 绝不被淘汰，只报告）。
    pub quota_exceeded: bool,
}

#[derive(Debug, Clone)]
struct AttachmentRow {
    attachment_id: String,
    content_hash: String,
    storage_key: String,
    is_internal: bool,
    size_bytes: u64,
}

pub struct AttachmentClient<'a> {
    pub db: &'a Db,
    pub files: &'a dyn Files,
    pub key: &'a MasterKey,
    pub actor: &'a Actor,
    pub clock: &'a dyn Clock,
    pub cfg: AttachmentClientConfig,
}

impl<'a> AttachmentClient<'a> {
    pub fn new(
        db: &'a Db,
        files: &'a dyn Files,
        key: &'a MasterKey,
        actor: &'a Actor,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            db,
            files,
            key,
            actor,
            clock,
            cfg: AttachmentClientConfig::default(),
        }
    }

    fn now_iso(&self) -> String {
        iso(self.clock.now())
    }

    // ------------------------------------------------------------------
    // 状态存取（sync_state，单条 autocommit UPSERT）
    // ------------------------------------------------------------------

    fn state_key(attachment_id: &str) -> String {
        format!("{ATT_STATE_PREFIX}{attachment_id}")
    }

    fn raw_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .conn()
            .query_row("SELECT value FROM sync_state WHERE key=?1", [key], |r| {
                r.get::<_, String>(0)
            })
            .optional()?)
    }

    fn raw_set(&self, key: &str, value: &str, now: &str) -> Result<()> {
        self.db.conn().execute(
            "INSERT INTO sync_state (key, value, updated_at) VALUES (?1,?2,?3)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
            params![key, value, now],
        )?;
        Ok(())
    }

    fn load_state(&self, attachment_id: &str) -> Result<Option<DownloadState>> {
        let raw = self.raw_get(&Self::state_key(attachment_id))?;
        Ok(raw.and_then(|r| serde_json::from_str::<DownloadState>(&r).ok()))
    }

    fn save_state(&self, st: &DownloadState) -> Result<()> {
        let body = serde_json::to_string(st)
            .map_err(|e| AppError::internal(format!("序列化下载状态失败：{e}")))?;
        self.raw_set(&Self::state_key(&st.attachment_id), &body, &st.updated_at)
    }

    pub fn state(&self, attachment_id: &str) -> Result<Option<DownloadState>> {
        self.load_state(attachment_id)
    }

    pub fn list_states(&self) -> Result<Vec<DownloadState>> {
        let mut stmt = self.db.conn().prepare(
            "SELECT value FROM sync_state WHERE key LIKE 'att_state:%' ORDER BY updated_at ASC, key ASC",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let raw = row?;
            if let Ok(st) = serde_json::from_str::<DownloadState>(&raw) {
                out.push(st);
            }
        }
        Ok(out)
    }

    pub fn export_states_json(&self) -> Result<String> {
        let states = self.list_states()?;
        serde_json::to_string(&states)
            .map_err(|e| AppError::internal(format!("导出下载状态失败：{e}")))
    }

    // ------------------------------------------------------------------
    // 附件行读取
    // ------------------------------------------------------------------

    fn load_row(&self, attachment_id: &str) -> Result<AttachmentRow> {
        let row: Option<(String, String, String, i64, i64)> = self
            .db
            .conn()
            .query_row(
                "SELECT id, content_hash, storage_key, is_internal, size_bytes
                 FROM attachment WHERE id=?1 AND deleted_at IS NULL",
                [attachment_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((attachment_id, content_hash, storage_key, is_internal, size_bytes)) = row else {
            return Err(AppError::not_found(format!(
                "E_NO_ATTACHMENT：附件 {attachment_id} 不存在或已删除"
            )));
        };
        Ok(AttachmentRow {
            attachment_id,
            content_hash,
            storage_key,
            is_internal: is_internal != 0,
            size_bytes: size_bytes.max(0) as u64,
        })
    }

    // ------------------------------------------------------------------
    // 入队 / 预取
    // ------------------------------------------------------------------

    pub fn enqueue(&self, attachment_id: &str) -> Result<DownloadState> {
        let row = self.load_row(attachment_id)?;
        validate_storage_key(&row.storage_key)?;
        let now = self.now_iso();

        if row.is_internal && self.actor.role != RoleCode::Admin {
            let mut st = self
                .load_state(attachment_id)?
                .unwrap_or_else(|| DownloadState::new(attachment_id, &row.content_hash, &now));
            st.state = "blocked".into();
            st.last_error = Some(E_INTERNAL_ATTACHMENT.into());
            st.bytes_done = 0;
            st.updated_at = now;
            self.save_state(&st)?;
            return Ok(st);
        }

        if let Some(mut st) = self.load_state(attachment_id)? {
            if st.state == "ready" && self.files.exists(&row.storage_key) {
                return Ok(st);
            }
            if st.state == "ready" || st.state == "evicted" {
                st.state = "pending".into();
                st.last_error = None;
                st.bytes_done = 0;
                st.next_retry_at = None;
                st.updated_at = now;
                self.save_state(&st)?;
            }
            return Ok(st);
        }

        let st = DownloadState::new(attachment_id, &row.content_hash, &now);
        self.save_state(&st)?;
        Ok(st)
    }

    pub fn set_prefetch(&self, enabled: bool) -> Result<()> {
        let now = self.now_iso();
        self.raw_set(ATT_PREFETCH_KEY, if enabled { "1" } else { "0" }, &now)
    }

    pub fn prefetch_enabled(&self) -> Result<bool> {
        Ok(self.raw_get(ATT_PREFETCH_KEY)?.as_deref() == Some("1"))
    }

    /// 预取开启时把 normal、未缓存的 live 附件入队；关闭时只按需下载。
    pub fn prefetch_all(&self, _transport: &dyn AttachmentTransport) -> Result<usize> {
        if !self.prefetch_enabled()? {
            return Ok(0);
        }
        let mut stmt = self.db.conn().prepare(
            "SELECT id FROM attachment WHERE deleted_at IS NULL AND is_internal=0 ORDER BY updated_at ASC",
        )?;
        let ids: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut queued = 0;
        for id in ids {
            let before = self.load_state(&id)?;
            let done = match &before {
                Some(st) => {
                    st.state == "ready" && self.files.exists(&self.load_row(&id)?.storage_key)
                }
                None => false,
            };
            if !done {
                self.enqueue(&id)?;
                queued += 1;
            }
        }
        Ok(queued)
    }

    // ------------------------------------------------------------------
    // 处理队列
    // ------------------------------------------------------------------

    pub fn process(&self, transport: &dyn AttachmentTransport) -> Result<AttachmentRunReport> {
        let now = self.now_iso();
        let mut states = self.list_states()?;
        states.sort_by(|a, b| {
            a.updated_at
                .cmp(&b.updated_at)
                .then_with(|| a.attachment_id.cmp(&b.attachment_id))
        });

        let mut eligible = Vec::new();
        for mut st in states {
            let row = match self.load_row(&st.attachment_id) {
                Ok(row) => row,
                Err(_) => {
                    if st.state != "ready" {
                        st.state = "failed".into();
                        st.last_error = Some("E_NO_ATTACHMENT".into());
                        st.next_retry_at = None;
                        st.updated_at = now.clone();
                        self.save_state(&st)?;
                    }
                    continue;
                }
            };
            if row.is_internal {
                if self.actor.role != RoleCode::Admin {
                    if st.state != "blocked"
                        || st.last_error.as_deref() != Some(E_INTERNAL_ATTACHMENT)
                    {
                        st.state = "blocked".into();
                        st.last_error = Some(E_INTERNAL_ATTACHMENT.into());
                        st.bytes_done = 0;
                        st.updated_at = now.clone();
                        self.save_state(&st)?;
                    }
                } else if !transport.is_online() {
                    if st.state != "blocked_online"
                        || st.last_error.as_deref() != Some(E_NEED_ONLINE)
                    {
                        st.state = "blocked_online".into();
                        st.last_error = Some(E_NEED_ONLINE.into());
                        st.bytes_done = 0;
                        st.updated_at = now.clone();
                        self.save_state(&st)?;
                    }
                } else if st.state == "blocked_online" || st.state == "blocked" {
                    st.state = "pending".into();
                    st.last_error = None;
                    st.updated_at = now.clone();
                    self.save_state(&st)?;
                }
                continue;
            }
            if (st.state == "pending" || st.state == "downloading")
                && st
                    .next_retry_at
                    .as_deref()
                    .map(|t| t <= now.as_str())
                    .unwrap_or(true)
            {
                eligible.push(st);
            }
        }

        eligible.truncate(self.cfg.max_concurrent.max(1));
        let mut report = AttachmentRunReport::default();
        for mut st in eligible {
            let row = self.load_row(&st.attachment_id)?;
            let downloaded = self.process_one(transport, &mut st, &row)?;
            report.processed += 1;
            report.bytes_downloaded += downloaded;
        }

        for st in self.list_states()? {
            match st.state.as_str() {
                "ready" => report.ready += 1,
                "failed" => report.failed += 1,
                "pending" | "downloading" => report.pending += 1,
                "blocked" | "blocked_online" => report.blocked += 1,
                _ => {}
            }
        }
        Ok(report)
    }

    fn process_one(
        &self,
        transport: &dyn AttachmentTransport,
        st: &mut DownloadState,
        row: &AttachmentRow,
    ) -> Result<u64> {
        let now = self.now_iso();
        if !transport.is_online() {
            self.temporary_failure(st, E_OFFLINE, &now)?;
            return Ok(0);
        }

        let partial_key = files::partial_storage_key(&row.content_hash);
        let prefix = self.read_partial(&partial_key, &row.content_hash)?;
        let offset = prefix.len() as u64;
        // 写入 downloading 便于 UI 可见与崩溃恢复（崩溃后视为可重试）。
        st.state = "downloading".into();
        st.updated_at = now.clone();
        self.save_state(st)?;
        let reply = match transport.download(&row.attachment_id, (offset > 0).then_some(offset)) {
            Ok(reply) => reply,
            Err(_) => {
                self.temporary_failure(st, E_OFFLINE, &now)?;
                return Ok(0);
            }
        };

        if reply.status == 206 && reply.content_range_start != Some(offset) {
            self.permanent_failure(st, "E_RANGE", &now)?;
            return Ok(0);
        }

        match reply.status {
            200 | 206 => self.apply_body(st, row, &partial_key, prefix, reply, &now),
            403 | 404 | 409 | 422 => {
                let reason = reason_from_body(reply.status, &reply.body);
                if reason == "E_RATE_LIMITED" {
                    // design §5：403 E_RATE_LIMITED 按暂时失败退避重试。
                    self.temporary_failure(st, &reason, &now)?;
                } else {
                    self.permanent_failure(st, &reason, &now)?;
                }
                Ok(0)
            }
            _ => {
                self.temporary_failure(st, &format!("E_HTTP_{}", reply.status), &now)?;
                Ok(0)
            }
        }
    }

    fn apply_body(
        &self,
        st: &mut DownloadState,
        row: &AttachmentRow,
        partial_key: &str,
        prefix: Vec<u8>,
        reply: BlobReply,
        now: &str,
    ) -> Result<u64> {
        let mut plain = if reply.status == 206 {
            prefix
        } else {
            Vec::new()
        };
        plain.extend_from_slice(&reply.body);

        if !reply.complete {
            // 连接中断：追加进 partial（密文格式），state 保持 pending。
            self.write_partial(partial_key, &row.content_hash, &plain)?;
            st.state = "pending".into();
            st.last_error = None;
            st.bytes_done = plain.len() as u64;
            st.next_retry_at = None;
            st.updated_at = now.to_string();
            self.save_state(st)?;
            return Ok(0);
        }

        let actual = sha256_hex(&plain);
        if actual != row.content_hash {
            let _ = self.files.remove_blob(partial_key);
            st.hash_attempts += 1;
            st.bytes_done = 0;
            st.last_error = Some(E_HASH_MISMATCH.into());
            if st.hash_attempts <= 2 {
                st.state = "pending".into();
                st.next_retry_at = Some(now.to_string());
            } else {
                st.state = "failed".into();
                st.next_retry_at = None;
            }
            st.updated_at = now.to_string();
            self.save_state(st)?;
            return Ok(0);
        }

        if row.is_internal {
            // 防御：internal 永不落盘（正常路径在 process 已分流）。
            self.permanent_failure(st, E_INTERNAL_ATTACHMENT, now)?;
            return Ok(0);
        }
        validate_storage_key(&row.storage_key)?;
        let encrypted = encrypt_attachment(self.key, &plain, &row.content_hash)?;
        self.files.put_blob_at(&row.storage_key, &encrypted)?;
        let _ = self.files.remove_blob(partial_key);
        self.put_cache(&row.content_hash, plain.len() as u64, now)?;

        st.state = "ready".into();
        st.last_error = None;
        st.bytes_done = plain.len() as u64;
        st.attempts = 0;
        st.next_retry_at = None;
        st.updated_at = now.to_string();
        self.save_state(st)?;
        Ok(plain.len() as u64)
    }

    fn backoff_ms(&self, attempts: u32) -> u64 {
        let shift = attempts.saturating_sub(1).min(6);
        let exp = self
            .cfg
            .base_backoff_ms
            .saturating_mul(1u64 << shift)
            .min(self.cfg.max_backoff_ms);
        let jitter = 0.8 + rand::random::<f64>() * 0.4; // ±20%
        ((exp as f64) * jitter).round() as u64
    }

    fn temporary_failure(&self, st: &mut DownloadState, reason: &str, now: &str) -> Result<()> {
        st.attempts += 1;
        st.last_error = Some(reason.to_string());
        if st.attempts >= self.cfg.max_attempts {
            st.state = "failed".into();
            st.next_retry_at = None;
        } else {
            st.state = "pending".into();
            let next =
                self.clock.now() + Duration::milliseconds(self.backoff_ms(st.attempts) as i64);
            st.next_retry_at = Some(iso(next));
        }
        st.updated_at = now.to_string();
        self.save_state(st)
    }

    fn permanent_failure(&self, st: &mut DownloadState, reason: &str, now: &str) -> Result<()> {
        st.state = "failed".into();
        st.last_error = Some(reason.to_string());
        st.next_retry_at = None;
        st.updated_at = now.to_string();
        self.save_state(st)
    }

    // ------------------------------------------------------------------
    // partial 分块加密（AES-256-GCM；AAD=hash|idx|offset）
    // ------------------------------------------------------------------

    fn partial_cipher(&self) -> Result<Aes256Gcm> {
        Aes256Gcm::new_from_slice(&self.key.0).map_err(|_| AppError::internal("AES 初始化失败"))
    }

    fn write_partial(&self, storage_key: &str, content_hash: &str, plain: &[u8]) -> Result<()> {
        let cipher = self.partial_cipher()?;
        let mut out = Vec::new();
        let mut offset = 0usize;
        let mut idx = 0u32;
        for chunk in plain.chunks(PARTIAL_CHUNK) {
            let mut nonce_bytes = [0u8; 12];
            rand::thread_rng().fill_bytes(&mut nonce_bytes);
            let aad = format!("{content_hash}|{idx}|{offset}");
            let ciphertext = cipher
                .encrypt(
                    Nonce::from_slice(&nonce_bytes),
                    Payload {
                        msg: chunk,
                        aad: aad.as_bytes(),
                    },
                )
                .map_err(|_| AppError::internal("partial 加密失败"))?;
            out.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
            out.extend_from_slice(&nonce_bytes);
            out.extend_from_slice(&ciphertext);
            offset += chunk.len();
            idx += 1;
        }
        self.files.put_blob_at(storage_key, &out)
    }

    fn read_partial(&self, storage_key: &str, content_hash: &str) -> Result<Vec<u8>> {
        if !self.files.exists(storage_key) {
            return Ok(Vec::new());
        }
        let raw = self.files.read_blob(storage_key)?;
        let cipher = self.partial_cipher()?;
        let mut out = Vec::with_capacity(raw.len());
        let mut pos = 0usize;
        let mut idx = 0u32;
        let mut offset = 0usize;
        while pos < raw.len() {
            if raw.len() - pos < 4 {
                return Err(AppError::conflict(format!(
                    "{E_BLOB_CORRUPT}：partial 头截断"
                )));
            }
            let len =
                u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]) as usize;
            pos += 4;
            let need = 12usize
                .checked_add(len)
                .and_then(|v| v.checked_add(16))
                .ok_or_else(|| AppError::conflict(format!("{E_BLOB_CORRUPT}：partial 长度溢出")))?;
            if raw.len() - pos < need {
                return Err(AppError::conflict(format!(
                    "{E_BLOB_CORRUPT}：partial 分块截断"
                )));
            }
            let nonce = &raw[pos..pos + 12];
            let ciphertext = &raw[pos + 12..pos + need];
            pos += need;
            let aad = format!("{content_hash}|{idx}|{offset}");
            let plain = cipher
                .decrypt(
                    Nonce::from_slice(nonce),
                    Payload {
                        msg: ciphertext,
                        aad: aad.as_bytes(),
                    },
                )
                .map_err(|_| AppError::conflict(format!("{E_BLOB_CORRUPT}：partial 解密失败")))?;
            if plain.len() != len {
                return Err(AppError::conflict(format!(
                    "{E_BLOB_CORRUPT}：partial 分块长度不符"
                )));
            }
            out.extend_from_slice(&plain);
            offset += len;
            idx += 1;
        }
        Ok(out)
    }

    // ------------------------------------------------------------------
    // 缓存索引 / 读取 / GC
    // ------------------------------------------------------------------

    fn put_cache(&self, content_hash: &str, size_bytes: u64, now: &str) -> Result<()> {
        let value = json!({"size_bytes": size_bytes, "last_used_at": now}).to_string();
        self.raw_set(&format!("{ATT_CACHE_PREFIX}{content_hash}"), &value, now)
    }

    fn touch_cache(&self, content_hash: &str, size_bytes: u64, now: &str) -> Result<()> {
        let key = format!("{ATT_CACHE_PREFIX}{content_hash}");
        if self.raw_get(&key)?.is_some() {
            self.put_cache(content_hash, size_bytes, now)?;
        }
        Ok(())
    }

    fn cache_entries(&self) -> Result<Vec<(String, u64, String)>> {
        let mut stmt = self
            .db
            .conn()
            .prepare("SELECT key, value FROM sync_state WHERE key LIKE 'att_cache:%'")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (key, value) = row?;
            let hash = key.trim_start_matches(ATT_CACHE_PREFIX).to_string();
            if let Ok(v) = serde_json::from_str::<Value>(&value) {
                let size = v.get("size_bytes").and_then(|x| x.as_u64()).unwrap_or(0);
                let used = v
                    .get("last_used_at")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                out.push((hash, size, used));
            }
        }
        Ok(out)
    }

    pub fn cached_bytes(&self) -> Result<u64> {
        Ok(self.cache_entries()?.iter().map(|(_, s, _)| *s).sum())
    }

    /// 读取普通附件缓存；internal 一律拒绝。密文被篡改时删除缓存并置 failed。
    pub fn read_cached(&self, attachment_id: &str) -> Result<Vec<u8>> {
        let row = self.load_row(attachment_id)?;
        if row.is_internal {
            return Err(AppError::denied(format!(
                "{E_INTERNAL_ATTACHMENT}：内部附件不落本地缓存，不能离线读取"
            )));
        }
        validate_storage_key(&row.storage_key)?;
        if !self.files.exists(&row.storage_key) {
            return Err(AppError::not_found(format!(
                "E_BLOB_MISSING：附件 {} 尚未缓存",
                row.attachment_id
            )));
        }
        let encrypted = self.files.read_blob(&row.storage_key)?;
        let plain = match decrypt_attachment(self.key, &encrypted, &row.content_hash) {
            Ok(plain) => plain,
            Err(_) => return Err(self.corrupt(attachment_id, &row)),
        };
        if sha256_hex(&plain) != row.content_hash {
            return Err(self.corrupt(attachment_id, &row));
        }
        let now = self.now_iso();
        self.touch_cache(&row.content_hash, row.size_bytes, &now)?;
        Ok(plain)
    }

    fn corrupt(&self, attachment_id: &str, row: &AttachmentRow) -> AppError {
        let _ = self.files.remove_blob(&row.storage_key);
        let _ = self.raw_set(
            &format!("{ATT_CACHE_PREFIX}{}", row.content_hash),
            "",
            &self.now_iso(),
        );
        let _ = self.db.conn().execute(
            "DELETE FROM sync_state WHERE key=?1",
            [format!("{ATT_CACHE_PREFIX}{}", row.content_hash)],
        );
        let now = self.now_iso();
        let mut st = self
            .load_state(attachment_id)
            .ok()
            .flatten()
            .unwrap_or_else(|| DownloadState::new(attachment_id, &row.content_hash, &now));
        st.state = "failed".into();
        st.last_error = Some(E_BLOB_CORRUPT.into());
        st.bytes_done = 0;
        st.next_retry_at = None;
        st.updated_at = now;
        let _ = self.save_state(&st);
        AppError::conflict(format!("{E_BLOB_CORRUPT}：附件缓存校验失败，已丢弃"))
    }

    /// 内部附件在线只读：GET 全量、内存校验 SHA-256 后返回，绝不写 Files/缓存/partial。
    pub fn read_internal_online(
        &self,
        attachment_id: &str,
        transport: &dyn AttachmentTransport,
    ) -> Result<Vec<u8>> {
        if self.actor.role != RoleCode::Admin {
            return Err(AppError::denied(format!(
                "{E_INTERNAL_ATTACHMENT}：内部附件仅 admin 可读"
            )));
        }
        if !transport.is_online() {
            return Err(AppError::denied(format!(
                "{E_NEED_ONLINE}：内部附件需联网在线读取"
            )));
        }
        let row = self.load_row(attachment_id)?;
        if !row.is_internal {
            return Err(AppError::validation(
                "E_INTERNAL_ATTACHMENT：该接口仅用于内部附件的在线只读",
            ));
        }
        let reply = transport
            .download(&row.attachment_id, None)
            .map_err(|_| AppError::denied(format!("{E_OFFLINE}：内部附件需联网在线读取")))?;
        if reply.status != 200 {
            let reason = reason_from_body(reply.status, &reply.body);
            return Err(status_error(reply.status, &reason));
        }
        if !reply.complete {
            return Err(AppError::conflict("E_PARTIAL：内部附件响应不完整"));
        }
        if sha256_hex(&reply.body) != row.content_hash {
            return Err(AppError::conflict(format!(
                "{E_HASH_MISMATCH}：内部附件在线内容校验失败"
            )));
        }
        Ok(reply.body)
    }

    /// GC：被 live 附件引用的 blob 绝不删除；未引用的按 `last_used_at` 清理并置 evicted。
    pub fn gc(&self, now: &str) -> Result<GcReport> {
        let mut entries = self.cache_entries()?;
        entries.sort_by(|a, b| a.2.cmp(&b.2));
        let mut report = GcReport::default();
        let mut referenced = 0u64;
        for (hash, size, _) in entries {
            let count: i64 = self.db.conn().query_row(
                "SELECT COUNT(*) FROM attachment WHERE content_hash=?1 AND deleted_at IS NULL",
                [&hash],
                |r| r.get(0),
            )?;
            if count > 0 {
                report.kept += 1;
                referenced += size;
                continue;
            }
            let storage_key: Option<String> = self
                .db
                .conn()
                .query_row(
                    "SELECT storage_key FROM attachment WHERE content_hash=?1
                     ORDER BY deleted_at IS NULL DESC, updated_at DESC LIMIT 1",
                    [&hash],
                    |r| r.get(0),
                )
                .optional()?;
            let key = storage_key.unwrap_or_else(|| crate::crypto::storage_key_for(&hash));
            if validate_storage_key(&key).is_ok() {
                let _ = self.files.remove_blob(&key);
            }
            self.db.conn().execute(
                "DELETE FROM sync_state WHERE key=?1",
                [format!("{ATT_CACHE_PREFIX}{hash}")],
            )?;
            for mut st in self.list_states()? {
                if st.content_hash == hash {
                    st.state = "evicted".into();
                    st.last_error = None;
                    st.bytes_done = 0;
                    st.next_retry_at = None;
                    st.updated_at = now.to_string();
                    self.save_state(&st)?;
                }
            }
            report.removed += 1;
        }
        report.bytes_after = referenced;
        report.quota_exceeded = report.bytes_after > self.cfg.cache_quota_bytes;
        Ok(report)
    }
}

fn reason_from_body(status: u16, body: &[u8]) -> String {
    if let Ok(value) = serde_json::from_slice::<Value>(body) {
        if let Some(reason) = value
            .get("details")
            .and_then(|d| d.get("reason"))
            .and_then(|v| v.as_str())
        {
            return reason.to_string();
        }
        if let Some(reason) = value.get("error").and_then(|v| v.as_str()) {
            return reason.to_string();
        }
    }
    match status {
        403 => "E_SCOPE".into(),
        404 => "E_NO_ATTACHMENT".into(),
        409 => "E_TOMBSTONED".into(),
        422 => "E_VALIDATION".into(),
        _ => format!("E_HTTP_{status}"),
    }
}

fn status_error(status: u16, reason: &str) -> AppError {
    match status {
        403 => AppError::denied(reason.to_string()),
        404 => AppError::not_found(reason.to_string()),
        409 | 422 => AppError::conflict(reason.to_string()),
        _ => AppError::internal(format!("附件下载失败（HTTP {status}）：{reason}")),
    }
}
