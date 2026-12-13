//! S8.4-D：WAL 页级增量（base + WAL 段）生成、恢复演练、缺段/损坏拒绝、链重置。
use chrono::{TimeZone, Utc};
use crm_core::backup;
use crm_core::crypto::MasterKey;
use crm_core::models::AccountStatus;
use crm_core::store;
use crm_core::testkit::*;
use std::path::Path;
use tempfile::TempDir;

fn tick(fx: &crm_core::testkit::Fixture, root: &Path, h: u32, m: u32) -> backup::IncrementalTick {
    backup::incremental_slot_tick(
        &fx.db,
        root,
        Utc.with_ymd_and_hms(2026, 6, 1, h, m, 0).unwrap(),
        7,
        96,
        15,
    )
    .unwrap()
}

#[test]
fn test_s8_4d_base_plus_two_increments_restore_to_tip() {
    let mut fx = fixture_at("2026-06-01T00:00:00Z");
    let admin = fx.admin.clone();
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("backups");

    let base = tick(&fx, &root, 0, 0);
    assert_eq!(base.kind, "base");
    assert!(!base.skipped);
    assert!(Path::new(&base.chain_dir).join("base.db").exists());
    assert!(Path::new(&base.chain_dir).join("base.wal").exists());

    insert_account(&mut fx, &admin, "增量客户A", AccountStatus::Active).unwrap();
    let inc1 = tick(&fx, &root, 0, 15);
    assert_eq!(
        inc1.kind,
        "increment",
        "{}",
        inc1.reason.clone().unwrap_or_default()
    );
    assert!(!inc1.skipped);
    assert!(inc1.bytes > 0, "有写入的 WAL 段不应为空");
    let base_bytes = base.bytes;
    assert!(
        inc1.bytes < base_bytes,
        "增量段 {} 不应大于 base 总量 {}（base.db + base.wal）",
        inc1.bytes,
        base_bytes
    );

    insert_account(&mut fx, &admin, "增量客户B", AccountStatus::Active).unwrap();
    let inc2 = tick(&fx, &root, 0, 30);
    assert_eq!(inc2.kind, "increment");
    let tip = backup::manifest(fx.db.conn()).unwrap();
    assert_eq!(inc2.manifest, tip);

    let restored_path = dir.path().join("restored.db");
    let restored =
        backup::restore_incremental(Path::new(&inc2.chain_dir), &restored_path, fx.db.key())
            .unwrap();
    assert_eq!(restored, tip, "base+增量恢复清单必须与源库一致");

    let reopened = store::Db::open(&restored_path, fx.db.key()).unwrap();
    let live = backup::manifest(reopened.conn()).unwrap();
    assert_eq!(live, tip);
    assert_eq!(live.tables["account"], tip.tables["account"]);

    // 独立校验入口：临时恢复，不覆盖用户目标。
    let verified = backup::verify_incremental(Path::new(&inc2.chain_dir), fx.db.key()).unwrap();
    assert_eq!(verified, tip);

    // 密文落盘：增量段不得出现明文客户名或主密钥。
    let seg = inc2.path.clone();
    let raw = std::fs::read(&seg).unwrap();
    let body = String::from_utf8_lossy(&raw);
    assert!(!body.contains("增量客户B"), "WAL 段不应明文出现业务数据");
    assert!(
        !body.contains(&fx.db.key().to_hex()),
        "WAL 段不应出现主密钥"
    );
}

