//! M12 备份/恢复 CLI：加密备份、只读校验、恢复演练（清单比对）、定时调度一步。
//!
//! 用法：
//!   CRM_KEY_HEX=... cargo run -p crm-server --bin crm-backup -- backup  data/crm.db /backup/crm-20261213.db
//!   CRM_KEY_HEX=... cargo run -p crm-server --bin crm-backup -- verify  /backup/crm-20261213.db
//!   CRM_KEY_HEX=... cargo run -p crm-server --bin crm-backup -- restore /backup/crm-20261213.db /tmp/crm-restored.db
//!   CRM_KEY_FILE=/etc/crm/crm.key cargo run -p crm-server --bin crm-backup -- tick data/crm.db /backup
//!       [--now 2026-12-13T00:05:00Z] [--daily-keep 7] [--slots-keep 96] [--slot-minutes 15]
//!   CRM_KEY_FILE=... crm-backup incremental-tick data/crm.db /backup [--now ...] [--chains-keep 7] [--slots-keep 96] [--slot-minutes 15]
//!   CRM_KEY_FILE=... crm-backup incremental-restore /backup/incremental/chain-... /tmp/restored.db
//!   CRM_KEY_FILE=... crm-backup incremental-verify /backup/incremental/chain-...
use crm_core::backup;
use crm_core::crypto::MasterKey;
use crm_core::store::Db;
use crm_server::bootstrap;
use serde_json::json;
use std::path::Path;

