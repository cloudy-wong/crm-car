//! S9.B4 batch A：DrBackend 幂等/归档加密/GFS 保留/状态不刷审计/重试/失败保留旧快照。

use chrono::{DateTime, Datelike, Duration as ChronoDuration, Utc};
use crm_core::backup;
use crm_core::crypto::MasterKey;
use crm_core::foundation::{sha256_hex, AppError};
use crm_core::store::Db;
use crm_core::testkit::{fixture, test_key, FixtureActors};
use crm_core::ErrorCode;
use crm_server::dr::archive::{self, ArchiveHeader, BlobSidecar};
use crm_server::dr::backend::{BackendConfig, DrBackend, MemoryBackend, ObjectMeta, PutOutcome};
use crm_server::dr::config::DrConfig;
use crm_server::dr::DrStatus;
use crm_server::dr::{drill, keys, restore, retention, run, status};
use crm_server::state::{DrSettings, ServerState};
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use crm_core::foundation::parse_iso;
use crm_core::ports::MemoryFiles;
use crm_core::FixedClock;
use crm_server::auth as server_auth;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};
use tempfile::TempDir;
use tower::ServiceExt;

fn fixed_now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-14T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
}

fn make_config(dir: &TempDir, recipients: Vec<String>) -> (DrConfig, MasterKey) {
    let key = test_key();
    let db_path = dir.path().join("crm-test.db");
    let cfg = DrConfig {
        instance_id: "inst1".into(),
        data_dir: dir.path().join("data"),
        staging_dir: dir.path().join("staging"),
        db_path,
        app_version: "test-0.1".into(),
        backend: BackendConfig::Memory,
        recipients,
        capacity_bytes: Some(256 * 1024 * 1024 * 1024),
        min_free_bytes: 1024 * 1024,
        prune_enabled: true,
    };
    (cfg, key)
}

fn env() -> (Db, TempDir, DrConfig, MasterKey, String, String) {
    let (db, dir, _actors) = fixture().into_parts();
    let (id1, r1) = keys::generate_identity();
    let (id2, r2) = keys::generate_identity();
    let (cfg, key) = make_config(&dir, vec![r1, r2]);
    (db, dir, cfg, key, id1, id2)
}

fn put(be: &MemoryBackend, key: &str, value: &[u8]) {
    assert_eq!(
        be.put_if_absent(
            key,
            &mut Cursor::new(value.to_vec()),
            value.len() as u64,
            &sha256_hex(value)
        )
        .unwrap(),
        PutOutcome::Created
    );
}

fn write_identity(dir: &TempDir, name: &str, identity: &str) -> std::path::PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, identity).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    path
}

fn walk(path: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push(p);
            }
        }
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn s9_dr_put_if_absent_conflict() {
    let be = MemoryBackend::new();
    let one = b"one";
    put(&be, "inst1/x", one);
    // 正例：同 key 同 sha → ExistsSame
    assert_eq!(
        be.put_if_absent(
            "inst1/x",
            &mut Cursor::new(one.to_vec()),
            3,
            &sha256_hex(one)
        )
        .unwrap(),
        PutOutcome::ExistsSame
    );
    // 反例：同 key 不同 sha → Conflict E_DR_IMMUTABLE，且不覆盖
    let two = b"two";
    let err = be
        .put_if_absent(
            "inst1/x",
            &mut Cursor::new(two.to_vec()),
            3,
            &sha256_hex(two),
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Conflict);
    assert_eq!(crm_server::dr::reason_of(&err), Some("E_DR_IMMUTABLE"));
    assert_eq!(be.get_bytes("inst1/x").unwrap(), one.to_vec());
    // 反例：声明 sha 与实际内容不符 → 校验失败
    let err = be
        .put_if_absent(
            "inst1/y",
            &mut Cursor::new(two.to_vec()),
            3,
            &sha256_hex(one),
        )
        .unwrap_err();
    assert_eq!(crm_server::dr::reason_of(&err), Some("E_DR_VERIFY_FAILED"));
    // delete 不存在成功；删除后 head=None
    be.delete("inst1/missing").unwrap();
    be.delete("inst1/x").unwrap();
    assert!(be.head("inst1/x").unwrap().is_none());
}

#[test]
fn s9_dr_archive_encrypted() {
    let (_db, dir, cfg, key, id1, id2) = env();
    let be = MemoryBackend::new();
    let now = fixed_now();
    let out = run::run_backup(
        &cfg,
        &be,
        &key,
        now,
        run::RunKind::Slot,
        &run::SystemSleeper,
    )
    .unwrap();
    assert!(!out.skipped);
    let bytes = be.get_bytes(&out.archive_key).expect("archive object");
    // 反例：密文层无明文 SQLite / 主密钥 hex / identity secret
    assert!(!contains(&bytes, b"SQLite format 3"));
    assert!(!contains(&bytes, key.to_hex().as_bytes()));
    assert!(!contains(&bytes, id1.as_bytes()));
    assert!(!contains(&bytes, id2.as_bytes()));
    let header = archive::verify_envelope(&bytes, Some("inst1")).unwrap();
    assert_eq!(header.dr_key_fps.len(), 2);
    assert_eq!(header.blob_count, 0);
    // 无明文临时文件：staging 下文件不得含 SQLite 明文或主密钥
    let mut files = Vec::new();
    walk(&cfg.staging_dir, &mut files);
    for file in &files {
        let raw = std::fs::read(file).unwrap();
        assert!(
            !contains(&raw, b"SQLite format 3"),
            "明文 DB 临时文件：{}",
            file.display()
        );
        assert!(
            !contains(&raw, key.to_hex().as_bytes()),
            "临时文件泄露密钥：{}",
            file.display()
        );
    }
    // 正例：离线 identity 解密后 DB sha 与头一致、清单一致、tar entry 固定
    let id_path = write_identity(&dir, "id1.agekey", &id1);
    let extract_dir = dir.path().join("extract");
    let extracted = archive::decrypt_and_extract(&bytes, &id_path, "inst1", &extract_dir).unwrap();
    assert_eq!(extracted.header.db_sha256, sha256_hex(&extracted.db_enc));
    assert_eq!(extracted.db_enc.len() as u64, extracted.header.db_bytes);
    let manifest = backup::verify_backup(&extracted.db_path, &extracted.master_key).unwrap();
    assert_eq!(manifest, extracted.manifest.backup_manifest);
    let payload = archive::parse_envelope(&bytes).unwrap().payload;
    let tar_bytes = keys::decrypt_with_identity_file(&id_path, payload).unwrap();
    let mut tar = tar::Archive::new(Cursor::new(tar_bytes));
    let names: Vec<String> = tar
        .entries()
        .unwrap()
        .map(|e| e.unwrap().path().unwrap().to_string_lossy().to_string())
        .collect();
    assert_eq!(names, archive::TAR_ENTRIES.to_vec());
    // 反例：错误 identity → E_DR_DECRYPT（无输出）
    let (wrong_id, _) = keys::generate_identity();
    let id2_path = write_identity(&dir, "wrong.agekey", &wrong_id);
    let bad_dir = dir.path().join("extract-bad");
    let err = archive::decrypt_and_extract(&bytes, &id2_path, "inst1", &bad_dir)
        .err()
        .expect("错误 identity 不应解密成功");
    assert_eq!(crm_server::dr::reason_of(&err), Some("E_DR_DECRYPT"));
    assert!(!bad_dir.join("db.enc").exists());
}

