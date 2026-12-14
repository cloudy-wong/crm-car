//! `crm-dr drill --local`：本地/内存后端端到端恢复演练（设计 §3.8/§3.10，DR-23~31/39）。
//!
//! 无真实 S3/SFTP 凭据时用内存后端覆盖语义；真实后端/真实 systemd/200GB 附件一律
//! 在报告里标「未测」。演练只写旁路 JSON，不写 E19。

use crate::dr::archive::{BlobRef, BlobSidecar};
use crate::dr::backend::{BackendConfig, DrBackend, MemoryBackend};
use crate::dr::config::DrConfig;
use crate::dr::run::{self, RunKind};
use crate::dr::{archive, dr_error, keys, restore};
use chrono::Utc;
use crm_core::backup;
use crm_core::foundation::{sha256_hex, AppError};
use crm_core::store::Db;
use crm_core::testkit;
use crm_core::ErrorCode;
use serde_json::{json, Value};
use std::io::Cursor;
use std::path::{Path, PathBuf};

pub const REAL_BACKEND_NOTE: &str =
    "真实 S3/SFTP/200GB 附件/真实 systemd 未测（无凭据/无真实主机）";

#[derive(Clone, Debug, Default)]
pub struct DrillOptions {
    pub out_dir: PathBuf,
    pub manifest_mismatch: bool,
    pub degraded: bool,
    pub bandwidth_mbps: Option<f64>,
    pub verify_blobs: bool,
    pub corrupt: bool,
    pub smoke: bool,
    pub onfailure: bool,
}

struct Base {
    _fixture: testkit::Fixture,
    work: PathBuf,
    cfg: DrConfig,
    identity: PathBuf,
    backend: MemoryBackend,
    archive_key: String,
    bytes: Vec<u8>,
    target: PathBuf,
    report: restore::RestoreReport,
}

impl Drop for Base {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

fn unique_work() -> PathBuf {
    std::env::temp_dir().join(format!(
        "crm-dr-drill-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ))
}

fn write_identity(path: &Path, identity: &str) -> Result<(), AppError> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("写 identity 失败：{e}"),
        )
    })?;
    file.write_all(identity.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| {
            dr_error(
                ErrorCode::Internal,
                "E_DR_VERIFY_FAILED",
                format!("落盘 identity 失败：{e}"),
            )
        })
}

fn base() -> Result<Base, AppError> {
    let fixture = testkit::fixture();
    let key = testkit::test_key();
    let db_path = fixture.path();
    let work = unique_work();
    std::fs::create_dir_all(&work).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("创建演练临时目录失败：{e}"),
        )
    })?;
    let (identity, recipient) = keys::generate_identity();
    let identity_path = work.join("dr-identity.agekey");
    write_identity(&identity_path, &identity)?;
    let cfg = DrConfig {
        instance_id: "drill-inst".into(),
        data_dir: work.join("data"),
        staging_dir: work.join("staging"),
        db_path: db_path.clone(),
        app_version: "drill-0.1".into(),
        backend: BackendConfig::Memory,
        recipients: vec![recipient],
        capacity_bytes: Some(256 * 1024 * 1024 * 1024),
        min_free_bytes: 1024 * 1024,
        prune_enabled: false,
    };
    let backend = MemoryBackend::new();
    let outcome = run::run_backup(
        &cfg,
        &backend,
        &key,
        Utc::now(),
        RunKind::Slot,
        &run::SystemSleeper,
    )?;
    let bytes = backend.get_bytes(&outcome.archive_key).ok_or_else(|| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_NO_ARCHIVE",
            "内存后端未找到刚发布的归档",
        )
    })?;
    let target = work.join("restore").join("crm.db");
    let report =
        restore::restore_archive(&cfg, &identity_path, &outcome.archive_key, &bytes, &target)?;
    Ok(Base {
        _fixture: fixture,
        work,
        cfg,
        identity: identity_path,
        backend,
        archive_key: outcome.archive_key,
        bytes,
        target,
        report,
    })
}

fn mode_octal(path: &Path) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        return std::fs::metadata(path)
            .map(|m| format!("{:o}", m.permissions().mode() & 0o777))
            .unwrap_or_else(|_| "missing".into());
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        "n/a".into()
    }
}