fn main() {
    if let Err(e) = run() {
        eprintln!("{}", json!({"ok": false, "error": e}));
        std::process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let key_hex = bootstrap::key_hex_from_env()?;
    let key = MasterKey::from_hex(&key_hex).map_err(|e| e.message)?;
    match args.get(1).map(String::as_str) {
        Some("backup") => {
            let db_path = args.get(2).ok_or("用法：backup <db> <out>")?;
            let out = args.get(3).ok_or("用法：backup <db> <out>")?;
            let db = Db::open(Path::new(db_path), &key).map_err(|e| e.message)?;
            let manifest = backup::backup_to(&db, Path::new(out)).map_err(|e| e.message)?;
            println!(
                "{}",
                json!({"ok": true, "command": "backup", "db": db_path, "out": out, "manifest": manifest})
            );
        }
        Some("verify") => {
            let file = args.get(2).ok_or("用法：verify <backup>")?;
            let manifest = backup::verify_backup(Path::new(file), &key).map_err(|e| e.message)?;
            println!("{}", json!({"ok": true, "command": "verify", "file": file, "manifest": manifest}));
        }
        Some("restore") => {
            let file = args.get(2).ok_or("用法：restore <backup> <dest>")?;
            let dest = args.get(3).ok_or("用法：restore <backup> <dest>")?;
            let manifest = backup::restore_to_path(Path::new(file), Path::new(dest), &key).map_err(|e| e.message)?;
            println!(
                "{}",
                json!({"ok": true, "command": "restore", "backup": file, "dest": dest, "manifest": manifest})
            );
        }
        Some("tick") => {
            let usage = "用法：tick <db> <backup-root> [--now RFC3339] [--daily-keep N] [--slots-keep N] [--slot-minutes N]";
            let db_path = args.get(2).ok_or(usage)?;
            let root = args.get(3).ok_or(usage)?;
            let mut now = chrono::Utc::now();
            let mut daily_keep = 7usize;
            let mut slots_keep = 48usize;
            let mut slot_minutes = 60u32;
            let mut i = 4;
            while i < args.len() {
                match args[i].as_str() {
                    "--now" => {
                        let value = args.get(i + 1).ok_or("--now 需要 RFC3339 时间")?;
                        now = chrono::DateTime::parse_from_rfc3339(value)
                            .map_err(|e| format!("--now 不是 RFC3339：{e}"))?
                            .with_timezone(&chrono::Utc);
                        i += 2;
                    }
                    "--daily-keep" => {
                        daily_keep = args.get(i + 1).ok_or("--daily-keep 需要数字")?.parse().map_err(|e| format!("--daily-keep 非数字：{e}"))?;
                        i += 2;
                    }
                    "--hourly-keep" | "--slots-keep" => {
                        slots_keep = args.get(i + 1).ok_or("--slots-keep 需要数字")?.parse().map_err(|e| format!("--slots-keep 非数字：{e}"))?;
                        i += 2;
                    }
                    "--slot-minutes" => {
                        slot_minutes = args.get(i + 1).ok_or("--slot-minutes 需要数字")?.parse().map_err(|e| format!("--slot-minutes 非数字：{e}"))?;
                        i += 2;
                    }
                    other => return Err(format!("未知参数：{other}")),
                }
            }
            let db = Db::open(Path::new(db_path), &key).map_err(|e| e.message)?;
            let result = backup::scheduled_slot_tick(
                &db,
                Path::new(root),
                now,
                daily_keep,
                slots_keep,
                slot_minutes,
            )
            .map_err(|e| e.message)?;
            println!("{}", json!({"ok": true, "command": "tick", "db": db_path, "root": root, "result": result}));
        }
        Some("incremental-tick") => {
            let usage = "用法：incremental-tick <db> <backup-root> [--now RFC3339] [--chains-keep N] [--slots-keep N] [--slot-minutes N]";
            let db_path = args.get(2).ok_or(usage)?;
            let root = args.get(3).ok_or(usage)?;
            let mut now = chrono::Utc::now();
            let mut chains_keep = 7usize;
            let mut slots_keep = 96usize;
            let mut slot_minutes = 15u32;
            let mut i = 4;
            while i < args.len() {
                match args[i].as_str() {
                    "--now" => {
                        let value = args.get(i + 1).ok_or("--now 需要 RFC3339 时间")?;
                        now = chrono::DateTime::parse_from_rfc3339(value)
                            .map_err(|e| format!("--now 不是 RFC3339：{e}"))?
                            .with_timezone(&chrono::Utc);
                        i += 2;
                    }
                    "--chains-keep" => {
                        chains_keep = args
                            .get(i + 1)
                            .ok_or("--chains-keep 需要数字")?
                            .parse()
                            .map_err(|e| format!("--chains-keep 非数字：{e}"))?;
                        i += 2;
                    }
                    "--hourly-keep" | "--slots-keep" => {
                        slots_keep = args
                            .get(i + 1)
                            .ok_or("--slots-keep 需要数字")?
                            .parse()
                            .map_err(|e| format!("--slots-keep 非数字：{e}"))?;
                        i += 2;
                    }
                    "--slot-minutes" => {
                        slot_minutes = args
                            .get(i + 1)
                            .ok_or("--slot-minutes 需要数字")?
                            .parse()
                            .map_err(|e| format!("--slot-minutes 非数字：{e}"))?;
                        i += 2;
                    }
                    other => return Err(format!("未知参数：{other}")),
                }
            }
            let db = Db::open(Path::new(db_path), &key).map_err(|e| e.message)?;
            let result = backup::incremental_slot_tick(
                &db,
                Path::new(root),
                now,
                chains_keep,
                slots_keep,
                slot_minutes,
            )
            .map_err(|e| e.message)?;
            println!("{}", json!({"ok": true, "command": "incremental-tick", "db": db_path, "root": root, "result": result}));
        }
        Some("incremental-restore") => {
            let chain = args.get(2).ok_or("用法：incremental-restore <chain-dir> <dest>")?;
            let dest = args.get(3).ok_or("用法：incremental-restore <chain-dir> <dest>")?;
            let manifest = backup::restore_incremental(Path::new(chain), Path::new(dest), &key)
                .map_err(|e| e.message)?;
            println!("{}", json!({"ok": true, "command": "incremental-restore", "chain": chain, "dest": dest, "manifest": manifest}));
        }
        Some("incremental-verify") => {
            let chain = args.get(2).ok_or("用法：incremental-verify <chain-dir>")?;
            let manifest =
                backup::verify_incremental(Path::new(chain), &key).map_err(|e| e.message)?;
            println!("{}", json!({"ok": true, "command": "incremental-verify", "chain": chain, "manifest": manifest}));
        }
        _ => return Err("用法：backup <db> <out> | verify <backup> | restore <backup> <dest> | tick <db> <backup-root> [--now RFC3339] [--daily-keep N] [--slots-keep N] [--slot-minutes N] | incremental-tick <db> <backup-root> [--now RFC3339] [--chains-keep N] [--slots-keep N] [--slot-minutes N] | incremental-restore <chain-dir> <dest> | incremental-verify <chain-dir>".into()),
    }
    Ok(())
}