#[test]
fn s9_dr_retention_gfs() {
    let (_db, dir, cfg, _key) = {
        let (db, dir, _a) = fixture().into_parts();
        let (id1, r1) = keys::generate_identity();
        let _ = id1;
        let (cfg, key) = make_config(&dir, vec![r1]);
        (db, dir, cfg, key)
    };
    let be = MemoryBackend::new();
    let now = fixed_now();
    // 192 个 hourly slot（8 天），每小时的 slot 唯一。
    for h in 1..=192i64 {
        let t = now - ChronoDuration::hours(h);
        let slot = t.format("%Y%m%dT%H%M").to_string();
        let key = cfg.archive_key("slot", &slot, t.date_naive());
        let sidecar = cfg.sidecar_key("slot", &slot, t.date_naive());
        be.put_direct(&key, b"archive".to_vec(), t);
        let body = serde_json::to_vec(&BlobSidecar {
            schema: 1,
            blobs: vec![archive::BlobRef {
                content_hash: format!("{:064x}", 1),
                ..Default::default()
            }],
            ..Default::default()
        })
        .unwrap();
        be.put_direct(&sidecar, body, t);
    }
    // 40 个 daily（最近 40 天）
    for d in 1..=40i64 {
        let t = now - ChronoDuration::days(d);
        let slot = t.format("%Y%m%d").to_string();
        let key = cfg.archive_key("daily", &slot, t.date_naive());
        let sidecar = cfg.sidecar_key("daily", &slot, t.date_naive());
        be.put_direct(&key, b"archive".to_vec(), t);
        let body = serde_json::to_vec(&BlobSidecar {
            schema: 1,
            blobs: vec![archive::BlobRef {
                content_hash: format!("{:064x}", 1),
                ..Default::default()
            }],
            ..Default::default()
        })
        .unwrap();
        be.put_direct(&sidecar, body, t);
    }
    // 13 个月度档（每月 1 日），最早一个应被 12 个月保留策略删除
    for m in 0..13i64 {
        let d =
            chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() - chrono::Months::new(m as u32);
        let t = d.and_hms_opt(2, 0, 0).unwrap().and_utc();
        let slot = d.format("%Y%m%d").to_string();
        let key = cfg.archive_key("daily", &slot, d);
        let sidecar = cfg.sidecar_key("daily", &slot, d);
        be.put_direct(&key, b"archive".to_vec(), t);
        let body = serde_json::to_vec(&BlobSidecar {
            schema: 1,
            blobs: vec![archive::BlobRef {
                content_hash: format!("{:064x}", 2),
                ..Default::default()
            }],
            ..Default::default()
        })
        .unwrap();
        be.put_direct(&sidecar, body, t);
    }
    // 刚生成的 daily：同一轮 prune 必须保留（最新 daily）
    let fresh_slot = now.format("%Y%m%d").to_string();
    let fresh_key = cfg.archive_key("daily", &fresh_slot, now.date_naive());
    let fresh_sidecar = cfg.sidecar_key("daily", &fresh_slot, now.date_naive());
    be.put_direct(&fresh_key, b"archive".to_vec(), now);
    be.put_direct(
        &fresh_sidecar,
        serde_json::to_vec(&BlobSidecar {
            schema: 1,
            blobs: vec![archive::BlobRef {
                content_hash: format!("{:064x}", 1),
                ..Default::default()
            }],
            ..Default::default()
        })
        .unwrap(),
        now,
    );
    let mut refs = Vec::new();
    for meta in be.list(&cfg.archive_prefix()).unwrap() {
        if let Some(r) = retention::parse_archive_key(&meta.key) {
            refs.push(r);
        }
    }
    let keep = retention::select_retained(&refs, now);
    let kept_slots = refs
        .iter()
        .filter(|r| r.kind == "slot" && keep.contains(&r.key))
        .count();
    let kept_daily = refs
        .iter()
        .filter(|r| r.kind == "daily" && keep.contains(&r.key))
        .count();
    assert_eq!(kept_slots, retention::HOURLY_KEEP_HOURS as usize);
    assert!(
        kept_daily >= retention::DAILY_KEEP,
        "daily keep={kept_daily}"
    );
    // 降序 = 最新优先：最新 30 个 daily 全在保留集，第 31 个最旧的不在。
    let mut dailies: Vec<&retention::ArchiveRef> =
        refs.iter().filter(|r| r.kind == "daily").collect();
    assert!(dailies.len() > retention::DAILY_KEEP + retention::MONTHLY_KEEP);
    dailies.sort_by(|a, b| b.date.cmp(&a.date));
    for r in dailies.iter().take(retention::DAILY_KEEP) {
        assert!(keep.contains(&r.key), "最新 daily 未被保留：{}", r.key);
    }
    let oldest_daily = dailies[retention::DAILY_KEEP].key.clone();
    assert!(
        !keep.contains(&oldest_daily),
        "第 {} 新的 daily 不应保留：{oldest_daily}",
        retention::DAILY_KEEP + 1
    );
    // 最新 12 个月档（每月 1 日）在保留集，第 13 个不在。
    let mut monthlies: Vec<&retention::ArchiveRef> = dailies
        .iter()
        .copied()
        .filter(|r| r.date.day() == 1)
        .collect();
    monthlies.sort_by(|a, b| b.date.cmp(&a.date));
    assert!(monthlies.len() >= retention::MONTHLY_KEEP + 1);
    for r in monthlies.iter().take(retention::MONTHLY_KEEP) {
        assert!(keep.contains(&r.key), "最新月档未保留：{}", r.key);
    }
    let old_monthly = monthlies[retention::MONTHLY_KEEP].key.clone();
    assert!(
        !keep.contains(&old_monthly),
        "第 13 个月档不应保留：{old_monthly}"
    );
    // 最老 slot / 最老月度档不在保留集
    let oldest_slot = refs
        .iter()
        .filter(|r| r.kind == "slot")
        .min_by_key(|r| r.date)
        .unwrap();
    assert!(!keep.contains(&oldest_slot.key));
    // blob 引用集：保留档案引用的 hash 不删；无引用且超 7d 才删；新的无引用保留
    let referenced = format!("{:064x}", 1);
    let unreferenced = format!("{:064x}", 9);
    let recent = format!("{:064x}", 8);
    let ref_key = format!(
        "inst1/blobs/{}/{}/{}",
        &referenced[..2],
        &referenced[2..4],
        referenced
    );
    let unref_key = format!(
        "inst1/blobs/{}/{}/{}",
        &unreferenced[..2],
        &unreferenced[2..4],
        unreferenced
    );
    let recent_key = format!("inst1/blobs/{}/{}/{}", &recent[..2], &recent[2..4], recent);
    be.put_direct(&ref_key, b"blob".to_vec(), now - ChronoDuration::days(60));
    be.put_direct(&unref_key, b"blob".to_vec(), now - ChronoDuration::days(60));
    be.put_direct(&recent_key, b"blob".to_vec(), now);
    let outcome = retention::prune(&cfg, &be, now).unwrap();
    assert!(outcome.warn.is_none(), "warn={:?}", outcome.warn);
    assert!(!outcome.deleted_archives.is_empty());
    assert!(be.head(&ref_key).unwrap().is_some(), "引用中 blob 不得删");
    assert!(be.head(&unref_key).unwrap().is_none(), "无引用超 7d 应删");
    assert!(be.head(&recent_key).unwrap().is_some(), "7d 宽限内不删");
    assert!(
        be.head(&fresh_key).unwrap().is_some(),
        "同轮 prune 不得删除刚生成的 daily"
    );
    for r in refs.iter().filter(|r| keep.contains(&r.key)) {
        assert!(
            be.head(&r.key).unwrap().is_some(),
            "保留归档被误删：{}",
            r.key
        );
    }
    // 反例：任一保留档案 sidecar 缺失 → 一律不删 + warn
    let missing = keep.iter().next().unwrap().clone();
    let sidecar = cfg.sidecar_key(
        retention::parse_archive_key(&missing)
            .unwrap()
            .kind
            .as_str(),
        &retention::parse_archive_key(&missing).unwrap().slot,
        retention::parse_archive_key(&missing)
            .unwrap()
            .date
            .date_naive(),
    );
    be.delete(&sidecar).unwrap();
    let before = be.keys().len();
    let outcome = retention::prune(&cfg, &be, now).unwrap();
    assert_eq!(outcome.warn.as_deref(), Some("E_DR_PRUNE_MANIFEST_MISSING"));
    assert!(outcome.deleted_archives.is_empty());
    assert_eq!(before, be.keys().len());
}

