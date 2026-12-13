use crm_core::crypto::{
    self, decrypt_attachment, encrypt_attachment, generate_recovery_code, scan_no_plaintext_key,
    unwrap_key_with_recovery, wrap_key_with_recovery, KeyProvider, LibSecretProvider, MasterKey,
};
use crm_core::models::*;
use crm_core::ports::{Files, MemoryFiles};
use crm_core::store::{self, Db};
use crm_core::testkit::*;
use tempfile::TempDir;

#[test]
fn test_r013_sqlcipher_ciphertext() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("enc.db");
    let key = test_key();
    let mut db = Db::open(&path, &key).unwrap();
    db.migrate().unwrap();
    db.conn()
        .execute(
            "INSERT INTO product (id, code, name, category, list_price_cents, unit, active, created_at, created_by, updated_at, updated_by, row_version, origin_device_id) VALUES ('01HX0000000000000000000001','P1','绝密产品ABC','服务',100,'套',1,'2026-06-01','system','2026-06-01','system',1,'system')",
            [],
        )
        .unwrap();
    db.conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    drop(db);
    let raw = std::fs::read(&path).unwrap();
    let body = String::from_utf8_lossy(&raw);
    assert!(!body.contains("绝密产品ABC"), "库文件不应出现明文业务数据");
    assert!(!body.contains(&key.to_hex()), "库文件不应出现明文密钥");
    let wrong = MasterKey::generate();
    assert!(Db::open(&path, &wrong).is_err(), "错误密钥打不开");

    let cipher = encrypt_attachment(&key, b"plain", "hash").unwrap();
    assert_ne!(cipher, b"plain");
    assert_eq!(decrypt_attachment(&key, &cipher, "hash").unwrap(), b"plain");
    assert!(decrypt_attachment(&wrong, &cipher, "hash").is_err());
}

#[test]
fn test_r013_attachment_encrypted_key_provider() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let account = insert_account(&mut fx, &admin, "附件客户", AccountStatus::Active).unwrap();
    let files = MemoryFiles::new();
    let key = test_key();
    let plaintext = "PDF-CONTENT-绝密-123456".as_bytes();
    let meta = store::upload_attachment(
        &mut fx.db,
        &files,
        &key,
        &admin,
        &now,
        "account",
        &account.id,
        "secret.pdf",
        "application/pdf",
        plaintext,
        false,
    )
    .unwrap();
    assert!(meta.storage_key.starts_with("blob/"));
    let encrypted = files.read_blob(&meta.storage_key).unwrap();
    assert_ne!(encrypted, plaintext);
    assert!(!String::from_utf8_lossy(&encrypted).contains("PDF-CONTENT"));
    let downloaded = store::download_attachment(&fx.db, &files, &key, &admin, &meta.id).unwrap();
    assert_eq!(downloaded, plaintext);

    // 重复上传同内容：只存一份，ref_count+1
    let meta2 = store::upload_attachment(
        &mut fx.db,
        &files,
        &key,
        &admin,
        &now,
        "account",
        &account.id,
        "copy.pdf",
        "application/pdf",
        plaintext,
        false,
    )
    .unwrap();
    assert_eq!(meta2.storage_key, meta.storage_key);
    assert_eq!(meta2.ref_count, 2);

    // 内部附件对 rep 不可见
    let internal = store::upload_attachment(
        &mut fx.db,
        &files,
        &key,
        &admin,
        &now,
        "account",
        &account.id,
        "internal.pdf",
        "application/pdf",
        b"internal-data",
        true,
    )
    .unwrap();
    let rep = fx.rep.clone();
    let err = store::download_attachment(&fx.db, &files, &key, &rep, &internal.id).unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);
    assert!(
        LibSecretProvider::available(),
        "本机应存在 secret-tool（libsecret）"
    );
    assert!(LibSecretProvider.kind().contains("libsecret"));
}

#[test]
fn test_r013_no_plaintext_key() {
    let dir = TempDir::new().unwrap();
    std::fs::write(
        dir.path().join("config.json"),
        r#"{"db":"data/crm.db","locale":"zh-CN"}"#,
    )
    .unwrap();
    let key = MasterKey::generate();
    let hits = scan_no_plaintext_key(dir.path(), &key).unwrap();
    assert!(hits.is_empty());
    std::fs::write(dir.path().join("leaked.txt"), key.to_hex()).unwrap();
    let hits = scan_no_plaintext_key(dir.path(), &key).unwrap();
    assert_eq!(hits.len(), 1, "扫描器必须能定位明文密钥");
}

#[test]
fn test_r013_recovery_code_required() {
    let key = MasterKey::generate();
    let code = generate_recovery_code();
    let blob = wrap_key_with_recovery(&key, &code).unwrap();
    let wrong = unwrap_key_with_recovery(&blob, "WRONG-CODE-0000").unwrap_err();
    assert_eq!(wrong.code, crm_core::ErrorCode::Denied);
    let recovered = unwrap_key_with_recovery(&blob, &code).unwrap();
    assert_eq!(recovered.to_hex(), key.to_hex());

    let dir = TempDir::new().unwrap();
    let path = dir.path().join("move.db");
    let mut db = Db::open(&path, &key).unwrap();
    db.migrate().unwrap();
    db.conn()
        .execute(
            "INSERT INTO product (id, code, name, category, list_price_cents, unit, active, created_at, created_by, updated_at, updated_by, row_version, origin_device_id) VALUES ('01HX0000000000000000000009','P9','换机产品','服务',100,'套',1,'2026-06-01','system','2026-06-01','system',1,'system')",
            [],
        )
        .unwrap();
    drop(db);

    let no_code = MasterKey::generate();
    assert!(Db::open(&path, &no_code).is_err(), "没有恢复码无法解密");
    let moved = Db::open(&path, &recovered).unwrap();
    let count: i64 = moved
        .conn()
        .query_row("SELECT COUNT(*) FROM product", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1, "导入恢复码后可解密");
    assert!(crypto::storage_key_for("abcdef").starts_with("blob/ab/cd/"));
}