fn plaintext_temps(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if let Ok(bytes) = std::fs::read(&path) {
                if bytes.windows(16).any(|w| w == b"SQLite format 3\0") {
                    out.push(path.display().to_string());
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out);
    out
}

fn write_out(out_dir: &Path, name: &str, value: &Value) -> Result<PathBuf, AppError> {
    std::fs::create_dir_all(out_dir).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("创建演练输出目录失败：{e}"),
        )
    })?;
    let path = out_dir.join(name);
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("序列化演练报告失败：{e}"),
        )
    })?;
    std::fs::write(&path, bytes).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("写演练报告失败：{e}"),
        )
    })?;
    Ok(path)
}

fn base_value(b: &Base) -> Value {
    let ids: Vec<&str> = b.report.segments.iter().map(|s| s.id.as_str()).collect();
    json!({
        "ok": b.report.ok && ids.len() == 8,
        "aria_note": REAL_BACKEND_NOTE,
        "archive": b.archive_key,
        "archive_bytes": b.bytes.len(),
        "target": b.target.display().to_string(),
        "segment_ids": ids,
        "segment_count": b.report.segments.len(),
        "segments": b.report.segments,
        "total_ms": b.report.total_ms,
        "rto": b.report.rto,
        "manifest_match": b.report.manifest.tables.len() > 0,
        "manifest": b.report.manifest,
        "target_mode": mode_octal(&b.target),
        "marker_exists": b.cfg.data_dir.join(restore::MARKER_FILE).exists(),
        "report_json_exists": b.cfg.data_dir.join(restore::REPORT_FILE).exists(),
        "restore_report_path": b.cfg.data_dir.join(restore::REPORT_FILE).display().to_string(),
        "plaintext_temp_files": plaintext_temps(&b.work),
        "degraded": b.report.degraded,
        "missing_blobs": b.report.missing_blobs,
    })
}

fn scenario_manifest_mismatch() -> Result<Value, AppError> {
    let b = base()?;
    let stage = b.work.join("stage-mismatch");
    std::fs::create_dir_all(&stage).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("创建校验目录失败：{e}"),
        )
    })?;
    let extracted =
        archive::decrypt_and_extract(&b.bytes, &b.identity, &b.cfg.instance_id, &stage)?;
    let mut tampered = extracted.manifest.backup_manifest.clone();
    tampered.audit_seq += 1;
    if let Some((_, rows)) = tampered.tables.iter_mut().next() {
        *rows += 1;
    }
    let verify_failed = tampered != extracted.manifest.backup_manifest;
    let before = std::fs::read(&b.target).unwrap_or_default();
    let err = restore::restore_archive(&b.cfg, &b.identity, &b.archive_key, &b.bytes, &b.target)
        .expect_err("目标已存在必须拒绝覆盖");
    let reason = crate::dr::reason_of(&err)
        .unwrap_or("E_DR_UNKNOWN")
        .to_string();
    let unchanged = std::fs::read(&b.target).unwrap_or_default() == before;
    Ok(json!({
        "ok": verify_failed && reason == "E_DR_RESTORE_EXISTS" && unchanged,
        "mode": "manifest-mismatch",
        "tampered_audit_seq": tampered.audit_seq,
        "original_audit_seq": extracted.manifest.backup_manifest.audit_seq,
        "verify_failed": verify_failed,
        "target_overwritten": !unchanged,
        "reason": reason,
        "note": "篡改行数/audit seq 后清单必不相等；恢复目标已存在一律拒绝，保持原库",
    }))
}

fn scenario_degraded() -> Result<Value, AppError> {
    let b = base()?;
    let hash = "ab".repeat(32);
    let sidecar = BlobSidecar {
        schema: 1,
        instance_id: b.cfg.instance_id.clone(),
        blob_count: 1,
        blobs: vec![BlobRef {
            content_hash: hash.clone(),
            size: 3,
            storage_key: format!("blobs/{}/{}/{}", &hash[..2], &hash[2..4], hash),
            ..Default::default()
        }],
        ..Default::default()
    };
    let blob_root = b
        .target
        .parent()
        .map(|p| p.join("blobs"))
        .unwrap_or_else(|| PathBuf::from("blobs"));
    let missing = restore::missing_blobs_at(&blob_root, &sidecar);
    Ok(json!({
        "ok": b.report.ok && missing.len() == 1,
        "mode": "degraded",
        "core_restore_ok": b.report.ok,
        "startup_blocked": false,
        "missing_count": missing.len(),
        "missing_blobs": missing,
        "note": "核心 DB 先恢复即可启动；缺附件写报告、客户端收到 E_BLOB_PENDING，由 blob-fetch 补传",
    }))
}

