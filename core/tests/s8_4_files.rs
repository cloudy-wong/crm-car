//! S8.4-A：DiskFiles 内容寻址落盘、重启可读、附件密文与路径安全。
//!
//! 这些用例先于桌面接线落盘，直接覆盖 `Files` 端口的磁盘实现；桌面壳只负责注入根目录。

use crm_core::crypto;
use crm_core::models::AccountStatus;
use crm_core::ports::{DiskFiles, Files};
use crm_core::store;
use crm_core::testkit::*;

#[test]
fn test_s8_4_disk_files_roundtrip_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let files = DiskFiles::new(dir.path()).unwrap();
    let payload = b"hello-disk-blob";
    let key = files.put_blob(payload).unwrap();
    assert!(
        key.starts_with("blob/") && key.ends_with(&crm_core::foundation::sha256_hex(payload)),
        "逻辑键应为 blob/ab/cd/<sha256>，实际 {key}"
    );
    assert!(files.exists(&key));
    assert_eq!(files.read_blob(&key).unwrap(), payload);
    assert_eq!(files.total_bytes(), payload.len() as u64);

    // 模拟桌面进程重启：同一根目录重新构造实例后仍能读取。
    drop(files);
    let reopened = DiskFiles::new(dir.path()).unwrap();
    assert_eq!(reopened.read_blob(&key).unwrap(), payload);

    reopened.remove_blob(&key).unwrap();
    assert!(!reopened.exists(&key));
    assert_eq!(reopened.total_bytes(), 0);
    assert!(
        reopened.read_blob(&key).is_err(),
        "删除后读取应报 not_found"
    );
}

#[test]
fn test_s8_4_disk_files_rejects_unsafe_keys_and_leaves_no_temp() {
    let dir = tempfile::tempdir().unwrap();
    let files = DiskFiles::new(dir.path()).unwrap();
    let outside = dir.path().parent().unwrap().join("crm-s84-escape.txt");

    for key in [
        "/etc/passwd",
        "../crm-s84-escape.txt",
        "blob/../../crm-s84-escape.txt",
        "blob\\escape",
        "blob//empty",
        "",
    ] {
        assert!(files.put_blob_at(key, b"x").is_err(), "应拒绝 {key:?}");
        assert!(!files.exists(key), "拒绝的键不得存在 {key:?}");
    }
    assert!(!outside.exists(), "路径穿越不得写出根目录");

    let key = "blob/aa/bb/hash";
    files.put_blob_at(key, b"atomic").unwrap();
    let mut leftovers = Vec::new();
    for entry in std::fs::read_dir(dir.path().join("blob").join("aa").join("bb")).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        if name.starts_with(".tmp-") {
            leftovers.push(name);
        }
    }
    assert!(
        leftovers.is_empty(),
        "原子写不应残留临时文件：{leftovers:?}"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join(key))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "附件文件应仅属主可读写");
    }
}

#[test]
fn test_s8_4_attachment_ciphertext_on_disk_and_read_after_restart() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let account = insert_account(&mut fx, &admin, "附件持久化客户", AccountStatus::Active).unwrap();
    let blob_dir = tempfile::tempdir().unwrap();
    let files = DiskFiles::new(blob_dir.path()).unwrap();
    let key = test_key();
    let payload = b"private-contract-scan-plaintext-marker";

    let meta = store::upload_attachment(
        &mut fx.db,
        &files,
        &key,
        &admin,
        &now,
        "account",
        &account.id,
        "contract.pdf",
        "application/pdf",
        payload,
        false,
    )
    .unwrap();

    // 磁盘上是 AES-256-GCM 密文（nonce 12 字节 + 密文），不应出现明文标记。
    let raw = std::fs::read(blob_dir.path().join(&meta.storage_key)).unwrap();
    assert!(raw.len() > 12 + payload.len());
    assert!(
        !raw.windows(payload.len()).any(|window| window == payload),
        "磁盘文件不得包含附件明文"
    );

    // 重启：新的 DiskFiles 实例 + 新读连接仍能解密出相同内容。
    drop(files);
    let reopened = DiskFiles::new(blob_dir.path()).unwrap();
    let downloaded = store::download_attachment(&fx.db, &reopened, &key, &admin, &meta.id).unwrap();
    assert_eq!(downloaded, payload);

    // 错误密钥/内容哈希不匹配时拒绝解密。
    let wrong = crypto::MasterKey::generate();
    assert!(
        store::download_attachment(&fx.db, &reopened, &wrong, &admin, &meta.id).is_err(),
        "错误密钥必须解密失败"
    );
}
