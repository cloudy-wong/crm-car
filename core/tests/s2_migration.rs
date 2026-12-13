//! S2 数据层门禁用例：迁移可逆、22 表契约、条件唯一、SQLCipher 密文。
//!
//! 对应 `docs/STATUS.md` 的 S2 出口：
//! - `test_s2_migration_roundtrip`：up(0→2) → down(2→0) → up(0→2)，跨外键数据下回滚不阻塞；
//! - `test_s2_conditional_unique_and_append_only_boundary`：条件唯一 `WHERE deleted_at IS NULL`、
//!   `contact.is_primary` 每客户最多 1 个、只追加表列边界；
//! - `test_s2_sqlcipher_file_ciphertext_and_reopen`：真实文件为 SQLCipher 密文、无明文探针、
//!   错误密钥打不开、正确密钥可重开。

use crm_core::crypto::MasterKey;
use crm_core::store::{Db, MIGRATIONS};
use crm_core::testkit::{test_key, TEST_KEY_HEX};
use tempfile::TempDir;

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

const SUPPORT_TABLES: &[&str] = &[
    "change_log",
    "sync_applied",
    "conflict",
    "device",
    "session",
    "password_history",
    "notification",
    "cache_epoch",
    "metric_cache",
    "fx_rate",
    "settings",
    "background_job",
    "storage_usage",
    "sync_state",
    "sync_entity",
    "sync_conflict",
];

const ASCII_PROBES: &[&str] = &[
    "S2-PLAINTEXT-PROBE-ACCOUNT-13800138000",
    "S2-PLAINTEXT-PROBE-SETTINGS-TOPSECRET",
    "S2-PLAINTEXT-PROBE-DESCRIPTION",
];
const CN_PROBE: &str = "S2-明文探针-客户绝密";