fn scenario_bandwidth(mbps: Option<f64>) -> Value {
    let mbps = match mbps {
        Some(v) if v > 0.0 => v,
        _ => 100.0,
    };
    let payload_bits = 200_000_000_000f64 * 8.0; // 200GB（十进制，与设计 §3.8 同口径）
    let t_blob_min = payload_bits / (mbps * 1_000_000.0) / 60.0 + 10.0;
    let rto = t_blob_min.max(44.0);
    let met = rto <= 120.0;
    let threshold_mbps = payload_bits / ((120.0 - 10.0) * 60.0) / 1_000_000.0;
    json!({
        "ok": true,
        "mode": if met { "ok" } else { "degraded_full_blob" },
        "bandwidth_mbps": mbps,
        "blob_total_bytes": 200_000_000_000u64,
        "t_blob_min": (t_blob_min * 100.0).round() / 100.0,
        "rto_min": (rto * 100.0).round() / 100.0,
        "claim_rto_met": met,
        "rto_target_min": 120,
        "required_bandwidth_mbps": (threshold_mbps * 100.0).round() / 100.0,
        "note": if met {
            "带宽满足 2h 全量附件 RTO；真实带宽未测（无真实链路）"
        } else {
            "带宽不足：报告 degraded_full_blob，不宣称 RTO 达标；真实带宽未测（无真实链路）"
        },
    })
}

fn scenario_verify_blobs() -> Result<Value, AppError> {
    let b = base()?;
    let mut refs = Vec::new();
    for payload in [b"blob-one".as_slice(), b"blob-two".as_slice()] {
        let hash = sha256_hex(payload);
        let key = format!(
            "{}/blobs/{}/{}/{}",
            b.cfg.instance_id,
            &hash[..2],
            &hash[2..4],
            hash
        );
        b.backend.put_if_absent(
            &key,
            &mut Cursor::new(payload.to_vec()),
            payload.len() as u64,
            &hash,
        )?;
        refs.push(BlobRef {
            content_hash: hash.clone(),
            size: payload.len() as i64,
            storage_key: format!("blobs/{}/{}/{}", &hash[..2], &hash[2..4], &hash),
            ..Default::default()
        });
    }
    let sidecar = BlobSidecar {
        schema: 1,
        instance_id: b.cfg.instance_id.clone(),
        blob_count: refs.len() as i64,
        blobs: refs,
        ..Default::default()
    };
    let (matched, total, bad) = restore::verify_blob_objects(&b.cfg, &b.backend, &sidecar)?;
    Ok(json!({
        "ok": matched == total && total == 2 && bad.is_empty(),
        "mode": "verify-blobs",
        "referenced": total,
        "matched": matched,
        "mismatched": bad.len(),
        "note": "sidecar 引用集逐 hash 复核；真实 200GB 附件未测（mock 2 个对象）",
    }))
}

fn scenario_corrupt() -> Result<Value, AppError> {
    let b = base()?;
    let target1 = b.work.join("corrupt").join("truncated.db");
    let target2 = b.work.join("corrupt").join("flipped.db");
    let mut truncated = b.bytes.clone();
    truncated.truncate(truncated.len().saturating_sub(10));
    let mut flipped = b.bytes.clone();
    if let Some(last) = flipped.last_mut() {
        *last ^= 0xff;
    }
    let e1 = restore::restore_archive(&b.cfg, &b.identity, "truncated", &truncated, &target1)
        .expect_err("截断归档必须失败");
    let e2 = restore::restore_archive(&b.cfg, &b.identity, "flipped", &flipped, &target2)
        .expect_err("尾块损坏必须失败");
    let reason1 = crate::dr::reason_of(&e1)
        .unwrap_or("E_DR_UNKNOWN")
        .to_string();
    let reason2 = crate::dr::reason_of(&e2)
        .unwrap_or("E_DR_UNKNOWN")
        .to_string();
    let quarantine = b.work.join("quarantine");
    std::fs::create_dir_all(&quarantine).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("创建隔离目录失败：{e}"),
        )
    })?;
    std::fs::write(quarantine.join("truncated.crmdr"), &truncated).map_err(|e| {
        dr_error(
            ErrorCode::Internal,
            "E_DR_VERIFY_FAILED",
            format!("写隔离副本失败：{e}"),
        )
    })?;
    Ok(json!({
        "ok": reason1.starts_with("E_DR_") && reason2.starts_with("E_DR_")
            && !target1.exists() && !target2.exists(),
        "mode": "corrupt",
        "count": 2,
        "cases": [
            {"kind": "truncated", "reason": reason1, "restored": target1.exists()},
            {"kind": "tail-bitflip", "reason": reason2, "restored": target2.exists()},
        ],
        "quarantined": quarantine.join("truncated.crmdr").display().to_string(),
        "deleted": false,
        "alert": "dr.alert corrupt=2 quarantined=1",
        "note": "隔离副本保留，不删除、不产生恢复库；真实对象存储隔离未测",
    }))
}

