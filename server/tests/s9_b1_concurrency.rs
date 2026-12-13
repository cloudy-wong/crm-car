//! S9.B1 30 人并发：WAL/PRAGMA、读池、写串行与乐观锁、锁预算 503、压测脚本反例。
mod common;

use axum::http::StatusCode;
use axum::response::IntoResponse;
use crm_core::foundation::{parse_iso, Id};
use crm_core::models::Actor;
use crm_core::ports::MemoryFiles;
use crm_core::testkit::{fixture, test_key};
use crm_core::FixedClock;
use crm_server::state::ServerState;
use serde_json::{json, Value};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use common::Ctx;

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime")
        .block_on(future)
}

fn seed_account(ctx: &Ctx, owner: &Actor, name: &str) -> String {
    let db = ctx.state.write().expect("write guard");
    let id = Id::new();
    db.conn()
        .execute(
            "INSERT INTO account (id,name,norm_name,industry,status,owner_id,team_id,source,level,depth,created_at,created_by,updated_at,updated_by,row_version,origin_device_id) VALUES (?1,?2,?3,'其他','active',?4,?5,'自建','C',1,?6,?7,?6,?7,1,?8)",
            rusqlite::params![
                id.as_str(),
                name,
                crm_core::rules::normalize_name(name),
                owner.user_id.as_str(),
                owner.team_id.as_str(),
                ctx.actors.now,
                owner.user_id.as_str(),
                owner.device_id,
            ],
        )
        .expect("insert account");
    id.as_str().to_string()
}

fn new_isolated_state(retries: u32, backoff_ms: u64) -> (Arc<ServerState>, tempfile::TempDir) {
    let (db, dir, actors) = fixture().into_parts();
    let state = ServerState::with_limits(
        db,
        Arc::new(MemoryFiles::new()),
        test_key(),
        Arc::new(FixedClock::new(parse_iso(&actors.now).expect("clock"))),
        retries,
        backoff_ms,
    );
    (Arc::new(state), dir)
}

/// PRAGMA 实际生效：journal_mode=wal、synchronous=NORMAL、foreign_keys=ON、busy_timeout 可配。
#[test]
fn s9_b1_wal_and_busy_timeout() {
    let ctx = Ctx::new();
    let db = ctx.state.write().expect("write guard");
    let mode: String = db
        .conn()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .expect("journal_mode");
    assert_eq!(mode.to_lowercase(), "wal", "journal_mode={mode}");
    let sync: i64 = db
        .conn()
        .query_row("PRAGMA synchronous", [], |r| r.get(0))
        .expect("synchronous");
    assert_eq!(sync, 1, "synchronous 应为 NORMAL(1)，实际 {sync}");
    let fk: i64 = db
        .conn()
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .expect("foreign_keys");
    assert_eq!(fk, 1, "foreign_keys 应开启");
    let busy: i64 = db
        .conn()
        .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
        .expect("busy_timeout");
    assert_eq!(busy as u64, ctx.state.busy_timeout_ms);
    assert!(busy >= 1000, "busy_timeout 至少 1s，实际 {busy}ms");
    let autocheckpoint: i64 = db
        .conn()
        .query_row("PRAGMA wal_autocheckpoint", [], |r| r.get(0))
        .expect("wal_autocheckpoint");
    assert_eq!(autocheckpoint as u64, ctx.state.wal_autocheckpoint);
    assert_eq!(
        autocheckpoint, 10000,
        "检查点页数默认维持 10000（1000 经 A/B 推翻）"
    );
    drop(db);

    // 文件库会开 >1 个只读连接，且读连接物理只读。
    assert!(
        ctx.state.read_pool_len() > 1,
        "read_pool={}",
        ctx.state.read_pool_len()
    );
    let read = block_on(ctx.state.read()).expect("read guard");
    let query_only: i64 = read
        .conn()
        .query_row("PRAGMA query_only", [], |r| r.get(0))
        .expect("query_only");
    assert_eq!(query_only, 1);
}

/// 不同行并发写全部成功且各 +1；同一行同 base_row_version 并发只有 1 个成功、其余 409。
#[test]
fn s9_b1_concurrent_write_no_lost_update() {
    let ctx = Ctx::new();
    let ctx = &ctx;
    let token = block_on(ctx.token("rep"));
    let rows: Vec<String> = (0..5)
        .map(|i| seed_account(&ctx, &ctx.actors.rep, &format!("并发不同行{i}")))
        .collect();

    let mut statuses = Vec::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = rows
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let token = token.clone();
                let uri = format!("/accounts/{id}");
                let body =
                    json!({"expected_row_version": 1, "patch": {"name": format!("并发改名{i}")}});
                scope.spawn(move || {
                    block_on(ctx.call(axum::http::Method::PATCH, &uri, Some(&token), Some(body)))
                })
            })
            .collect();
        for handle in handles {
            let (status, body) = handle.join().expect("thread");
            assert_eq!(
                status,
                StatusCode::OK,
                "body={}",
                String::from_utf8_lossy(&body)
            );
            statuses.push(status);
        }
    });
    assert_eq!(statuses.len(), 5);
    {
        let db = ctx.state.write().expect("write guard");
        for id in &rows {
            let version: i64 = db
                .conn()
                .query_row("SELECT row_version FROM account WHERE id=?1", [id], |r| {
                    r.get(0)
                })
                .expect("row_version");
            assert_eq!(version, 2, "行 {id} 未按 +1 递增");
        }
    }

    // 同一行、同一 base_row_version 的并发保存：只有 1 个 200，其余 409。
    let same = seed_account(&ctx, &ctx.actors.rep, "并发同一行");
    let uri = format!("/accounts/{same}");
    let mut same_statuses = Vec::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|i| {
                let token = token.clone();
                let uri = uri.clone();
                let body =
                    json!({"expected_row_version": 1, "patch": {"name": format!("同行改名{i}")}});
                scope.spawn(move || {
                    block_on(ctx.call(axum::http::Method::PATCH, &uri, Some(&token), Some(body)))
                })
            })
            .collect();
        for handle in handles {
            same_statuses.push(handle.join().expect("thread").0);
        }
    });
    let ok = same_statuses
        .iter()
        .filter(|s| **s == StatusCode::OK)
        .count();
    let conflict = same_statuses
        .iter()
        .filter(|s| **s == StatusCode::CONFLICT)
        .count();
    assert_eq!(ok, 1, "同一版本并发成功数必须为 1，实际 {ok}");
    assert_eq!(conflict, 3, "其余必须 409，实际 {conflict}");
}