fn object_names(db: &Db, kind: &str) -> Vec<String> {
    let sql = match kind {
        "table" => "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        "trigger" => "SELECT name FROM sqlite_master WHERE type='trigger' ORDER BY name",
        "index" => "SELECT name FROM sqlite_master WHERE type='index' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        other => panic!("未知对象类型 {other}"),
    };
    let mut stmt = db.conn().prepare(sql).unwrap();
    stmt.query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

fn scalar_i64(db: &Db, sql: &str) -> i64 {
    db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// 置入跨外键的最小数据集：team/role/user/account/attachment/contract。
/// attachment 被 contract 引用，用来验证回滚时的 DROP 顺序与 FK 开关。
fn seed_minimal(db: &Db) {
    let now = "2026-06-01T00:00:00Z";
    let conn = db.conn();
    conn.execute(
        "INSERT INTO team (id, name, path, created_at, updated_at) VALUES ('T', '总部', '/root/', ?1, ?1)",
        [now],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO role (id, code, name, scope, permissions_json, created_at, updated_at)
         VALUES ('R', 'admin', '管理员', 'all', '{}', ?1, ?1)",
        [now],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO user (id, login, display_name, email, password_hash, pwd_changed_at, role_id, team_id, created_at, updated_at)
         VALUES ('U', 'u1', '用户一', 'u1@example.com', 'hash', ?1, 'R', 'T', ?1, ?1)",
        [now],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO account (id, name, norm_name, owner_id, team_id, created_at, created_by, updated_at, updated_by, origin_device_id)
         VALUES ('A', '门禁客户', '门禁客户', 'U', 'T', ?1, 'U', ?1, 'U', 'dev-s2')",
        [now],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO attachment (id, entity_type, entity_id, file_name, size_bytes, content_hash, storage_key, created_at, created_by, updated_at, updated_by, origin_device_id)
         VALUES ('AT', 'account', 'A', 'probe.pdf', 1, 'sha256-probe', 'blob/sh/a2/sha256-probe', ?1, 'U', ?1, 'U', 'dev-s2')",
        [now],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO contract (id, contract_no, title, account_id, attachment_id, sign_date, start_date, end_date, created_at, created_by, updated_at, updated_by, origin_device_id)
         VALUES ('C', 'HT-S2-001', '门禁合同', 'A', 'AT', '2026-06-01', '2026-06-01', '2026-06-01', ?1, 'U', ?1, 'U', 'dev-s2')",
        [now],
    )
    .unwrap();
}

#[test]
fn test_s2_migration_roundtrip() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("s2-roundtrip.db");
    let key = test_key();
    let mut db = Db::open(&path, &key).unwrap();

    assert_eq!(db.user_version().unwrap(), 0, "新库 user_version 应为 0");
    assert!(object_names(&db, "table").is_empty(), "迁移前不应有用户表");

    // up：0 → 6（0006 作为第 5 项；B2 的 0005 号段注册在 0006 之后，作为第 6 项）
    db.migrate().unwrap();
    assert_eq!(db.user_version().unwrap(), 6);
    assert_eq!(
        MIGRATIONS.len(),
        6,
        "应有 0001_init + 0002_triggers + 0003_sync_client + 0004_identity_admin + 0006_perf_indexes + 0005_attachments_blob 六个迁移"
    );
    let up_tables = object_names(&db, "table");
    assert_eq!(
        up_tables.len(),
        44,
        "22 张业务表 + 13 张支撑表 + 3 张同步驱动表 + 6 张附件 blob/引用表，实际 {}",
        up_tables.len()
    );
    for table in BUSINESS_TABLES {
        assert!(
            up_tables.iter().any(|name| name == table),
            "缺业务表 {table}"
        );
    }
    for table in SUPPORT_TABLES {
        assert!(
            up_tables.iter().any(|name| name == table),
            "缺支撑表 {table}"
        );
    }
    assert_eq!(
        object_names(&db, "trigger").len(),
        11,
        "只追加/单值列触发器应为 11 个"
    );
    let integrity: String = db
        .conn()
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");

    // 迁移幂等：重复 up 不报错、版本不漂移
    db.migrate().unwrap();
    assert_eq!(db.user_version().unwrap(), 6);
    assert_eq!(object_names(&db, "table").len(), 44);

    // 置入跨外键数据，验证回滚不会因 DROP 顺序失败（attachment 被 contract 引用）
    seed_minimal(&db);
    assert_eq!(
        scalar_i64(&db, "SELECT count(*) FROM pragma_foreign_key_check"),
        0
    );

    // down：5 → 0
    db.migrate_down_all().unwrap();
    assert_eq!(db.user_version().unwrap(), 0);
    assert!(object_names(&db, "table").is_empty(), "回滚后不应有用户表");
    assert!(
        object_names(&db, "trigger").is_empty(),
        "回滚后不应有触发器"
    );
    assert_eq!(
        scalar_i64(&db, "PRAGMA foreign_keys"),
        1,
        "回滚后应恢复外键校验"
    );

    // 空库再回滚是 no-op
    db.migrate_down_all().unwrap();
    assert_eq!(db.user_version().unwrap(), 0);
    assert!(object_names(&db, "table").is_empty());

    // 再次 up：结构完整、旧数据已随回滚清空
    db.migrate().unwrap();
    assert_eq!(db.user_version().unwrap(), 6);
    assert_eq!(object_names(&db, "table").len(), 44);
    assert_eq!(scalar_i64(&db, "SELECT count(*) FROM account"), 0);
}

#[test]
fn test_s2_conditional_unique_and_append_only_boundary() {
    let dir = TempDir::new().unwrap();
    let mut db = Db::open(&dir.path().join("s2-constraints.db"), &test_key()).unwrap();
    db.migrate().unwrap();
    seed_minimal(&db);
    let now = "2026-06-01T00:00:00Z";

    // 条件唯一索引的谓词必须写进 DDL
    for (index, predicate) in [
        (
            "ux_contact_primary",
            "WHERE is_primary = 1 AND deleted_at IS NULL",
        ),
        (
            "ux_account_domain",
            "WHERE deleted_at IS NULL AND domain IS NOT NULL",
        ),
        ("ux_contract_line_seq", "WHERE deleted_at IS NULL"),
        ("ux_custom_value", "WHERE deleted_at IS NULL"),
    ] {
        let sql: String = db
            .conn()
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='index' AND name=?1",
                [index],
                |r| r.get(0),
            )
            .unwrap_or_else(|e| panic!("缺条件唯一索引 {index}：{e}"));
        assert!(sql.contains(predicate), "{index} 谓词不符：{sql}");
        assert!(sql.contains("WHERE"), "{index} 不是条件唯一索引：{sql}");
    }

    // 域名条件唯一：软删前重复插入失败；软删后可复用
    db.conn()
        .execute(
            "INSERT INTO account (id, name, norm_name, domain, owner_id, team_id, created_at, created_by, updated_at, updated_by, origin_device_id)
             VALUES ('A2', '域名客户二', '域名客户二', 'example.com', 'U', 'T', ?1, 'U', ?1, 'U', 'dev-s2')",
            [now],
        )
        .unwrap();
    let dup = db.conn().execute(
        "INSERT INTO account (id, name, norm_name, domain, owner_id, team_id, created_at, created_by, updated_at, updated_by, origin_device_id)
         VALUES ('A3', '域名客户三', '域名客户三', 'example.com', 'U', 'T', ?1, 'U', ?1, 'U', 'dev-s2')",
        [now],
    );
    assert!(dup.is_err(), "同域名且均未软删时应被条件唯一索引拒绝");
    db.conn()
        .execute(
            "UPDATE account SET deleted_at='2026-07-01T00:00:00Z' WHERE id='A2'",
            [],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO account (id, name, norm_name, domain, owner_id, team_id, created_at, created_by, updated_at, updated_by, origin_device_id)
             VALUES ('A3', '域名客户三', '域名客户三', 'example.com', 'U', 'T', ?1, 'U', ?1, 'U', 'dev-s2')",
            [now],
        )
        .unwrap();

    // contact.is_primary：每客户最多 1 个 true；软删后可重新指定
    db.conn()
        .execute(
            "INSERT INTO contact (id, account_id, name, mobile, is_primary, created_at, created_by, updated_at, updated_by, origin_device_id)
             VALUES ('CT1', 'A', '主联系人一', '13800000001', 1, ?1, 'U', ?1, 'U', 'dev-s2')",
            [now],
        )
        .unwrap();
    let second_primary = db.conn().execute(
        "INSERT INTO contact (id, account_id, name, mobile, is_primary, created_at, created_by, updated_at, updated_by, origin_device_id)
         VALUES ('CT2', 'A', '主联系人二', '13800000002', 1, ?1, 'U', ?1, 'U', 'dev-s2')",
        [now],
    );
    assert!(
        second_primary.is_err(),
        "同一客户第二个 is_primary=true 应被拒绝"
    );
    db.conn()
        .execute(
            "UPDATE contact SET deleted_at='2026-07-01T00:00:00Z' WHERE id='CT1'",
            [],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO contact (id, account_id, name, mobile, is_primary, created_at, created_by, updated_at, updated_by, origin_device_id)
             VALUES ('CT3', 'A', '主联系人三', '13800000003', 1, ?1, 'U', ?1, 'U', 'dev-s2')",
            [now],
        )
        .unwrap();

    // 只追加表：change_log 无行级 row_version/deleted_at，只有实体变更元数据列
    let mut stmt = db.conn().prepare("PRAGMA table_info(change_log)").unwrap();
    let change_log_cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    for forbidden in ["row_version", "deleted_at"] {
        assert!(
            !change_log_cols.iter().any(|c| c == forbidden),
            "change_log 不应有 {forbidden}"
        );
    }
    assert!(
        change_log_cols.iter().any(|c| c == "entity_row_version"),
        "change_log 应记录实体变更后的版本"
    );
    assert!(
        change_log_cols.iter().any(|c| c == "entity_deleted_at"),
        "change_log 应记录实体墓碑时间"
    );
    db.conn()
        .execute(
            "INSERT INTO change_log (entity, entity_id, op, entity_row_version, payload, payload_hash, device_id, at)
             VALUES ('account', 'A', 'upsert', 1, '{}', 'hash', 'dev-s2', ?1)",
            [now],
        )
        .unwrap();
    assert!(
        db.conn()
            .execute("UPDATE change_log SET op='delete'", [])
            .is_err(),
        "change_log 禁 UPDATE"
    );
    assert!(
        db.conn().execute("DELETE FROM change_log", []).is_err(),
        "change_log 禁 DELETE"
    );
}