#[test]
fn test_s8_4d_missing_and_corrupt_segment_rejected() {
    let mut fx = fixture_at("2026-06-01T00:00:00Z");
    let admin = fx.admin.clone();
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("backups");
    tick(&fx, &root, 0, 0);
    insert_account(&mut fx, &admin, "缺段客户", AccountStatus::Active).unwrap();
    let inc = tick(&fx, &root, 0, 15);
    assert_eq!(inc.kind, "increment");

    // 缺段：删除最后一个增量文件后拒绝恢复。
    let seg = inc.path.clone();
    std::fs::remove_file(&seg).unwrap();
    let dest = dir.path().join("missing.db");
    let err =
        backup::restore_incremental(Path::new(&inc.chain_dir), &dest, fx.db.key()).unwrap_err();
    assert!(
        err.message.contains("缺失") || err.message.contains("不存在"),
        "错误应说明段缺失：{}",
        err.message
    );

    // 重建链，损坏段内容后拒绝恢复。
    let dir2 = TempDir::new().unwrap();
    let root2 = dir2.path().join("backups");
    tick(&fx, &root2, 0, 0);
    insert_account(&mut fx, &admin, "损坏客户", AccountStatus::Active).unwrap();
    let inc2 = tick(&fx, &root2, 0, 15);
    let mut raw = std::fs::read(&inc2.path).unwrap();
    assert!(raw.len() > 40);
    let at = raw.len() - 8;
    raw[at] ^= 0x5a;
    std::fs::write(&inc2.path, &raw).unwrap();
    let dest2 = dir2.path().join("corrupt.db");
    let err =
        backup::restore_incremental(Path::new(&inc2.chain_dir), &dest2, fx.db.key()).unwrap_err();
    assert!(
        err.message.contains("校验") || err.message.contains("SHA") || err.message.contains("损坏"),
        "错误应说明段校验失败：{}",
        err.message
    );
}

#[test]
fn test_s8_4d_checkpoint_forces_new_base_and_old_chain_restores() {
    let mut fx = fixture_at("2026-06-01T00:00:00Z");
    let admin = fx.admin.clone();
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("backups");
    let base = tick(&fx, &root, 0, 0);
    insert_account(&mut fx, &admin, "重置前客户", AccountStatus::Active).unwrap();
    let inc = tick(&fx, &root, 0, 15);
    assert_eq!(inc.kind, "increment");
    let old_tip = inc.manifest.clone();

    // 外部 checkpoint 重置 WAL 盐；下一次 tick 必须新建 base，而不是把旧段拼到新库。
    fx.db
        .conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    insert_account(&mut fx, &admin, "重置后客户", AccountStatus::Active).unwrap();
    let refresh = tick(&fx, &root, 0, 30);
    assert_eq!(refresh.kind, "base", "checkpoint 后必须重建 base");
    assert!(refresh.reason.is_some(), "重建 base 必须记录原因");
    assert_ne!(refresh.chain_dir, base.chain_dir);
    let new_tip = backup::manifest(fx.db.conn()).unwrap();
    assert_eq!(refresh.manifest, new_tip);

    let new_dest = dir.path().join("new.db");
    let restored_new =
        backup::restore_incremental(Path::new(&refresh.chain_dir), &new_dest, fx.db.key()).unwrap();
    assert_eq!(restored_new, new_tip);

    // 旧链仍可恢复到 checkpoint 前，不被新 base 删除。
    let old_dest = dir.path().join("old.db");
    let restored_old =
        backup::restore_incremental(Path::new(&inc.chain_dir), &old_dest, fx.db.key()).unwrap();
    assert_eq!(restored_old, old_tip);
}

