//! S8 备份/恢复演练：VACUUM INTO 加密副本、清单一致、恢复后行数与审计序号一致、篡改拒绝。
use chrono::{TimeZone, Utc};
use crm_core::backup::{self, BackupManifest};
use crm_core::crypto::MasterKey;
use crm_core::models::*;
use crm_core::store;
use crm_core::testkit::*;
use std::path::Path;
use tempfile::TempDir;

fn make_fixture() -> (Fixture, TempDir) {
    let mut fx = fixture_at("2026-06-01T00:00:00Z");
    let admin = fx.admin.clone();
    let a = insert_account(&mut fx, &admin, "绝密备份客户ABC", AccountStatus::Active).unwrap();
    add_contact(&mut fx, &a.id, "备份联系人", true).unwrap();
    add_contract(&mut fx, &admin, &a.id, ContractStatus::Effective).unwrap();
    let dir = TempDir::new().unwrap();
    (fx, dir)
}

#[test]
fn test_s8_backup_encrypted_manifest_and_wrong_key() {
    let (fx, dir) = make_fixture();
    let source = backup::manifest(fx.db.conn()).unwrap();
    assert!(source.audit_seq > 0, "夹具应已有 create 审计");
    assert!(source.tables["account"] >= 1);

    let dest = dir.path().join("backup.db");
    let copied = backup::backup_to(&fx.db, &dest).unwrap();
    assert_eq!(source, copied, "备份清单必须与源库一致");

    let raw = std::fs::read(&dest).unwrap();
    let body = String::from_utf8_lossy(&raw);
    assert!(
        !body.contains("绝密备份客户ABC"),
        "备份不应出现明文业务数据"
    );
    assert!(
        !body.contains(&fx.db.key().to_hex()),
        "备份不应出现明文主密钥"
    );

    let wrong = MasterKey::generate();
    assert!(
        backup::verify_backup(&dest, &wrong).is_err(),
        "错误密钥不能打开备份"
    );
    let verified = backup::verify_backup(&dest, fx.db.key()).unwrap();
    assert_eq!(verified, source);
}

#[test]
fn test_s8_restore_drill_row_counts_and_audit_seq() {
    let (mut fx, dir) = make_fixture();
    let dest = dir.path().join("full.db");
    let snapshot = backup::backup_to(&fx.db, &dest).unwrap();

    // 备份后继续写库（模拟误删/漂移），恢复点必须回到备份时刻。
    let admin = fx.admin.clone();
    insert_account(&mut fx, &admin, "备份后新增客户", AccountStatus::Active).unwrap();
    let now = backup::manifest(fx.db.conn()).unwrap();
    assert_ne!(now.tables["account"], snapshot.tables["account"]);

    let restored_path = dir.path().join("restored.db");
    let restored = backup::restore_to_path(&dest, &restored_path, fx.db.key()).unwrap();
    assert_eq!(
        restored, snapshot,
        "恢复后行数/change_log seq/audit rowid 必须一致"
    );

    let reopened = store::Db::open(&restored_path, fx.db.key()).unwrap();
    let live = backup::manifest(reopened.conn()).unwrap();
    assert_eq!(live, snapshot);
    assert_eq!(live.audit_seq, snapshot.audit_seq);
    assert_eq!(live.change_log_seq, snapshot.change_log_seq);
    assert!(live.tables["account"] >= 1);
}