#[test]
fn s9_dr_status_no_audit_spam() {
    let (db, _dir, cfg, key, _id1, _id2) = env();
    let be = MemoryBackend::new();
    let now = fixed_now();
    let before: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM audit_log", [], |r| r.get(0))
        .unwrap();
    run::run_backup(
        &cfg,
        &be,
        &key,
        now,
        run::RunKind::Slot,
        &run::SystemSleeper,
    )
    .unwrap();
    let after: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM audit_log", [], |r| r.get(0))
        .unwrap();
    assert_eq!(before, after, "自动备份不得写 E19");
    let path = status::status_path(&cfg.data_dir);
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(!raw.contains(&key.to_hex()));
    assert!(!raw.contains("AGE-SECRET-KEY"));
    let parsed: status::DrStatus = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed.consecutive_failures, 0);
    assert_eq!(parsed.instance_id, "inst1");
    assert!(parsed.last_ok_at.is_some());
    assert!(!parsed.dr_key_fps.is_empty());
    assert!(parsed.master_key_fp.starts_with("sha256:"));
    assert!(
        !path.with_extension("json.tmp").exists(),
        "原子写不得留 tmp"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
    }
    // 反例：状态文件损坏 → E_DR_STATUS_CORRUPT；缺失 → E_DR_NO_STATUS
    std::fs::write(&path, b"{not-json").unwrap();
    let err = status::read_status(&path).unwrap_err();
    assert_eq!(crm_server::dr::reason_of(&err), Some("E_DR_STATUS_CORRUPT"));
    std::fs::remove_file(&path).unwrap();
    let err = status::read_status(&path).unwrap_err();
    assert_eq!(crm_server::dr::reason_of(&err), Some("E_DR_NO_STATUS"));
}

struct Flaky {
    inner: MemoryBackend,
    remaining: AtomicUsize,
}

impl Flaky {
    fn new(fail_n: usize) -> Self {
        Flaky {
            inner: MemoryBackend::new(),
            remaining: AtomicUsize::new(fail_n),
        }
    }
}

impl DrBackend for Flaky {
    fn put_if_absent(
        &self,
        key: &str,
        body: &mut dyn std::io::Read,
        len: u64,
        sha256: &str,
    ) -> Result<PutOutcome, AppError> {
        if self
            .remaining
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |v| v.checked_sub(1))
            .is_ok()
        {
            return Err(crm_server::dr::dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                "注入的瞬时失败",
            ));
        }
        self.inner.put_if_absent(key, body, len, sha256)
    }
    fn get(&self, key: &str, out: &mut dyn std::io::Write) -> Result<ObjectMeta, AppError> {
        self.inner.get(key, out)
    }
    fn head(&self, key: &str) -> Result<Option<ObjectMeta>, AppError> {
        self.inner.head(key)
    }
    fn list(&self, prefix: &str) -> Result<Vec<ObjectMeta>, AppError> {
        self.inner.list(prefix)
    }
    fn delete(&self, key: &str) -> Result<(), AppError> {
        self.inner.delete(key)
    }
    fn name(&self) -> &'static str {
        "flaky"
    }
}