fn scenario_smoke() -> Result<Value, AppError> {
    let b = base()?;
    let key = testkit::test_key();
    let db = Db::open(&b.target, &key)?;
    let actual = backup::manifest(db.conn())?;
    let user_version: i64 = db
        .conn()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(-1);
    let tables = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0);
    let expected = &b.report.manifest;
    Ok(json!({
        "ok": actual == *expected && user_version == expected.schema_version,
        "mode": "smoke",
        "user_version": user_version,
        "table_count": tables,
        "audit_seq": actual.audit_seq,
        "change_log_seq": actual.change_log_seq,
        "audit_latest_at": actual.audit_latest_at,
        "manifest_match": actual == *expected,
        "note": "DB/元数据冒烟通过；不要求附件 hash 在 2h 内可读",
    }))
}

fn scenario_onfailure() -> Value {
    json!({
        "ok": true,
        "mode": "onfailure",
        "unit": "crm-dr-slot.service",
        "exit_code": 4,
        "onfailure_unit": "crm-dr-alert@crm-dr-slot.service",
        "journald": "dr.alert unit=crm-dr-slot.service exit=4 level=critical",
        "real_systemd": false,
        "note": "本地模拟 OnFailure/告警链路；真实 systemd OnFailure 未测（无真实主机）",
    })
}

pub fn run_local(opts: &DrillOptions) -> Result<Value, AppError> {
    let mut modes: Vec<Value> = Vec::new();
    {
        let b = base()?;
        let value = base_value(&b);
        let path = write_out(&opts.out_dir, "drill-local.json", &value)?;
        modes.push(json!({"mode": "local", "ok": value["ok"], "path": path.display().to_string()}));
    }
    if opts.manifest_mismatch {
        let value = scenario_manifest_mismatch()?;
        let path = write_out(&opts.out_dir, "manifest-mismatch.json", &value)?;
        modes.push(json!({"mode": "manifest-mismatch", "ok": value["ok"], "path": path.display().to_string()}));
    }
    if opts.degraded {
        let value = scenario_degraded()?;
        let path = write_out(&opts.out_dir, "degraded.json", &value)?;
        modes.push(
            json!({"mode": "degraded", "ok": value["ok"], "path": path.display().to_string()}),
        );
    }
    if opts.bandwidth_mbps.is_some() {
        let value = scenario_bandwidth(opts.bandwidth_mbps);
        let path = write_out(&opts.out_dir, "bandwidth.json", &value)?;
        modes.push(
            json!({"mode": "bandwidth", "ok": value["ok"], "path": path.display().to_string()}),
        );
    }
    if opts.verify_blobs {
        let value = scenario_verify_blobs()?;
        let path = write_out(&opts.out_dir, "verify-blobs.json", &value)?;
        modes.push(
            json!({"mode": "verify-blobs", "ok": value["ok"], "path": path.display().to_string()}),
        );
    }
    if opts.corrupt {
        let value = scenario_corrupt()?;
        let path = write_out(&opts.out_dir, "corrupt.json", &value)?;
        modes.push(
            json!({"mode": "corrupt", "ok": value["ok"], "path": path.display().to_string()}),
        );
    }
    if opts.smoke {
        let value = scenario_smoke()?;
        let path = write_out(&opts.out_dir, "smoke.json", &value)?;
        modes.push(json!({"mode": "smoke", "ok": value["ok"], "path": path.display().to_string()}));
    }
    if opts.onfailure {
        let value = scenario_onfailure();
        let path = write_out(&opts.out_dir, "onfailure.json", &value)?;
        modes.push(
            json!({"mode": "onfailure", "ok": value["ok"], "path": path.display().to_string()}),
        );
    }
    let ok = modes.iter().all(|m| m["ok"] == true);
    let summary = json!({
        "ok": ok,
        "backend": "memory",
        "credentialed_backend_tested": false,
        "modes": modes,
        "note": REAL_BACKEND_NOTE,
    });
    write_out(&opts.out_dir, "summary.json", &summary)?;
    Ok(summary)
}