#[test]
fn test_s8_backup_refuses_overwrite_and_detects_tamper() {
    let (fx, dir) = make_fixture();
    let dest = dir.path().join("backup.db");
    backup::backup_to(&fx.db, &dest).unwrap();
    let err = backup::backup_to(&fx.db, &dest).unwrap_err();
    assert_eq!(
        err.code,
        crm_core::ErrorCode::Validation,
        "备份目标已存在必须拒绝"
    );

    // 篡改副本：翻转后半段一个字节，SQLCipher 页校验应拒绝。
    let tampered = dir.path().join("tampered.db");
    std::fs::copy(&dest, &tampered).unwrap();
    let mut raw = std::fs::read(&tampered).unwrap();
    // 篡改第 1 页头（salt 之后），确保首次读取就触发 SQLCipher 页校验失败。
    let at = 100.min(raw.len() - 1);
    raw[at] ^= 0x5a;
    std::fs::write(&tampered, &raw).unwrap();
    let err = backup::verify_backup(&tampered, fx.db.key()).unwrap_err();
    assert!(!err.message.is_empty());

    // 恢复目标已存在必须拒绝，避免覆盖生产库。
    let err = backup::restore_to_path(&dest, &dest, fx.db.key()).unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Validation);
}

#[test]
fn test_s8_restore_empty_backup_manifest_stable() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("empty.db");
    let key = test_key();
    let mut db = store::Db::open(&path, &key).unwrap();
    db.migrate().unwrap();
    let manifest = backup::manifest(db.conn()).unwrap();
    assert_eq!(manifest.schema_version, 6);
    assert_eq!(manifest.change_log_seq, 0);
    assert_eq!(manifest.audit_seq, 0);
    assert!(manifest.tables.contains_key("account"));
    let backup_path = dir.path().join("empty-backup.db");
    let copied = backup::backup_to(&db, &backup_path).unwrap();
    assert_eq!(copied, manifest);
    assert!(Path::new(&backup_path).exists());
}

fn _assert_manifest_type(_m: &BackupManifest) {}

#[test]
fn test_s8_2_scheduled_tick_daily_hourly_and_idempotent() {
    let (fx, dir) = make_fixture();
    let root = dir.path().join("backups");
    let source = backup::manifest(fx.db.conn()).unwrap();

    let daily = backup::scheduled_tick(
        &fx.db,
        &root,
        Utc.with_ymd_and_hms(2026, 6, 1, 0, 5, 0).unwrap(),
        7,
        48,
    )
    .unwrap();
    assert_eq!(daily.kind, "daily");
    assert!(!daily.skipped);
    assert!(
        daily.path.ends_with("daily/crm-20260601.db"),
        "{}",
        daily.path
    );
    assert_eq!(daily.manifest, source, "每日全量清单必须与源库一致");

    let hourly = backup::scheduled_tick(
        &fx.db,
        &root,
        Utc.with_ymd_and_hms(2026, 6, 1, 1, 5, 0).unwrap(),
        7,
        48,
    )
    .unwrap();
    assert_eq!(hourly.kind, "hourly");
    assert!(!hourly.skipped);
    assert!(
        hourly.path.ends_with("hourly/crm-20260601T01.db"),
        "{}",
        hourly.path
    );

    let again = backup::scheduled_tick(
        &fx.db,
        &root,
        Utc.with_ymd_and_hms(2026, 6, 1, 1, 25, 0).unwrap(),
        7,
        48,
    )
    .unwrap();
    assert!(again.skipped, "同一小时重复触发必须幂等");
    assert_eq!(again.path, hourly.path);
    assert_eq!(again.manifest, hourly.manifest);

    let daily_files = std::fs::read_dir(root.join("daily")).unwrap().count();
    let hourly_files = std::fs::read_dir(root.join("hourly")).unwrap().count();
    assert_eq!(daily_files, 1);
    assert_eq!(hourly_files, 1);

    let err = backup::scheduled_tick(
        &fx.db,
        &root,
        Utc.with_ymd_and_hms(2026, 6, 1, 2, 5, 0).unwrap(),
        0,
        48,
    )
    .unwrap_err();
    assert_eq!(
        err.code,
        crm_core::ErrorCode::Validation,
        "保留份数 0 必须拒绝"
    );
}

