//! R-013 证据：真实 Secret Service（libsecret）存取主密钥。
//! 在 scripts/secret_service_test.sh 的 dbus-run-session 内运行。

use crm_core::crypto::{KeyProvider, LibSecretProvider, MasterKey};

fn main() {
    let provider = LibSecretProvider;
    assert!(LibSecretProvider::available(), "secret-tool 不可用");
    let key = MasterKey::generate();
    provider.store(&key).expect("写入 Secret Service 失败");
    let loaded = provider.load().expect("从 Secret Service 读取失败");
    assert_eq!(loaded.to_hex(), key.to_hex(), "读回的主密钥必须一致");
    // 不打印密钥本身，只打印 fingerprint
    let fingerprint = &crm_core::foundation::sha256_hex(key.to_hex().as_bytes())[..16];
    println!(
        "{}",
        serde_json::json!({
            "ok": true,
            "provider": provider.kind(),
            "key_fingerprint": fingerprint,
            "stored_and_loaded": true,
        })
    );
}