struct Recorder {
    sleeps: Mutex<Vec<Duration>>,
}

impl Recorder {
    fn new() -> Self {
        Recorder {
            sleeps: Mutex::new(Vec::new()),
        }
    }
}

impl run::Sleeper for Recorder {
    fn sleep(&self, duration: Duration) {
        self.sleeps.lock().unwrap().push(duration);
    }
}

#[test]
fn s9_dr_retry_backoff_no_dup() {
    let (_db, _dir, cfg, key, _id1, _id2) = env();
    let now = fixed_now();
    let be = Flaky::new(2);
    let rec = Recorder::new();
    let out = run::run_backup(&cfg, &be, &key, now, run::RunKind::Slot, &rec).unwrap();
    assert!(!out.skipped);
    assert_eq!(
        *rec.sleeps.lock().unwrap(),
        vec![Duration::from_secs(1), Duration::from_secs(5)]
    );
    let archives: Vec<_> = be
        .inner
        .keys()
        .into_iter()
        .filter(|k| k.ends_with(".crmdr"))
        .collect();
    assert_eq!(archives.len(), 1, "重试后对象只 1 份");
    // 同 slot 幂等：再次运行 skipped，不产生第二份对象
    let rec2 = Recorder::new();
    let again = run::run_backup(&cfg, &be, &key, now, run::RunKind::Slot, &rec2).unwrap();
    assert!(again.skipped);
    assert!(rec2.sleeps.lock().unwrap().is_empty());
    assert_eq!(
        be.inner
            .keys()
            .iter()
            .filter(|k| k.ends_with(".crmdr"))
            .count(),
        1
    );
    // 3 次失败 → 1/5/30 退避后第 4 次成功（不产生重复）
    let be2 = Flaky::new(3);
    let rec3 = Recorder::new();
    let out = run::run_backup(&cfg, &be2, &key, now, run::RunKind::Daily, &rec3).unwrap();
    assert!(!out.skipped);
    assert_eq!(
        *rec3.sleeps.lock().unwrap(),
        vec![
            Duration::from_secs(1),
            Duration::from_secs(5),
            Duration::from_secs(30)
        ]
    );
}