#[test]
fn test_s8_4d_same_slot_idempotent_and_keep_limits() {
    let mut fx = fixture_at("2026-06-01T00:00:00Z");
    let admin = fx.admin.clone();
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("backups");
    let base = tick(&fx, &root, 0, 0);
    insert_account(&mut fx, &admin, "幂等客户", AccountStatus::Active).unwrap();
    let first = tick(&fx, &root, 0, 15);
    let again = backup::incremental_slot_tick(
        &fx.db,
        &root,
        Utc.with_ymd_and_hms(2026, 6, 1, 0, 20, 0).unwrap(),
        7,
        96,
        15,
    )
    .unwrap();
    assert!(again.skipped, "同一 15 分钟槽必须幂等");
    assert_eq!(again.path, first.path);
    assert_eq!(again.manifest, first.manifest);
    let chain = backup::load_incremental_chain(Path::new(&base.chain_dir)).unwrap();
    assert_eq!(chain.increments.len(), 1, "同一槽重复 tick 不应追加段");

    // slots_keep=1 时下一次增量必须重建 base。
    let dir2 = TempDir::new().unwrap();
    let root2 = dir2.path().join("backups");
    let b2 = backup::incremental_slot_tick(
        &fx.db,
        &root2,
        Utc.with_ymd_and_hms(2026, 6, 1, 1, 0, 0).unwrap(),
        7,
        1,
        15,
    )
    .unwrap();
    assert_eq!(b2.kind, "base");
    insert_account(&mut fx, &admin, "限额客户", AccountStatus::Active).unwrap();
    let i2 = backup::incremental_slot_tick(
        &fx.db,
        &root2,
        Utc.with_ymd_and_hms(2026, 6, 1, 1, 15, 0).unwrap(),
        7,
        1,
        15,
    )
    .unwrap();
    assert_eq!(i2.kind, "increment");
    insert_account(&mut fx, &admin, "限额客户2", AccountStatus::Active).unwrap();
    let b3 = backup::incremental_slot_tick(
        &fx.db,
        &root2,
        Utc.with_ymd_and_hms(2026, 6, 1, 1, 30, 0).unwrap(),
        7,
        1,
        15,
    )
    .unwrap();
    assert_eq!(b3.kind, "base", "达到 slots_keep 后必须重建 base");
}

#[test]
fn test_s8_4d_wrong_key_and_existing_dest_rejected() {
    let mut fx = fixture_at("2026-06-01T00:00:00Z");
    let admin = fx.admin.clone();
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("backups");
    let base = tick(&fx, &root, 0, 0);
    insert_account(&mut fx, &admin, "密钥客户", AccountStatus::Active).unwrap();
    let inc = tick(&fx, &root, 0, 15);

    let wrong = MasterKey::generate();
    let dest = dir.path().join("wrong.db");
    let err = backup::restore_incremental(Path::new(&inc.chain_dir), &dest, &wrong).unwrap_err();
    assert!(!err.message.is_empty());

    let dest2 = dir.path().join("exists.db");
    std::fs::write(&dest2, b"x").unwrap();
    let err =
        backup::restore_incremental(Path::new(&base.chain_dir), &dest2, fx.db.key()).unwrap_err();
    assert_eq!(
        err.code,
        crm_core::ErrorCode::Validation,
        "恢复目标已存在必须拒绝"
    );
}

#[test]
fn test_s8_4d_main_change_without_wal_forces_base() {
    let mut fx = fixture_at("2026-06-01T00:00:00Z");
    let admin = fx.admin.clone();
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("backups");
    // base 时 WAL 为空，last_offset=0；随后写入并 checkpoint 回主库，WAL 再次为空。
    fx.db
        .conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    let base = tick(&fx, &root, 0, 0);
    assert_eq!(base.kind, "base");
    insert_account(&mut fx, &admin, "checkpoint回写客户", AccountStatus::Active).unwrap();
    fx.db
        .conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    let refresh = tick(&fx, &root, 0, 15);
    assert_eq!(refresh.kind, "base", "主库变化但 WAL 为空时必须重建 base");
    assert_eq!(refresh.reason.as_deref(), Some("main_changed_without_wal"));
    assert_ne!(refresh.chain_dir, base.chain_dir);
    let tip = backup::manifest(fx.db.conn()).unwrap();
    assert_eq!(refresh.manifest, tip);
    let restored = backup::restore_incremental(
        Path::new(&refresh.chain_dir),
        &dir.path().join("r.db"),
        fx.db.key(),
    )
    .unwrap();
    assert_eq!(restored, tip);
}
