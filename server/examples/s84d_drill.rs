//! S8.4-D 证据用写入器：在指定加密库上通过统一写入链创建客户，供 base+增量恢复演练。
//! 连接在多个 batch 之间保持打开，避免“最后一个连接关闭”触发 WAL checkpoint。
//! 用法：CRM_DB=... CRM_KEY_HEX=... cargo run -p crm-server --example s84d_drill -- \
//!   --accounts 30 --batch 10 --interval-ms 1500 --after-ms 1500 --marker-dir target/s8_4d/markers
use crm_core::foundation::{utc_now_iso, Id, Locale};
use crm_core::models::{Actor, NewAccount, RoleCode, Scope};
use crm_core::store::{self, Db};
use crm_server::bootstrap;
use serde_json::json;

struct Opts {
    accounts: usize,
    batch: usize,
    interval_ms: u64,
    after_ms: u64,
    marker_dir: Option<String>,
    prefix: String,
}

fn parse_args() -> Opts {
    let raw: Vec<String> = std::env::args().collect();
    let mut o = Opts {
        accounts: 1,
        batch: 1,
        interval_ms: 0,
        after_ms: 0,
        marker_dir: None,
        prefix: "drill".into(),
    };
    let mut i = 1;
    while i < raw.len() {
        let value = raw.get(i + 1);
        match raw[i].as_str() {
            "--accounts" => {
                o.accounts = value.and_then(|v| v.parse().ok()).unwrap_or(1);
                i += 2;
            }
            "--batch" => {
                o.batch = value.and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
                i += 2;
            }
            "--interval-ms" => {
                o.interval_ms = value.and_then(|v| v.parse().ok()).unwrap_or(0);
                i += 2;
            }
            "--after-ms" => {
                o.after_ms = value.and_then(|v| v.parse().ok()).unwrap_or(0);
                i += 2;
            }
            "--marker-dir" => {
                o.marker_dir = value.cloned();
                i += 2;
            }
            "--prefix" => {
                o.prefix = value.cloned().unwrap_or_else(|| "drill".into());
                i += 2;
            }
            _ => i += 1,
        }
    }
    o
}

fn main() {
    let opts = parse_args();
    let (mut db, _key) = match bootstrap::open_from_env() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("打开库失败：{e}");
            std::process::exit(2);
        }
    };
    if let Err(e) = bootstrap::ensure_admin(&mut db, "AdminPassw0rd!") {
        eprintln!("初始化管理员失败：{e:?}");
        std::process::exit(2);
    }
    let actor = match admin_actor(&db) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("读取管理员失败：{e}");
            std::process::exit(2);
        }
    };
    if let Some(dir) = &opts.marker_dir {
        let _ = std::fs::create_dir_all(dir);
    }
    let now = utc_now_iso();
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%.3fZ").to_string();
    let mut created = 0usize;
    let mut done = 0usize;
    let total_batches = opts.accounts.div_ceil(opts.batch);
    for batch in 0..total_batches {
        let take = opts.batch.min(opts.accounts - done);
        for i in 0..take {
            let input = NewAccount {
                name: format!("{}-{stamp}-{:03}", opts.prefix, done + i),
                ..Default::default()
            };
            match store::create_account(&mut db, &actor, &now, input) {
                Ok(store::CreateAccountOutcome::Created(_)) => created += 1,
                Ok(store::CreateAccountOutcome::Duplicates(d)) => {
                    eprintln!("跳过重复候选 {} 个", d.len());
                }
                Err(e) => {
                    eprintln!("创建客户失败：{}", e.message);
                    std::process::exit(2);
                }
            }
        }
        done += take;
        if let Some(dir) = &opts.marker_dir {
            let _ = std::fs::write(
                std::path::Path::new(dir).join(format!("batch-{}.done", batch + 1)),
                format!("{done}\n"),
            );
        }
        eprintln!(
            "batch {}/{} created, total {done}",
            batch + 1,
            total_batches
        );
        let sleep_ms = if batch + 1 == total_batches {
            opts.after_ms
        } else {
            opts.interval_ms
        };
        if sleep_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(sleep_ms));
        }
    }
    println!(
        "{}",
        json!({"ok": true, "created": created, "requested": opts.accounts, "prefix": opts.prefix, "db": std::env::var("CRM_DB").unwrap_or_default()})
    );
}

fn admin_actor(db: &Db) -> Result<Actor, String> {
    let (id, display, role, scope, team_id, team_path): (
        String,
        String,
        String,
        String,
        String,
        String,
    ) = db
        .conn()
        .query_row(
            "SELECT u.id, u.display_name, r.code, r.scope, u.team_id, t.path
             FROM user u JOIN role r ON r.id=u.role_id JOIN team t ON t.id=u.team_id
             WHERE r.code='admin' AND u.deleted_at IS NULL LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .map_err(|e| e.to_string())?;
    Ok(Actor {
        user_id: Id::from_str_checked(&id).map_err(|e| e.message)?,
        display_name: display,
        role: RoleCode::parse(&role).map_err(|e| e.message)?,
        scope: Scope::parse(&scope).map_err(|e| e.message)?,
        team_id: Id::from_str_checked(&team_id).map_err(|e| e.message)?,
        team_path,
        device_id: "s84d-drill".into(),
        locale: Locale::ZhCn,
    })
}
