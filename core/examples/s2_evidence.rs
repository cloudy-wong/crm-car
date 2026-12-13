//! S2 门禁证据生成器：迁移往返 + 真实 SQLCipher 文件 + 已知明文探针。
//!
//! 用法：
//!   S2_DB=/tmp/s2-gate.db S2_KEY_HEX=<64 hex> \
//!     cargo run -p crm-core --example s2_evidence
//!
//! 输出 JSON 供 `scripts/s2_evidence.sh` 汇总；密钥不写入 stdout/文件，只用于开库。
//! 探针为固定测试串，脚本再用 `strings` / `grep -a` 验证库文件中 0 命中。

use crm_core::crypto::MasterKey;
use crm_core::store::{Db, MIGRATIONS};
use crm_core::testkit::TEST_KEY_HEX;
use serde_json::json;
use std::path::Path;

const BUSINESS_TABLES: &[&str] = &[
    "account",
    "contact",
    "opportunity",
    "stage_history",
    "contract",
    "contract_line",
    "product",
    "activity",
    "task",
    "tag",
    "tag_link",
    "user",
    "team",
    "role",
    "attachment",
    "custom_field_def",
    "custom_field_value",
    "saved_view",
    "audit_log",
    "import_batch",
    "import_row_error",
    "merge_log",
];

const ASCII_PROBES: &[&str] = &[
    "S2-PLAINTEXT-PROBE-ACCOUNT-13800138000",
    "S2-PLAINTEXT-PROBE-SETTINGS-TOPSECRET",
    "S2-PLAINTEXT-PROBE-DESCRIPTION",
];
const CN_PROBE: &str = "S2-明文探针-客户绝密";

fn table_names(db: &Db) -> Vec<String> {
    let mut stmt = db
        .conn()
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap();
    stmt.query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

fn trigger_count(db: &Db) -> i64 {
    db.conn()
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='trigger'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

fn business_table_count(tables: &[String]) -> usize {
    tables
        .iter()
        .filter(|t| BUSINESS_TABLES.contains(&t.as_str()))
        .count()
}

fn insert_probes(db: &Db) {
    for (idx, probe) in ASCII_PROBES.iter().enumerate() {
        db.conn()
            .execute(
                "INSERT INTO product (id, code, name, category, list_price_cents, unit, active, description, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                 VALUES (?1, ?2, ?3, '服务', 100, '套', 1, ?4, '2026-06-01', 'system', '2026-06-01', 'system', 1, 'system')",
                rusqlite::params![
                    crm_core::Id::new().as_str(),
                    format!("S2-PROBE-CODE-{idx}"),
                    probe,
                    if idx == 0 { CN_PROBE } else { "ASCII 探针" }
                ],
            )
            .unwrap();
    }
    db.conn()
        .execute(
            "INSERT INTO settings (key, value, updated_at) VALUES ('s2_probe', ?1, '2026-06-01T00:00:00Z')",
            [ASCII_PROBES[1]],
        )
        .unwrap();
}

fn remove_db_files(path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        let candidate = format!("{}{}", path.display(), suffix);
        if Path::new(&candidate).exists() {
            std::fs::remove_file(candidate).unwrap();
        }
    }
}

fn main() {
    let db_path = std::env::var("S2_DB").expect("需要 S2_DB 指向临时数据库路径");
    let key_hex = std::env::var("S2_KEY_HEX").unwrap_or_else(|_| TEST_KEY_HEX.to_string());
    let key = MasterKey::from_hex(&key_hex).expect("S2_KEY_HEX 必须是 64 位 hex");
    let path = Path::new(&db_path);
    remove_db_files(path);

    let mut db = Db::open(path, &key).unwrap();
    assert_eq!(db.user_version().unwrap(), 0, "新库 user_version 应为 0");
    assert_eq!(MIGRATIONS.len(), 2);

    // up: 0 → 2
    db.migrate().unwrap();
    let up_tables = table_names(&db);
    let up = json!({
        "user_version": db.user_version().unwrap(),
        "tables": up_tables.len(),
        "business_tables": business_table_count(&up_tables),
        "triggers": trigger_count(&db),
        "integrity_check": db.conn().query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap(),
        "foreign_key_check_violations": db.conn().query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get::<_, i64>(0)).unwrap(),
    });
    let cipher_version: String = db
        .conn()
        .query_row("PRAGMA cipher_version", [], |r| r.get(0))
        .unwrap_or_default();
    let cipher_provider: String = db
        .conn()
        .query_row("PRAGMA cipher_provider", [], |r| r.get(0))
        .unwrap_or_default();
    insert_probes(&db);
    db.conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();

    // down: 2 → 0（带数据回滚）
    db.migrate_down_all().unwrap();
    let down = json!({
        "user_version": db.user_version().unwrap(),
        "tables": table_names(&db).len(),
        "triggers": trigger_count(&db),
        "foreign_keys_restored": db.conn().query_row("PRAGMA foreign_keys", [], |r| r.get::<_, i64>(0)).unwrap(),
    });

    // up again: 0 → 2，数据应已清空
    db.migrate().unwrap();
    let reup_tables = table_names(&db);
    let reup = json!({
        "user_version": db.user_version().unwrap(),
        "tables": reup_tables.len(),
        "business_tables": business_table_count(&reup_tables),
        "triggers": trigger_count(&db),
        "rows_left_from_previous_up": db.conn().query_row("SELECT count(*) FROM product", [], |r| r.get::<_, i64>(0)).unwrap(),
    });

    // 再次写入探针，供外部 strings/grep 扫描
    insert_probes(&db);
    db.conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    let rows = db
        .conn()
        .query_row("SELECT count(*) FROM product", [], |r| r.get::<_, i64>(0))
        .unwrap();
    drop(db);

    // 错误密钥必须打不开；正确密钥必须能读回探针
    let wrong_key_rejected = Db::open(path, &MasterKey::generate()).is_err();
    let reopened = Db::open(path, &key).unwrap();
    let probe_name: String = reopened
        .conn()
        .query_row(
            "SELECT name FROM product WHERE code='S2-PROBE-CODE-0'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let reopen_probe_ok = probe_name == ASCII_PROBES[0];

    let out = json!({
        "db_path": db_path,
        "migration_count": MIGRATIONS.len(),
        "cipher_version": cipher_version,
        "cipher_provider": cipher_provider,
        "up": up,
        "down": down,
        "reup": reup,
        "probe_rows": rows,
        "wrong_key_rejected": wrong_key_rejected,
        "reopen_probe_ok": reopen_probe_ok,
        "ascii_probes": ASCII_PROBES,
        "cn_probe": CN_PROBE,
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}
