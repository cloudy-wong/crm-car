//! 六项性能实测（P95）：列表 / 搜索 / 保存 / 导入 5 万 / 报表 / 启动。
use crm_core::models::*;
use crm_core::store::{self, Db};
use crm_core::testkit::test_key;
use crm_server::{auth, bootstrap};
use serde_json::json;
use std::time::Instant;

fn p95(mut samples: Vec<f64>) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let idx = ((samples.len() as f64) * 0.95).ceil() as usize;
    samples[idx.saturating_sub(1).min(samples.len() - 1)]
}

fn main() {
    let db_path = std::env::var("CRM_DB").unwrap_or_else(|_| "data/crm-bench.db".into());
    let password = std::env::var("CRM_ADMIN_PASSWORD").unwrap_or_else(|_| "AdminPassw0rd!".into());
    let key = std::env::var("CRM_KEY_HEX")
        .ok()
        .and_then(|h| crm_core::crypto::MasterKey::from_hex(&h).ok())
        .unwrap_or_else(test_key);

    // 启动至可操作：开库 + 迁移 + 读取登录用户 + 口令校验
    let t0 = Instant::now();
    let mut db = Db::open(std::path::Path::new(&db_path), &key).expect("open db");
    db.migrate().expect("migrate");
    let admin: Option<(String, String)> = db
        .conn()
        .query_row("SELECT u.id, u.password_hash FROM user u JOIN role r ON r.id=u.role_id WHERE r.code='admin' LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .ok();
    let (admin_id, hash) = admin.expect("需要先运行 scripts/seed.sh 并初始化 admin");
    let _ = auth::verify_password(&hash, &password);
    let startup_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let admin_id = crm_core::Id::from_str_checked(&admin_id).unwrap();
    let user = store::load_user(db.conn(), &admin_id).unwrap();
    let actor = store::actor_from_user(&user, "bench");

    let counts = json!({
        "accounts": count(&db, "account"),
        "contacts": count(&db, "contact"),
        "opportunities": count(&db, "opportunity"),
        "activities": count(&db, "activity"),
    });

    // 客户列表首屏（50 行）
    let mut list_samples = Vec::new();
    let sql = "SELECT id, name, status, industry, level, owner_id, updated_at FROM account WHERE deleted_at IS NULL ORDER BY updated_at DESC LIMIT 50";
    for _ in 0..40 {
        let t = Instant::now();
        let mut stmt = db.conn().prepare_cached(sql).unwrap();
        let rows: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        std::hint::black_box(rows);
        list_samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }

    // 关键词搜索（前缀）
    let mut search_samples = Vec::new();
    for i in 0..40 {
        let term = format!("性能客户{}%", i % 9);
        let t = Instant::now();
        let mut stmt = db
            .conn()
            .prepare_cached("SELECT id FROM account WHERE norm_name LIKE ?1 LIMIT 50")
            .unwrap();
        let rows: Vec<String> = stmt
            .query_map([term], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        std::hint::black_box(rows);
        search_samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }

    // 表单保存（含审计）
    let mut save_samples = Vec::new();
    let ids: Vec<String> = {
        let mut stmt = db
            .conn()
            .prepare("SELECT id FROM account ORDER BY id LIMIT 30")
            .unwrap();
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
        rows.collect::<std::result::Result<Vec<_>, _>>().unwrap()
    };
    for (i, id) in ids.iter().enumerate() {
        let t = Instant::now();
        let id = crm_core::Id::from_str_checked(id).unwrap();
        store::update_account(
            &mut db,
            &actor,
            &format!("2026-06-01T00:00:{:02}Z", i % 60),
            &id,
            AccountPatch {
                phone: Some(format!("137{:08}", i)),
                ..Default::default()
            },
            None,
        )
        .unwrap();
        save_samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }

    // 报表计算
    let t = Instant::now();
    let metrics =
        crm_core::metrics::compute_all(db.conn(), "2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z")
            .unwrap();
    let report_ms = t.elapsed().as_secs_f64() * 1000.0;

    // 导入 5 万行
    let import_rows = 50_000usize;
    let mut csv = String::from("name,phone,email,tax_no\n");
    for i in 0..import_rows {
        csv.push_str(&format!(
            "导入客户{i:06},136{:08},u{i}@example.com,91310000{:08}X\n",
            i % 100_000_000,
            i % 100_000_000
        ));
    }
    let bytes = csv.as_bytes();
    let mapping = json!({"columns": {"name": "name", "phone": "phone", "email": "email", "tax_no": "tax_no"}});
    let t = Instant::now();
    let preview = crm_core::import::preview_import(
        &mut db,
        &actor,
        "2026-06-01T00:00:00Z",
        "perf-import.csv",
        &crm_core::import::import_file_hash(bytes),
        "account",
        bytes,
        &mapping,
        DupStrategy::Skip,
    )
    .unwrap();
    let commit = crm_core::import::commit_import(
        &mut db,
        &actor,
        "2026-06-01T00:00:00Z",
        &preview.batch_id,
        bytes,
    )
    .unwrap();
    let import_secs = t.elapsed().as_secs_f64();

    let list_p95 = p95(list_samples);
    let search_p95 = p95(search_samples);
    let save_p95 = p95(save_samples);
    let out = json!({
        "ok": true,
        "db": db_path,
        "dataset": counts,
        "startup_ms": startup_ms,
        "list_p95_ms": list_p95,
        "search_p95_ms": search_p95,
        "save_p95_ms": save_p95,
        "report_ms": report_ms,
        "import_50000_secs": import_secs,
        "import_created": commit["created"],
        "metrics_count": metrics.len(),
        "targets": {
            "list_p95_ms": 1500.0, "search_p95_ms": 500.0, "save_p95_ms": 300.0,
            "report_ms": 2000.0, "import_50000_secs": 600.0, "startup_ms": 5000.0
        },
        "pass": {
            "list": list_p95 <= 1500.0,
            "search": search_p95 <= 500.0,
            "save": save_p95 <= 300.0,
            "report": report_ms <= 2000.0,
            "import": import_secs <= 600.0,
            "startup": startup_ms <= 5000.0
        }
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}

fn count(db: &Db, table: &str) -> i64 {
    db.conn()
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap_or(0)
}
