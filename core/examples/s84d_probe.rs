//! S8.4-D 研究探针：验证 SQLCipher 下三条增量路线的关键事实。
//! 只写 `target/s8_4d/probe`，不触碰用户数据。
use crm_core::backup;
use crm_core::models::AccountStatus;
use crm_core::store::Db;
use crm_core::testkit::{fixture_at, insert_account};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

fn wal_path(db: &Path) -> PathBuf {
    PathBuf::from(format!("{}-wal", db.display()))
}
fn salt(path: &Path) -> String {
    let raw = fs::read(path).unwrap_or_default();
    hex::encode(&raw[..16.min(raw.len())])
}
fn read_wal(db: &Path) -> Vec<u8> {
    fs::read(wal_path(db)).unwrap_or_default()
}
fn wal_salt(w: &[u8]) -> Option<(u32, u32)> {
    if w.len() < 32 {
        return None;
    }
    Some((
        u32::from_be_bytes([w[16], w[17], w[18], w[19]]),
        u32::from_be_bytes([w[20], w[21], w[22], w[23]]),
    ))
}

fn main() {
    let root = PathBuf::from("target/s8_4d/probe");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let mut fx = fixture_at("2026-06-01T00:00:00Z");
    let admin = fx.admin.clone();
    insert_account(&mut fx, &admin, "探针客户A", AccountStatus::Active).unwrap();
    let source = fx.path();
    let source_manifest = backup::manifest(fx.db.conn()).unwrap();

    let v1 = root.join("vacuum1.db");
    let v2 = root.join("vacuum2.db");
    backup::backup_to(&fx.db, &v1).unwrap();
    backup::backup_to(&fx.db, &v2).unwrap();
    let b1 = fs::read(&v1).unwrap();
    let b2 = fs::read(&v2).unwrap();
    let differing = b1.iter().zip(b2.iter()).filter(|(a, b)| a != b).count();
    let vacuum_same = b1 == b2;

    fx.db
        .conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    let base = root.join("base.db");
    fs::copy(&source, &base).unwrap();
    fs::write(root.join("base.wal"), read_wal(&source)).unwrap();
    insert_account(&mut fx, &admin, "探针客户B", AccountStatus::Active).unwrap();
    let w1 = read_wal(&source);
    let wal1 = root.join("wal1.wal");
    fs::write(&wal1, &w1).unwrap();
    let m1 = backup::manifest(fx.db.conn()).unwrap();

    let raw_restore = root.join("raw-restore.db");
    fs::copy(&base, &raw_restore).unwrap();
    fs::write(wal_path(&raw_restore), &w1).unwrap();
    let raw_ok = Db::open(&raw_restore, fx.db.key())
        .ok()
        .and_then(|db| backup::manifest(db.conn()).ok())
        .map(|m| m == m1)
        .unwrap_or(false);

    let vacuum_restore = root.join("vacuum-restore.db");
    fs::copy(&v1, &vacuum_restore).unwrap();
    fs::write(wal_path(&vacuum_restore), &w1).unwrap();
    let vacuum_wal_ok = Db::open(&vacuum_restore, fx.db.key()).is_ok();

    insert_account(&mut fx, &admin, "探针客户C", AccountStatus::Active).unwrap();
    let w2 = read_wal(&source);
    let m2 = backup::manifest(fx.db.conn()).unwrap();
    let concat_restore = root.join("concat-restore.db");
    fs::copy(&base, &concat_restore).unwrap();
    let mut joined = w1.clone();
    joined.extend_from_slice(&w2[w1.len()..]);
    fs::write(wal_path(&concat_restore), &joined).unwrap();
    let concat_ok = Db::open(&concat_restore, fx.db.key())
        .ok()
        .and_then(|db| backup::manifest(db.conn()).ok())
        .map(|m| m == m2)
        .unwrap_or(false);

    fx.db
        .conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    insert_account(&mut fx, &admin, "探针客户D", AccountStatus::Active).unwrap();
    let w3 = read_wal(&source);
    let salt_changed = wal_salt(&w1) != wal_salt(&w3);
    let _ = source_manifest;

    println!(
        "{}",
        json!({
            "source_salt": salt(&source),
            "vacuum_salt_preserved": salt(&source) == salt(&v1) && salt(&v1) == salt(&v2),
            "vacuum_byte_identical": vacuum_same,
            "vacuum_len": b1.len(),
            "vacuum_differing_bytes": differing,
            "vacuum_plus_source_wal_open_ok": vacuum_wal_ok,
            "raw_base_plus_wal_manifest_equal": raw_ok,
            "wal_suffix_concat_manifest_equal": concat_ok,
            "checkpoint_salt_changed": salt_changed,
            "wal1_bytes": w1.len(),
            "wal2_bytes": w2.len(),
        })
    );
}