#[test]
fn test_s8_2_scheduled_retention_prunes_only_own_files() {
    let (fx, dir) = make_fixture();
    let root = dir.path().join("backups");
    std::fs::create_dir_all(root.join("daily")).unwrap();
    std::fs::create_dir_all(root.join("hourly")).unwrap();
    // 非本命名规则的文件不得被清理。
    std::fs::write(root.join("daily/keep-me.txt"), "x").unwrap();

    let day1 = Utc.with_ymd_and_hms(2026, 6, 1, 0, 5, 0).unwrap();
    backup::scheduled_tick(&fx.db, &root, day1, 1, 1).unwrap();
    let day1_hour = Utc.with_ymd_and_hms(2026, 6, 1, 1, 5, 0).unwrap();
    backup::scheduled_tick(&fx.db, &root, day1_hour, 1, 1).unwrap();

    let day2 = Utc.with_ymd_and_hms(2026, 6, 2, 0, 5, 0).unwrap();
    let daily2 = backup::scheduled_tick(&fx.db, &root, day2, 1, 1).unwrap();
    assert_eq!(daily2.pruned.len(), 1, "保留 1 份应删除 day1 全量");
    assert!(daily2.pruned[0].ends_with("daily/crm-20260601.db"));
    assert!(root.join("daily/crm-20260602.db").exists());
    assert!(!root.join("daily/crm-20260601.db").exists());
    assert!(root.join("daily/keep-me.txt").exists());

    let day2_hour = Utc.with_ymd_and_hms(2026, 6, 2, 1, 5, 0).unwrap();
    let hourly2 = backup::scheduled_tick(&fx.db, &root, day2_hour, 1, 1).unwrap();
    assert_eq!(hourly2.pruned.len(), 1, "保留 1 份应删除 day1 小时快照");
    assert!(root.join("hourly/crm-20260602T01.db").exists());
    assert!(!root.join("hourly/crm-20260601T01.db").exists());
}

#[test]
fn test_s8_3_fifteen_minute_slots_and_idempotency() {
    let (fx, dir) = make_fixture();
    let root = dir.path().join("backups");
    let daily = Utc.with_ymd_and_hms(2026, 6, 1, 0, 5, 0).unwrap();
    backup::scheduled_slot_tick(&fx.db, &root, daily, 7, 2, 15).unwrap();

    let at_0105 = Utc.with_ymd_and_hms(2026, 6, 1, 1, 5, 0).unwrap();
    let first = backup::scheduled_slot_tick(&fx.db, &root, at_0105, 7, 2, 15).unwrap();
    assert_eq!(first.kind, "slot");
    assert!(
        first.path.ends_with("slots/crm-20260601T0100.db"),
        "{}",
        first.path
    );

    let at_0110 = Utc.with_ymd_and_hms(2026, 6, 1, 1, 10, 0).unwrap();
    let same = backup::scheduled_slot_tick(&fx.db, &root, at_0110, 7, 2, 15).unwrap();
    assert!(same.skipped, "同一 15 分钟槽必须幂等");
    assert_eq!(same.path, first.path);

    let at_0120 = Utc.with_ymd_and_hms(2026, 6, 1, 1, 20, 0).unwrap();
    let second = backup::scheduled_slot_tick(&fx.db, &root, at_0120, 7, 2, 15).unwrap();
    assert!(
        second.path.ends_with("slots/crm-20260601T0115.db"),
        "{}",
        second.path
    );
    assert_eq!(second.pruned.len(), 0, "保留 2 份时还不应清理");

    let at_0135 = Utc.with_ymd_and_hms(2026, 6, 1, 1, 35, 0).unwrap();
    let third = backup::scheduled_slot_tick(&fx.db, &root, at_0135, 7, 2, 15).unwrap();
    assert_eq!(third.pruned.len(), 1, "保留 2 份应删除最旧 slot");
    assert!(
        third.path.ends_with("slots/crm-20260601T0130.db"),
        "{}",
        third.path
    );
    assert!(!root.join("slots/crm-20260601T0100.db").exists());

    let err = backup::scheduled_slot_tick(&fx.db, &root, at_0135, 7, 2, 7).unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Validation);
}
