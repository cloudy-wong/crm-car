//! M12 备份/恢复 CLI：加密备份、只读校验、恢复演练（清单比对）。
//!
//! 用法：
//!   CRM_KEY_HEX=... cargo run -p crm-server --bin crm-backup -- backup  data/crm.db /backup/crm-20261213.db
//!   CRM_KEY_HEX=... cargo run -p crm-server --bin crm-backup -- verify  /backup/crm-20261213.db
//!   CRM_KEY_HEX=... cargo run -p crm-server --bin crm-backup -- restore /backup/crm-20261213.db /tmp/crm-restored.db
use crm_core::backup;
use crm_core::crypto::MasterKey;
use crm_core::store::Db;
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
    let key_hex = std::env::var("CRM_KEY_HEX").map_err(|_| "缺少 CRM_KEY_HEX".to_string())?;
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
        _ => return Err("用法：backup <db> <out> | verify <backup> | restore <backup> <dest>".into()),
    }
    Ok(())
}
