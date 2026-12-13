use crm_core::models::*;
use crm_core::ports::{Files, Fx, Notifier, Ports, Repository};
use crm_core::store;
use crm_core::sync;
use crm_core::testkit::*;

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

#[test]
fn test_r014_no_absolute_paths() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let out = std::process::Command::new("python3")
        .arg(repo.join("scripts/static_check.py"))
        .arg("--repo")
        .arg(&repo)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "静态检查失败：{stdout}");
    for name in ["K1 业务 SQL 无绝对路径", "K1 附件内容寻址字段"] {
        assert!(stdout.contains(name), "缺少 {name}");
    }
    let ddl = std::fs::read_to_string(repo.join("migrations/0001_init.sql")).unwrap();
    for token in ["content_hash", "storage_key", "storage_kind"] {
        assert!(ddl.contains(token));
    }
    assert!(!ddl.contains("/mnt/") && !ddl.contains("/home/"));
}

#[test]
fn test_r014_layering_and_ports() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let out = std::process::Command::new("python3")
        .arg(repo.join("scripts/static_check.py"))
        .arg("--repo")
        .arg(&repo)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    assert!(stdout.contains("K2 领域核不依赖 UI/OS"));

    let fx = fixture();
    let ports = Ports::mock(fx.admin.clone());
    assert_eq!(
        ports.identity.current_actor().unwrap().user_id,
        fx.admin.user_id
    );
    ports
        .notifier
        .notify(&fx.admin.user_id, "标题", "正文", None)
        .unwrap();
    let key = ports.files.put_blob(b"hello-blob").unwrap();
    assert_eq!(ports.files.read_blob(&key).unwrap(), b"hello-blob");
    assert_eq!(
        ports.fx.rate_micro("USD", "CNY", "2026-06-01").unwrap(),
        Some(7_100_000)
    );
    assert!(!ports
        .repository
        .account_exists(&crm_core::Id::new())
        .unwrap());
}

#[test]
fn test_r014_common_columns_and_append_only() {
    let mut fx = fixture();
    {
        let conn = fx.db.conn();
        for table in BUSINESS_TABLES {
            let mut stmt = conn
                .prepare(&format!("PRAGMA table_info({table})"))
                .unwrap();
            let cols: Vec<String> = stmt
                .query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .map(|r| r.unwrap())
                .collect();
            if *table == "stage_history"
                || *table == "saved_view"
                || *table == "audit_log"
                || *table == "merge_log"
            {
                assert!(
                    !cols.iter().any(|c| c == "row_version"),
                    "{table} 是只追加表"
                );
                continue;
            }
            for col in [
                "updated_at",
                "row_version",
                "origin_device_id",
                "deleted_at",
            ] {
                assert!(cols.iter().any(|c| c == col), "{table} 缺公共列 {col}");
            }
        }
    }
    let admin = fx.admin.clone();
    store::create_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        NewAccount {
            name: "审计触发器客户".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let conn = fx.db.conn();
    conn.execute(
        "INSERT INTO stage_history (id, opportunity_id, from_stage, to_stage, changed_by, changed_at) VALUES ('01HX0000000000000000000001','01HX0000000000000000000002',NULL,'S1','system','2026-06-01T00:00:00Z')",
        [],
    )
    .unwrap();
    assert!(
        conn.execute("UPDATE audit_log SET result='error'", [])
            .is_err(),
        "audit_log 禁 UPDATE"
    );
    assert!(
        conn.execute("DELETE FROM audit_log", []).is_err(),
        "audit_log 禁 DELETE"
    );
    assert!(conn
        .execute("UPDATE stage_history SET to_stage='W'", [])
        .is_err());
    assert!(conn.execute("DELETE FROM stage_history", []).is_err());
    assert!(conn
        .execute("UPDATE change_log SET op='delete'", [])
        .is_err());
    assert!(crm_core::Id::from_str_checked("1").is_err());
    assert!(crm_core::Id::from_str_checked(&crm_core::Id::new().as_str()).is_ok());
    assert_eq!(crm_core::Id::new().as_str().len(), 26);
    let ddl = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("migrations/0001_init.sql"),
    )
    .unwrap();
    let autoinc = ddl
        .lines()
        .filter(|l| !l.trim_start().starts_with("--") && l.contains("AUTOINCREMENT"))
        .count();
    assert_eq!(autoinc, 1, "仅 change_log.seq 可自增");
    let _ = store::cache_epoch(conn, "account");
}

#[test]
fn test_r014_sync_payload_shape() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let out = store::create_account(
        &mut fx.db,
        &rep,
        &now,
        NewAccount {
            name: "同步载荷客户".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let store::CreateAccountOutcome::Created(account) = out else {
        panic!()
    };
    store::update_account(
        &mut fx.db,
        &rep,
        &now,
        &account.id,
        AccountPatch {
            phone: Some("13800001111".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    let page = sync::pull(&fx.db, &admin, 0, 500).unwrap();
    assert!(!page.changes.is_empty());
    let change = page
        .changes
        .iter()
        .find(|c| c.entity == "account" && c.entity_id == account.id.as_str())
        .unwrap();
    assert!(change.fields.get("row_version").is_some());
    assert!(change.fields.get("updated_at").is_some());
    assert!(change.fields.get("phone").is_some());
    for forbidden in ["ui", "layout", "columns", "widgets", "form_state"] {
        assert!(
            change.fields.get(forbidden).is_none(),
            "增量包不应含 UI 结构：{forbidden}"
        );
    }
    let payload: String = fx
        .db
        .conn()
        .query_row(
            "SELECT payload FROM change_log ORDER BY seq DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!payload.contains("layout") && !payload.contains("widget"));
}