#[test]
fn s9_dr_failure_keeps_old_snapshot() {
    let (db, _dir, cfg, key, _id1, _id2) = env();
    let be = Flaky::new(1000);
    let now = fixed_now();
    // 预置旧归档 + 过期归档（若发生 prune 会被删）
    let old_t = now - ChronoDuration::minutes(15);
    let old_slot = old_t.format("%Y%m%dT%H%M").to_string();
    let old_key = cfg.archive_key("slot", &old_slot, old_t.date_naive());
    be.inner
        .put_direct(&old_key, b"old-archive".to_vec(), old_t);
    let expired_t = now - ChronoDuration::days(45);
    let expired_slot = expired_t.format("%Y%m%dT%H%M").to_string();
    let expired_key = cfg.archive_key("slot", &expired_slot, expired_t.date_naive());
    be.inner
        .put_direct(&expired_key, b"expired-archive".to_vec(), expired_t);
    let sidecar = cfg.sidecar_key("slot", &expired_slot, expired_t.date_naive());
    be.inner.put_direct(
        &sidecar,
        serde_json::to_vec(&BlobSidecar {
            schema: 1,
            ..Default::default()
        })
        .unwrap(),
        expired_t,
    );
    let before_epoch: i64 = db
        .conn()
        .query_row(
            "SELECT value FROM blob_meta WHERE key='last_backup_epoch'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let rec = Recorder::new();
    let err = run::run_backup(&cfg, &be, &key, now, run::RunKind::Slot, &rec).unwrap_err();
    assert_eq!(
        crm_server::dr::reason_of(&err),
        Some("E_DR_BACKEND_UNAVAILABLE")
    );
    // 旧归档/旧 epoch 保留，未 prune
    assert_eq!(
        be.inner.get_bytes(&old_key).unwrap(),
        b"old-archive".to_vec()
    );
    assert!(
        be.inner.head(&expired_key).unwrap().is_some(),
        "失败时不得 prune"
    );
    let after_epoch: i64 = db
        .conn()
        .query_row(
            "SELECT value FROM blob_meta WHERE key='last_backup_epoch'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(before_epoch, after_epoch);
    // status: failed/at_risk、连续失败 1、无密钥
    let st = status::read_status(&status::status_path(&cfg.data_dir)).unwrap();
    assert_eq!(st.consecutive_failures, 1);
    assert_eq!(st.rpo_state, "at_risk");
    assert!(st
        .last_error
        .as_deref()
        .unwrap_or("")
        .contains("E_DR_BACKEND_UNAVAILABLE"));
    let raw = std::fs::read_to_string(status::status_path(&cfg.data_dir)).unwrap();
    assert!(!raw.contains(&key.to_hex()));
    // 新 slot 归档不存在（失败不产生半成品）
    let new_slot = now.format("%Y%m%dT%H%M").to_string();
    let new_key = cfg.archive_key("slot", &new_slot, now.date_naive());
    assert!(be.inner.head(&new_key).unwrap().is_none());
}

// ---------------------------------------------------------------------------
// batch B：8 段恢复 / HTTP 状态与触发 / 阈值 / 恢复失败反例
// ---------------------------------------------------------------------------

fn dr_settings(dir: &TempDir) -> DrSettings {
    let data = dir.path().join("dr-data");
    let _ = std::fs::create_dir_all(&data);
    DrSettings {
        enabled: true,
        config_path: Some(dir.path().join("dr.toml")),
        instance_id: Some("inst1".into()),
        data_dir: Some(data),
        staging_dir: Some(dir.path().join("dr-staging")),
    }
}

struct DrCtx {
    router: Router,
    state: ServerState,
    actors: FixtureActors,
    dir: TempDir,
}

fn password_hash() -> String {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| server_auth::hash_password("Passw0rd!123").unwrap())
        .clone()
}

fn dr_ctx(settings: DrSettings) -> DrCtx {
    let (db, dir, actors) = fixture().into_parts();
    let hash = password_hash();
    for id in [
        &actors.admin.user_id,
        &actors.rep.user_id,
        &actors.viewer.user_id,
    ] {
        db.conn()
            .execute(
                "UPDATE user SET password_hash=?2, must_change_pwd=0 WHERE id=?1",
                rusqlite::params![id.as_str(), hash],
            )
            .unwrap();
    }
    let clock = Arc::new(FixedClock::new(parse_iso(&actors.now).unwrap()));
    let state =
        ServerState::new(db, Arc::new(MemoryFiles::new()), test_key(), clock).with_dr(settings);
    let router = crm_server::router(state.clone());
    DrCtx {
        router,
        state,
        actors,
        dir,
    }
}

async fn dr_call(
    ctx: &DrCtx,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    let body = match body {
        Some(v) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(serde_json::to_vec(&v).unwrap())
        }
        None => Body::empty(),
    };
    let res = ctx
        .router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn dr_login(ctx: &DrCtx, login: &str) -> String {
    let (status, body) = dr_call(
        ctx,
        Method::POST,
        "/auth/login",
        None,
        Some(json!({"login": login, "password": "Passw0rd!123"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "login {login}: {body}");
    body["access_token"].as_str().unwrap().to_string()
}

#[test]
fn s9_dr_restore_drill_local() {
    let out = TempDir::new().unwrap();
    let opts = drill::DrillOptions {
        out_dir: out.path().to_path_buf(),
        ..Default::default()
    };
    let summary = drill::run_local(&opts).unwrap();
    assert_eq!(summary["ok"], true, "{summary}");
    let value: Value =
        serde_json::from_slice(&std::fs::read(out.path().join("drill-local.json")).unwrap())
            .unwrap();
    let ids: Vec<&str> = value["segment_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(ids, ["S1", "S2", "S3", "S4", "S5", "S6", "S7", "S8"]);
    assert_eq!(value["segment_count"], 8);
    assert_eq!(value["manifest_match"], true);
    assert_eq!(value["degraded"], false);
    assert_eq!(value["target_mode"], "600", "恢复库必须 0600");
    assert_eq!(value["marker_exists"], true);
    assert_eq!(value["report_json_exists"], true);
    assert_eq!(value["plaintext_temp_files"], json!([]));
    let total = value["total_ms"].as_u64().unwrap();
    assert!(
        total <= 44 * 60 * 1000,
        "8 段总时长超出 44min 预算：{total}ms"
    );
    assert_eq!(value["rto"]["within_budget"], true);
    assert_eq!(value["rto"]["within_target"], true);
}

#[tokio::test]
async fn s9_dr_status_endpoint() {
    // 未配置 → 422 E_DR_NOT_CONFIGURED
    let unconfigured = dr_ctx(DrSettings::default());
    let admin = dr_login(&unconfigured, "admin").await;
    let (status, body) = dr_call(
        &unconfigured,
        Method::GET,
        "/admin/dr/status",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["details"]["reason"], "E_DR_NOT_CONFIGURED");

    // 已配置 + 有状态文件
    let ctx = dr_ctx(dr_settings(&unconfigured.dir));
    let admin = dr_login(&ctx, "admin").await;
    let rep = dr_login(&ctx, "rep").await;
    let data_dir = ctx.state.dr.data_dir.clone().unwrap();
    let st = DrStatus::new("inst1", "memory");
    status::write_status(&status::status_path(&data_dir), &st).unwrap();
    let (status, body) = dr_call(&ctx, Method::GET, "/admin/dr/status", Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"]["instance_id"], "inst1");
    assert!(body["status"]["level"].is_string());
    assert!(body["status"]["stale_secs"].is_u64());
    let raw = serde_json::to_string(&body).unwrap();
    assert!(
        !raw.contains("000102030405060708090a0b0c0d0e0f"),
        "状态响应不得含主密钥：{raw}"
    );

    // 非 admin → 403 DENIED + E_DR_FORBIDDEN，且不泄露状态
    let (status, body) = dr_call(&ctx, Method::GET, "/admin/dr/status", Some(&rep), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["details"]["reason"], "E_DR_FORBIDDEN");
    assert_eq!(body["error"], "DENIED");
    let raw = serde_json::to_string(&body).unwrap();
    assert!(!raw.contains("inst1") && !raw.contains("level"), "{raw}");

    // 缺失 → 404 E_DR_NO_STATUS
    std::fs::remove_file(status::status_path(&data_dir)).unwrap();
    let (status, body) = dr_call(&ctx, Method::GET, "/admin/dr/status", Some(&admin), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["details"]["reason"], "E_DR_NO_STATUS");

    // 损坏 → 500 E_DR_STATUS_CORRUPT
    std::fs::write(status::status_path(&data_dir), b"{not json").unwrap();
    let (status, body) = dr_call(&ctx, Method::GET, "/admin/dr/status", Some(&admin), None).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(body["details"]["reason"], "E_DR_STATUS_CORRUPT");

    // POST /run → 202；重复 → 409 E_DR_RUN_PENDING
    let (status, body) = dr_call(&ctx, Method::POST, "/admin/dr/run", Some(&admin), None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let request = data_dir.join("dr-run.request");
    assert!(request.exists(), "必须原子写 dr-run.request");
    let (status, body) = dr_call(&ctx, Method::POST, "/admin/dr/run", Some(&admin), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["details"]["reason"], "E_DR_RUN_PENDING");
    // 非 admin 触发同样 403，且不创建/消费请求
    std::fs::remove_file(&request).unwrap();
    let (status, body) = dr_call(&ctx, Method::POST, "/admin/dr/run", Some(&rep), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["details"]["reason"], "E_DR_FORBIDDEN");
    assert!(!request.exists());
}

#[test]
fn s9_dr_stale_levels() {
    let now = fixed_now();
    let mut st = DrStatus::new("inst1", "memory");
    st.last_ok_at = Some((now - ChronoDuration::minutes(31)).to_rfc3339());
    assert_eq!(status::view(st.clone(), now).level, "warn");
    st.last_ok_at = Some((now - ChronoDuration::minutes(61)).to_rfc3339());
    assert_eq!(status::view(st.clone(), now).level, "critical");

    // RPO 违约口径：>15min+T(90s) 即 breach，不是等 45min。
    st.last_ok_at = Some((now - ChronoDuration::seconds(980)).to_rfc3339());
    assert_ne!(status::view(st.clone(), now).status.rpo_state, "breach");
    st.last_ok_at = Some((now - ChronoDuration::seconds(1000)).to_rfc3339());
    let v = status::view(st.clone(), now);
    assert_eq!(v.status.rpo_state, "breach");
    // breach 通过 >30min warn 暴露；>60min 才 critical（阈值独立于 RPO 口径）。
    assert_eq!(v.level, "warn");

    // 首次失败置 at_risk 后，超过阈值仍必须升级 breach；未超阈值保留 at_risk。
    st.rpo_state = "at_risk".into();
    st.last_ok_at = Some((now - ChronoDuration::seconds(1000)).to_rfc3339());
    assert_eq!(status::view(st.clone(), now).status.rpo_state, "breach");
    st.last_ok_at = Some((now - ChronoDuration::seconds(60)).to_rfc3339());
    assert_eq!(status::view(st.clone(), now).status.rpo_state, "at_risk");
    // 成功运行写回 ok 后，breach 回落 ok。
    st.rpo_state = "ok".into();
    st.last_ok_at = Some(now.to_rfc3339());
    assert_eq!(status::view(st.clone(), now).status.rpo_state, "ok");

    // 连续 3 次失败 → critical
    st.last_ok_at = Some(now.to_rfc3339());
    st.rpo_state = "ok".into();
    st.consecutive_failures = 2;
    assert_eq!(status::view(st.clone(), now).level, "warn");
    st.consecutive_failures = 3;
    assert_eq!(status::view(st.clone(), now).level, "critical");

    // 空间 <20% → critical；正好 20% 不触发
    st.consecutive_failures = 0;
    st.capacity_bytes = 1000;
    st.available_bytes = 199;
    assert_eq!(status::view(st.clone(), now).level, "critical");
    st.available_bytes = 200;
    assert_eq!(status::view(st.clone(), now).level, "ok");

    // 密文校验失败 → critical；drain 分级
    st.cipher_verify_failed = true;
    assert_eq!(status::view(st.clone(), now).level, "critical");
    st.cipher_verify_failed = false;
    st.estimated_drain_secs = 901;
    assert_eq!(status::view(st.clone(), now).level, "warn");
    st.estimated_drain_secs = 1801;
    assert_eq!(status::view(st.clone(), now).level, "critical");
}

fn build_archive(
    dir: &TempDir,
    cfg: &DrConfig,
    key: &MasterKey,
    master_for_escrow: &MasterKey,
) -> Vec<u8> {
    let db = Db::open(&cfg.db_path, key).unwrap();
    let manifest = backup::manifest(db.conn()).unwrap();
    let snapshot = dir.path().join(format!(
        "snapshot-{}-{}.db",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    backup::backup_to(&db, &snapshot).unwrap();
    let db_enc = std::fs::read(&snapshot).unwrap();
    let (sidecar, sidecar_json) =
        archive::sidecar_from_snapshot(&db, &cfg.instance_id, "archive-1", "slot-1", "slot")
            .unwrap();
    let header = ArchiveHeader {
        archive_id: "archive-1".into(),
        instance_id: cfg.instance_id.clone(),
        slot: "slot-1".into(),
        kind: "slot".into(),
        created_at: Utc::now().to_rfc3339(),
        schema_version: manifest.schema_version,
        app_version: cfg.app_version.clone(),
        dr_key_fps: keys::recipients_fps(&cfg.recipients),
        master_key_fp: keys::master_key_fp(master_for_escrow),
        db_sha256: crm_core::foundation::sha256_hex(&db_enc),
        db_bytes: db_enc.len() as u64,
        blob_manifest_sha256: crm_core::foundation::sha256_hex(&sidecar_json),
        blob_epoch: sidecar.blob_epoch,
        blob_count: sidecar.blob_count,
        blob_bytes: sidecar.blob_bytes,
    };
    let escrow = archive::escrow_master_key(master_for_escrow, &cfg.recipients).unwrap();
    archive::build_archive(
        &header,
        &manifest,
        &db_enc,
        &sidecar_json,
        &escrow,
        &cfg.recipients,
    )
    .unwrap()
}

fn reason(err: &AppError) -> &str {
    crm_server::dr::reason_of(err).unwrap_or("E_DR_UNKNOWN")
}

#[test]
fn s9_dr_restore_failures() {
    let (db, dir, _actors) = fixture().into_parts();
    let (id1, r1) = keys::generate_identity();
    let (cfg, key) = make_config(&dir, vec![r1]);
    let identity = write_identity(&dir, "identity.agekey", &id1);
    let bytes = build_archive(&dir, &cfg, &key, &key);
    drop(db);

    // verify --identity：密文层 + 明文层（解密后 verify_backup 清单比对）
    let verified = restore::verify_archive(&cfg, &identity, "archive-1", &bytes).unwrap();
    assert_eq!(verified["ciphertext"]["ok"], true);
    assert_eq!(verified["ciphertext"]["instance_match"], true);
    assert_eq!(verified["plaintext"]["ok"], true);
    assert_eq!(verified["plaintext"]["manifest_match"], true);

    // 错误 identity → E_DR_DECRYPT，不产生恢复库
    let (id2, _) = keys::generate_identity();
    let wrong_identity = write_identity(&dir, "wrong.agekey", &id2);
    let target = dir.path().join("r-wrong").join("crm.db");
    let err = restore::restore_archive(&cfg, &wrong_identity, "a", &bytes, &target).unwrap_err();
    assert_eq!(reason(&err), "E_DR_DECRYPT");
    assert!(!target.exists());

    // instance 不匹配 → E_DR_INSTANCE_MISMATCH
    let mut other = cfg.clone();
    other.instance_id = "other-inst".into();
    let target = dir.path().join("r-inst").join("crm.db");
    let err = restore::restore_archive(&other, &identity, "a", &bytes, &target).unwrap_err();
    assert_eq!(reason(&err), "E_DR_INSTANCE_MISMATCH");
    assert!(!target.exists());

    // 截断 → E_DR_TRUNCATED / E_DR_DECRYPT，不产生恢复库
    let target = dir.path().join("r-trunc").join("crm.db");
    let truncated = &bytes[..bytes.len() - 10];
    let err = restore::restore_archive(&cfg, &identity, "a", truncated, &target).unwrap_err();
    assert!(
        matches!(reason(&err), "E_DR_TRUNCATED" | "E_DR_DECRYPT"),
        "{}",
        reason(&err)
    );
    assert!(!target.exists());

    // escrow 的 M 与 db.enc 不匹配 → E_DR_KEY_MISMATCH
    let wrong_master = MasterKey::generate();
    let mismatch = build_archive(&dir, &cfg, &key, &wrong_master);
    let target = dir.path().join("r-mismatch").join("crm.db");
    let err = restore::restore_archive(&cfg, &identity, "a", &mismatch, &target).unwrap_err();
    assert_eq!(reason(&err), "E_DR_KEY_MISMATCH");
    assert!(!target.exists());

    // 目标已存在 → 拒绝且内容不变
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, b"keep-me").unwrap();
    let err = restore::restore_archive(&cfg, &identity, "a", &bytes, &target).unwrap_err();
    assert_eq!(reason(&err), "E_DR_RESTORE_EXISTS");
    assert_eq!(std::fs::read(&target).unwrap(), b"keep-me");
}

#[test]
fn s9_dr_cli_contract() {
    use std::process::Command;
    let dir = TempDir::new().unwrap();
    let (_, r1) = keys::generate_identity();
    let db_path = dir.path().join("crm.db");
    let _ = std::fs::File::create(&db_path).unwrap();
    let config = dir.path().join("dr.toml");
    std::fs::write(
        &config,
        format!(
            "instance_id = cli-inst\ndata_dir = {}\nstaging_dir = {}\ndb_path = {}\nrecipient = {r1}\n",
            dir.path().join("data").display(),
            dir.path().join("staging").display(),
            db_path.display()
        ),
    )
    .unwrap();
    let bin = env!("CARGO_BIN_EXE_crm-dr");
    let target = dir.path().join("restored.db");

    // 无 identity → exit 2 E_DR_IDENTITY_REQUIRED（服务器常驻进程不自动解密）
    let out = Command::new(bin)
        .args(["restore", "--config"])
        .arg(&config)
        .args(["--target"])
        .arg(&target)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("E_DR_IDENTITY_REQUIRED"), "{stderr}");
    assert!(!target.exists());

    // verify 密文层：截断归档 exit 2 E_DR_TRUNCATED（不产生明文/恢复库）
    let identity = write_identity(
        &dir,
        "cli-identity.agekey",
        "placeholder-identity-not-a-real-key",
    );
    let archive = dir.path().join("short.crmdr");
    std::fs::write(&archive, b"CRMDR1").unwrap();
    let out = Command::new(bin)
        .args(["verify", "--config"])
        .arg(&config)
        .args(["--identity"])
        .arg(&identity)
        .args(["--archive"])
        .arg(&archive)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("E_DR_TRUNCATED"), "{stderr}");

    // blob-fetch --missing：缺恢复报告 → exit 2；有报告 → 按 missing 清单补传并复核
    let out = Command::new(bin)
        .args(["blob-fetch", "--config"])
        .arg(&config)
        .args(["--identity"])
        .arg(&identity)
        .arg("--missing")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("E_DR_NO_RESTORE_REPORT"));

    let data_dir = dir.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let hash = "ab".repeat(32);
    std::fs::write(
        data_dir.join(restore::REPORT_FILE),
        serde_json::to_vec(&json!({
            "missing_blobs": [{
                "content_hash": hash,
                "storage_key": format!("blobs/{}/{}/{}", &hash[..2], &hash[2..4], hash),
                "size": 3
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let out = Command::new(bin)
        .args(["blob-fetch", "--config"])
        .arg(&config)
        .args(["--identity"])
        .arg(&identity)
        .arg("--missing")
        .args(["--blob-root"])
        .arg(dir.path().join("blobs"))
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"missing\":1"), "{stdout}");
}

struct SidecarThenArchiveFail {
    inner: MemoryBackend,
    archive_failures: AtomicUsize,
    sidecar_exists_same: AtomicUsize,
}

impl SidecarThenArchiveFail {
    fn new(archive_failures: usize) -> Self {
        SidecarThenArchiveFail {
            inner: MemoryBackend::new(),
            archive_failures: AtomicUsize::new(archive_failures),
            sidecar_exists_same: AtomicUsize::new(0),
        }
    }
}

impl DrBackend for SidecarThenArchiveFail {
    fn put_if_absent(
        &self,
        key: &str,
        body: &mut dyn std::io::Read,
        len: u64,
        sha256: &str,
    ) -> Result<PutOutcome, AppError> {
        if key.ends_with(".crmdr")
            && self
                .archive_failures
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |v| v.checked_sub(1))
                .is_ok()
        {
            return Err(crm_server::dr::dr_error(
                ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                "注入：归档上传失败",
            ));
        }
        let outcome = self.inner.put_if_absent(key, body, len, sha256)?;
        if key.contains(".blobs.json") && outcome == PutOutcome::ExistsSame {
            self.sidecar_exists_same.fetch_add(1, Ordering::SeqCst);
        }
        Ok(outcome)
    }
    fn get(&self, key: &str, out: &mut dyn std::io::Write) -> Result<ObjectMeta, AppError> {
        self.inner.get(key, out)
    }
    fn head(&self, key: &str) -> Result<Option<ObjectMeta>, AppError> {
        self.inner.head(key)
    }
    fn list(&self, prefix: &str) -> Result<Vec<ObjectMeta>, AppError> {
        self.inner.list(prefix)
    }
    fn delete(&self, key: &str) -> Result<(), AppError> {
        self.inner.delete(key)
    }
    fn name(&self) -> &'static str {
        "sidecar-then-archive-fail"
    }
}

#[test]
fn s9_dr_sidecar_retry_no_immutable() {
    let (_db, _dir, cfg, key, _id1, _id2) = env();
    let now = fixed_now();
    // sidecar 先成功，归档连续 4 次失败（初始 + 3 次退避）；第二轮必须同 slot 补传成功。
    let be = SidecarThenArchiveFail::new(4);
    let rec = Recorder::new();
    let err = run::run_backup(&cfg, &be, &key, now, run::RunKind::Slot, &rec)
        .expect_err("归档上传失败必须返回错误");
    assert_eq!(
        crm_server::dr::reason_of(&err),
        Some("E_DR_BACKEND_UNAVAILABLE")
    );
    assert_eq!(
        be.inner
            .keys()
            .iter()
            .filter(|k| k.contains(".blobs.json"))
            .count(),
        1,
        "sidecar 应已发布"
    );
    assert_eq!(
        be.inner
            .keys()
            .iter()
            .filter(|k| k.ends_with(".crmdr"))
            .count(),
        0,
        "归档未发布"
    );

    // 第二轮：侧车已存在（ExistsSame），归档 put 成功；不出现 E_DR_IMMUTABLE。
    let rec2 = Recorder::new();
    let out = run::run_backup(&cfg, &be, &key, now, run::RunKind::Slot, &rec2)
        .expect("同 slot 重跑必须成功（含 sidecar 已存在路径）");
    assert!(!out.skipped);
    assert_eq!(
        be.sidecar_exists_same.load(Ordering::SeqCst),
        1,
        "必须真实走到 sidecar ExistsSame 路径"
    );
    assert_eq!(
        be.inner
            .keys()
            .iter()
            .filter(|k| k.ends_with(".crmdr"))
            .count(),
        1
    );
    assert_eq!(
        be.inner
            .keys()
            .iter()
            .filter(|k| k.contains(".blobs.json"))
            .count(),
        1
    );

    // 第三轮：归档已存在 → skipped，不产生第二份对象。
    let rec3 = Recorder::new();
    let again = run::run_backup(&cfg, &be, &key, now, run::RunKind::Slot, &rec3).unwrap();
    assert!(again.skipped);
    assert!(rec3.sleeps.lock().unwrap().is_empty());
    assert_eq!(
        be.inner
            .keys()
            .iter()
            .filter(|k| k.ends_with(".crmdr"))
            .count(),
        1
    );
}

#[test]
fn s9_dr_blob_pending_no_prune() {
    let (db, _dir, cfg, key, _id1, _id2) = env();
    let now = fixed_now();
    let hash = format!("{:064x}", 7);
    let storage = format!("blobs/{}/{}/{}", &hash[..2], &hash[2..4], hash);
    db.conn()
        .execute(
            "INSERT INTO blob (id,tenant_id,visibility,content_hash,size_bytes,chunk_size,
                chunk_count,storage_key,storage_kind,encryption,key_id,cek_wrap,cek_nonce,kek_id,
                state,ref_count,epoch,created_at,completed_at)
             VALUES ('blob-pending','default','normal',?1,3,4194304,1,?2,'local_blob',
                'aes-256-gcm-v0','legacy',NULL,NULL,NULL,'complete',1,1,?3,?3)",
            rusqlite::params![hash, storage, now.to_rfc3339()],
        )
        .unwrap();
    // 预置一份 100 天前的可删归档；blob_pending 时本轮不得 prune。
    let be = MemoryBackend::new();
    let old_date = now.date_naive() - ChronoDuration::days(100);
    let old_slot = old_date.format("%Y%m%d").to_string();
    let old_key = cfg.archive_key("daily", &old_slot, old_date);
    let old_sidecar = cfg.sidecar_key("daily", &old_slot, old_date);
    be.put_direct(
        &old_key,
        b"archive".to_vec(),
        now - ChronoDuration::days(100),
    );
    be.put_direct(
        &old_sidecar,
        serde_json::to_vec(&BlobSidecar {
            schema: 1,
            blobs: vec![archive::BlobRef {
                content_hash: hash.clone(),
                ..Default::default()
            }],
            ..Default::default()
        })
        .unwrap(),
        now - ChronoDuration::days(100),
    );
    let out = run::run_backup(&cfg, &be, &key, now, run::RunKind::Slot, &Recorder::new()).unwrap();
    assert!(out.blob_pending, "本地缺 blob 文件必须标 pending");
    assert!(
        be.head(&old_key).unwrap().is_some(),
        "blob_pending 时禁止 prune，旧归档必须保留"
    );
    let status = status::read_status(&status::status_path(&cfg.data_dir)).unwrap();
    assert!(status.blob_pending);
    assert_eq!(
        status.rpo_state, "ok",
        "DB 归档成功但附件积压：RPO_db 仍 ok"
    );
}

#[test]
fn s9_dr_recover_and_flock() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;
    let dir = TempDir::new().unwrap();
    let bin = env!("CARGO_BIN_EXE_crm-dr");
    let keys_dir = dir.path().join("keys");
    let passphrase = "CORRECT-RECOVERY-CODE-1234";
    let out = Command::new(bin)
        .args(["keygen", "--offline", "--out-dir"])
        .arg(&keys_dir)
        .args(["--recovery-code", passphrase])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("AGE-SECRET-KEY"), "不得打印 identity");
    let identity = std::fs::read(keys_dir.join("dr-identity.agekey")).unwrap();

    // 错误口令 → exit 2 E_DR_RECOVERY_DENIED，不落 identity
    let wrong_out = keys_dir.join("wrong.agekey");
    let out = Command::new(bin)
        .args(["recover", "--recovery"])
        .arg(keys_dir.join("dr-recovery.json"))
        .args(["--passphrase", "WRONG-RECOVERY-CODE-9999", "--out"])
        .arg(&wrong_out)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("E_DR_RECOVERY_DENIED"));
    assert!(!wrong_out.exists());

    // 正确口令 → identity 往返一致且 0600
    let restored = keys_dir.join("restored.agekey");
    let out = Command::new(bin)
        .args(["recover", "--recovery"])
        .arg(keys_dir.join("dr-recovery.json"))
        .args(["--passphrase", passphrase, "--out"])
        .arg(&restored)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&restored).unwrap(), identity);
    let mode = std::fs::metadata(&restored).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);

    // DR-22：锁被占用时 backup 退出 3，且不触库。
    let data = dir.path().join("lock-data");
    std::fs::create_dir_all(&data).unwrap();
    let lock = data.join("dr.lock");
    std::fs::File::create(&lock).unwrap();
    let mut holder = Command::new("flock")
        .arg("-x")
        .arg(&lock)
        .args(["sleep", "5"])
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let (_, recipient) = keys::generate_identity();
    let db_path = dir.path().join("flock.db");
    let config = dir.path().join("flock.toml");
    std::fs::write(
        &config,
        format!(
            "instance_id = flock-inst\ndata_dir = {}\nstaging_dir = {}\ndb_path = {}\nrecipient = {recipient}\n",
            data.display(),
            data.join("staging").display(),
            db_path.display()
        ),
    )
    .unwrap();
    let out = Command::new(bin)
        .args(["backup", "--config"])
        .arg(&config)
        .output()
        .unwrap();
    let _ = holder.kill();
    let _ = holder.wait();
    assert_eq!(out.status.code(), Some(3), "flock 冲突必须退出 3");
    assert!(String::from_utf8_lossy(&out.stderr).contains("E_DR_RUN_PENDING"));
    assert!(!db_path.exists(), "锁冲突时不得触库");
    assert!(!status::status_path(&data).exists());
}
