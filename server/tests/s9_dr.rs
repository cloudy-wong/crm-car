//! S9.B4 batch A：DrBackend 幂等/归档加密/GFS 保留/状态不刷审计/重试/失败保留旧快照。

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use crm_core::backup;
use crm_core::crypto::MasterKey;
use crm_core::foundation::{sha256_hex, AppError};
use crm_core::store::Db;
use crm_core::testkit::{fixture, test_key};
use crm_core::ErrorCode;
use crm_server::dr::archive::{self, BlobSidecar};
use crm_server::dr::backend::{BackendConfig, DrBackend, MemoryBackend, ObjectMeta, PutOutcome};
use crm_server::dr::config::DrConfig;
use crm_server::dr::{keys, retention, run, status};
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tempfile::TempDir;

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
    for m in 1..=13i64 {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() - ChronoDuration::days(31 * m);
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
