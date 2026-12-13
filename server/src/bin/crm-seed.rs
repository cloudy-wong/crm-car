//! 造数：客户/联系人/商机/活动，供性能与搜索验收。
use crm_core::foundation::Id;
use crm_core::models::*;
use crm_core::rules;
use crm_core::store::{self, Db};
use crm_server::bootstrap;
use rusqlite::params;

fn arg(name: &str, default: i64) -> i64 {
    let args: Vec<String> = std::env::args().collect();
    for i in 0..args.len() {
        if args[i] == name {
            if let Some(v) = args.get(i + 1).and_then(|v| v.parse().ok()) {
                return v;
            }
        }
    }
    default
}

fn main() {
    let (mut db, _key) = match bootstrap::open_from_env() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("打开库失败：{e}");
            std::process::exit(2);
        }
    };
    let password =
        std::env::var("CRM_ADMIN_PASSWORD").unwrap_or_else(|_| "AdminPassw0rd!".to_string());
    bootstrap::ensure_admin(&mut db, &password).unwrap();
    let accounts = arg("--accounts", 10_000);
    let contacts = arg("--contacts", 30_000);
    let opps = arg("--opps", 30_000);
    let activities = arg("--activities", 200_000);
    let started = std::time::Instant::now();
    seed(&mut db, accounts, contacts, opps, activities).expect("seed");
    println!(
        "{}",
        serde_json::json!({
            "ok": true,
            "accounts": accounts, "contacts": contacts, "opportunities": opps, "activities": activities,
            "elapsed_secs": started.elapsed().as_secs_f64(),
            "db": std::env::var("CRM_DB").unwrap_or_default(),
        })
    );
}

fn seed(
    db: &mut Db,
    accounts: i64,
    contacts: i64,
    opps: i64,
    activities: i64,
) -> crm_core::foundation::Result<()> {
    let existing: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get(0))?;
    if existing > 0 {
        eprintln!("库中已有 {existing} 个客户，跳过造数（换 CRM_DB 路径可重建）");
        return Ok(());
    }
    let (admin_id, team_id): (String, String) = db.conn().query_row(
        "SELECT u.id, u.team_id FROM user u JOIN role r ON r.id=u.role_id WHERE r.code='admin' LIMIT 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let now = "2026-06-01T00:00:00Z".to_string();
    let chunk = 10_000i64;

    for start in (0..accounts).step_by(chunk as usize) {
        let end = (start + chunk).min(accounts);
        let tx = db.conn_mut().transaction()?;
        for i in start..end {
            let id = Id::new();
            tx.execute(
                "INSERT INTO account (id,name,norm_name,industry,status,owner_id,team_id,source,level,depth,created_at,created_by,updated_at,updated_by,row_version,origin_device_id) VALUES (?1,?2,?3,?4,'active',?5,?6,'自建','C',1,?7,?5,?7,?5,1,'bench')",
                params![id.as_str(), format!("性能客户{i:06}"), format!("性能客户{i:06}"), ["制造","信息技术","批发零售","金融"][(i % 4) as usize], admin_id, team_id, now],
            )?;
        }
        tx.commit()?;
        eprintln!("accounts {end}/{accounts}");
    }

    let account_ids: Vec<String> = {
        let mut stmt = db.conn().prepare("SELECT id FROM account ORDER BY id")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    let n_accounts = account_ids.len() as i64;
    for start in (0..contacts).step_by(chunk as usize) {
        let end = (start + chunk).min(contacts);
        let tx = db.conn_mut().transaction()?;
        for i in start..end {
            let id = Id::new();
            let account_id = &account_ids[(i % n_accounts) as usize];
            tx.execute(
                "INSERT INTO contact (id,account_id,name,mobile,is_primary,decision_role,status,created_at,created_by,updated_at,updated_by,row_version,origin_device_id) VALUES (?1,?2,?3,?4,0,'未知','active',?5,?6,?5,?6,1,'bench')",
                params![id.as_str(), account_id, format!("联系人{i:06}"), format!("139{:08}", i % 100_000_000), now, admin_id],
            )?;
        }
        tx.commit()?;
        eprintln!("contacts {end}/{contacts}");
    }

    for start in (0..opps).step_by(chunk as usize) {
        let end = (start + chunk).min(opps);
        let tx = db.conn_mut().transaction()?;
        for i in start..end {
            let id = Id::new();
            let account_id = &account_ids[(i % n_accounts) as usize];
            tx.execute(
                "INSERT INTO opportunity (id,code,name,account_id,stage,amount_cents,currency,probability,expected_close_date,owner_id,team_id,source,stage_entered_at,stage_weight,created_at,created_by,updated_at,updated_by,row_version,origin_device_id) VALUES (?1,?2,?3,?4,?5,?6,'CNY',50,'2026-07-01',?7,?8,'自建',?9,75,?9,?7,?9,?7,1,'bench')",
                params![id.as_str(), format!("OPP-B-{i:07}"), format!("性能商机{i:06}"), account_id, ["S0","S1","S2","S3"][(i % 4) as usize], 100_000 + (i % 1000) * 100, admin_id, team_id, now],
            )?;
        }
        tx.commit()?;
        eprintln!("opportunities {end}/{opps}");
    }

    for start in (0..activities).step_by(chunk as usize) {
        let end = (start + chunk).min(activities);
        let tx = db.conn_mut().transaction()?;
        for i in start..end {
            let id = Id::new();
            let account_id = &account_ids[(i % n_accounts) as usize];
            tx.execute(
                "INSERT INTO activity (id,type,subject,account_id,occurred_at,content,result,source,is_backfill,created_at,created_by,updated_at,updated_by,row_version,origin_device_id) VALUES (?1,'电话',?2,?3,?4,'性能活动','待跟进','手工',0,?4,?5,?4,?5,1,'bench')",
                params![id.as_str(), format!("活动{i:06}"), account_id, now, admin_id],
            )?;
        }
        tx.commit()?;
        eprintln!("activities {end}/{activities}");
    }
    let _ = store::cache_epoch(db.conn(), "metrics")?;
    Ok(())
}