/// 读池并行：持有一个读 guard 时仍能取到另一个连接；并发 GET 无 5xx。
#[test]
fn s9_b1_read_pool_parallel() {
    let ctx = Ctx::new();
    let ctx = &ctx;
    assert!(ctx.state.read_pool_len() > 1);
    let first = block_on(ctx.state.read()).expect("read guard 1");
    let second = block_on(ctx.state.read()).expect("read guard 2（不应被串行阻塞）");
    drop((first, second));

    let token = block_on(ctx.token("rep"));
    let mut statuses = Vec::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let token = token.clone();
                scope.spawn(move || {
                    block_on(ctx.call(axum::http::Method::GET, "/accounts", Some(&token), None))
                })
            })
            .collect();
        for handle in handles {
            statuses.push(handle.join().expect("thread").0);
        }
    });
    for status in statuses {
        assert_eq!(status, StatusCode::OK);
    }
}

/// 锁预算：超预算返回 503 + db_busy；预算内释放后 HTTP 写请求成功 200。
#[test]
fn s9_b1_busy_retry_bounded() {
    let (state, _dir) = new_isolated_state(2, 2);
    let held = state.db.lock().expect("hold write mutex");
    let err = match state.write() {
        Ok(_) => panic!("写锁被占用时应超预算返回错误"),
        Err(err) => err,
    };
    let response = err.into_response();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = block_on(axum::body::to_bytes(response.into_body(), 1 << 20)).expect("body");
    let value: Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(value["error"], "DB_BUSY");
    assert_eq!(value["details"]["code"], "db_busy");
    drop(held);

    // 预算内：另起线程短暂持有写锁，主线程重试后必须拿到写连接。
    let (state2, _dir2) = new_isolated_state(200, 5);
    std::thread::scope(|scope| {
        let holder = state2.clone();
        let handle = scope.spawn(move || {
            let guard = holder.db.lock().expect("hold");
            std::thread::sleep(Duration::from_millis(80));
            drop(guard);
        });
        std::thread::sleep(Duration::from_millis(10));
        let mut acquired = false;
        for _ in 0..400 {
            if let Ok(guard) = state2.write() {
                drop(guard);
                acquired = true;
                break;
            }
        }
        assert!(acquired, "预算内重试应拿到写锁");
        handle.join().expect("holder");
    });

    // HTTP 端到端：写锁被短暂占用时，请求在锁释放后返回 200（auth 先等锁，再走有界写锁）。
    let ctx = Ctx::new();
    let ctx = &ctx;
    let token = block_on(ctx.token("rep"));
    let account = seed_account(&ctx, &ctx.actors.rep, "锁预算HTTP");
    let uri = format!("/accounts/{account}");
    std::thread::scope(|scope| {
        let (ready_tx, ready_rx) = mpsc::channel();
        let holder = ctx.state.clone();
        let handle = scope.spawn(move || {
            let guard = holder.db.lock().expect("hold http");
            ready_tx.send(()).expect("signal");
            std::thread::sleep(Duration::from_millis(120));
            drop(guard);
        });
        ready_rx.recv().expect("locked");
        let body = json!({"expected_row_version": 1, "patch": {"name": "锁预算HTTP改名"}});
        let (status, payload) =
            block_on(ctx.call(axum::http::Method::PATCH, &uri, Some(&token), Some(body)));
        assert_eq!(
            status,
            StatusCode::OK,
            "body={}",
            String::from_utf8_lossy(&payload)
        );
        handle.join().expect("holder");
    });
}

/// 压测脚本反例：--self-test-failure 必须 exit 非 0 且 JSON status=failed（同一判定函数）。
#[test]
fn s9_b1_load_report_guard() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("repo root");
    let dir = tempfile::TempDir::new().expect("tempdir");
    let out = dir.path().join("s9-load-selftest.json");
    let status = std::process::Command::new("bash")
        .arg("scripts/s9_load.sh")
        .arg("--self-test-failure")
        .arg("--out")
        .arg(&out)
        .current_dir(repo)
        .status()
        .expect("run s9_load.sh");
    assert!(!status.success(), "--self-test-failure 必须 exit 非 0");
    let text = std::fs::read_to_string(&out).expect("report");
    let report: Value = serde_json::from_str(&text).expect("report json");
    assert_eq!(report["status"], "failed");
    assert!(!report["failures"].as_array().expect("failures").is_empty());
}