#[test]
fn test_s2_sqlcipher_file_ciphertext_and_reopen() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("s2-cipher.db");
    let key = test_key();
    let mut db = Db::open(&path, &key).unwrap();
    db.migrate().unwrap();

    let cipher_version: String = db
        .conn()
        .query_row("PRAGMA cipher_version", [], |r| r.get(0))
        .unwrap_or_default();
    // 普通 SQLite 没有 cipher_version；返回 4.x.y 版本号即证明链接的是 SQLCipher。
    assert!(
        !cipher_version.trim().is_empty(),
        "PRAGMA cipher_version 为空：不是 SQLCipher"
    );
    let major = cipher_version
        .split('.')
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    assert!(
        major >= 3,
        "cipher_version 不是预期格式：{cipher_version:?}"
    );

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
    db.conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    drop(db);

    let raw = std::fs::read(&path).unwrap();
    assert!(
        !raw.starts_with(b"SQLite format 3\0"),
        "SQLCipher 库文件不应有 SQLite 明文头"
    );
    for probe in ASCII_PROBES {
        assert!(
            !contains_bytes(&raw, probe.as_bytes()),
            "库文件出现明文探针：{probe}"
        );
    }
    assert!(
        !contains_bytes(&raw, CN_PROBE.as_bytes()),
        "库文件出现中文明文探针"
    );
    assert!(
        !contains_bytes(&raw, TEST_KEY_HEX.as_bytes()),
        "库文件出现明文测试密钥"
    );

    // 错误密钥打不开；正确密钥重开后可读回探针
    assert!(
        Db::open(&path, &MasterKey::generate()).is_err(),
        "错误密钥应无法打开 SQLCipher 库"
    );
    let reopened = Db::open(&path, &key).unwrap();
    let name: String = reopened
        .conn()
        .query_row(
            "SELECT name FROM product WHERE code='S2-PROBE-CODE-0'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(name, ASCII_PROBES[0]);
    assert_eq!(
        scalar_i64(&reopened, "SELECT count(*) FROM product"),
        ASCII_PROBES.len() as i64
    );
}
