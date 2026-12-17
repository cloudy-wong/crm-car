//! 给桌面 profile 造一套可体验的演示数据（不用于生产）。
//!
//! 用法（桌面必须已退出；脚本会先拿 profile 进程锁）：
//!   KEY=$(secret-tool search --all service crm-car account "profile:<profile-id>" | sed -n 's/^secret = //p' | head -1)
//!   CRM_DB="$HOME/.local/share/crm-car/profiles/<profile-id>/crm.db" CRM_KEY_HEX="$KEY" \
//!     cargo run --release -p crm-server --example demo_seed
//!
//! 已存在客户时拒绝执行；执行前会用 `VACUUM INTO` 生成加密备份到
//! `~/.local/share/crm-car/backups/demo-seed-*.db`（可用 `--backup <path>` 指定）。
//! 账户/商机/合同/活动/任务走 crm-core 统一写入链（M7→M10→M11 审计与 change_log），
//! 联系人/标签没有领域写入口，按现有测试与 crm-seed 的做法直接写表。

use chrono::{Duration, NaiveDate, Utc};
use crm_core::crypto::MasterKey;
use crm_core::foundation::{Currency, Id, Locale};
use crm_core::models::*;
use crm_core::profile::ProfileLock;
use crm_core::store::{
    self, CreateAccountOutcome, Db, NewContract, NewCustomField, OpportunityTransition,
};
use rusqlite::params;
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn main() {
    if let Err(e) = run() {
        eprintln!("demo_seed 失败：{e}");
        std::process::exit(2);
    }
}

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn has_flag(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

fn env_required(name: &str) -> Result<String, String> {
    std::env::var(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| format!("缺少环境变量 {name}"))
}

fn iso(d: NaiveDate, hour: u32) -> String {
    format!("{}T{:02}:00:00Z", d.format("%Y-%m-%d"), hour)
}

fn day(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(&s[0..10], "%Y-%m-%d").expect("iso date prefix")
}

fn add(d: NaiveDate, days: i64) -> NaiveDate {
    d + Duration::days(days)
}

fn max_day(a: NaiveDate, b: NaiveDate) -> NaiveDate {
    if a > b {
        a
    } else {
        b
    }
}

fn min_day(a: NaiveDate, b: NaiveDate) -> NaiveDate {
    if a < b {
        a
    } else {
        b
    }
}

fn run() -> Result<(), String> {
    let db_path = PathBuf::from(env_required("CRM_DB")?);
    let key_hex = env_required("CRM_KEY_HEX")?;
    let key = MasterKey::from_hex(&key_hex).map_err(|e| e.message)?;
    let data_root = db_path
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .ok_or_else(|| "CRM_DB 必须位于 <data-root>/profiles/<profile-id>/crm.db".to_string())?
        .to_path_buf();
    // 与桌面一致的进程锁：桌面没退出时直接失败，绝不并发写库。
    let _lock = ProfileLock::acquire(&data_root).map_err(|e| e.message)?;
    let mut db = Db::open(&db_path, &key).map_err(|e| e.message)?;
    db.migrate().map_err(|e| e.message)?;

    let count = |db: &Db, table: &str| -> i64 {
        db.conn()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap_or(-1)
    };
    let existing_accounts = count(&db, "account");
    if has_flag("--inspect") {
        let metrics = crm_core::metrics::compute_all(
            db.conn(),
            "2026-01-01T00:00:00Z",
            "2026-12-31T23:59:59Z",
        )
        .map_err(|e| e.message)?;
        let metric_values: Vec<_> = metrics
            .iter()
            .map(|m| json!({"code": m.code, "value": m.value.display()}))
            .collect();
        let mut charts = serde_json::Map::new();
        for code in [
            "C-01", "C-02", "C-03", "C-04", "C-05", "C-06", "C-07", "C-08", "C-09", "C-10",
        ] {
            let rows = crm_core::metrics::chart_data(
                db.conn(),
                code,
                "2026-01-01T00:00:00Z",
                "2026-12-31T23:59:59Z",
            )
            .map_err(|e| e.message)?;
            charts.insert(
                code.to_string(),
                json!(rows
                    .get("series")
                    .and_then(|s| s.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0)),
            );
        }
        let admin: (String, i64, i32, Option<String>, String) = db
            .conn()
            .query_row(
                "SELECT u.login, u.must_change_pwd, u.failed_attempts, u.locked_until, u.status
                 FROM user u JOIN role r ON r.id=u.role_id WHERE r.code='admin' LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .map_err(|e| e.to_string())?;
        let admin_hash: String = db
            .conn()
            .query_row(
                "SELECT password_hash FROM user WHERE login='admin' AND deleted_at IS NULL LIMIT 1",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let default_login_matches =
            crm_server::auth::verify_password(&admin_hash, "AdminPassw0rd!");
        let known_login_matches: Vec<&str> = [
            "AdminPassw0rd!",
            "AdminPassw0rd!S9",
            "LivePassw0rd!123",
            "VuPassw0rd!2026",
        ]
        .into_iter()
        .filter(|p| crm_server::auth::verify_password(&admin_hash, p))
        .collect();
        let mut stmt = db
            .conn()
            .prepare("SELECT name, entity_type, updated_at, filter_json FROM saved_view ORDER BY updated_at DESC")
            .map_err(|e| e.to_string())?;
        let views: Vec<_> = stmt
            .query_map([], |r| {
                Ok(json!({
                    "name": r.get::<_, String>(0)?,
                    "entity_type": r.get::<_, String>(1)?,
                    "updated_at": r.get::<_, String>(2)?,
                    "filter": r.get::<_, String>(3)?,
                }))
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        println!(
            "{}",
            json!({
                "db": db_path.display().to_string(),
                "user_version": db.user_version().map_err(|e| e.message)?,
                "accounts": existing_accounts,
                "contacts": count(&db, "contact"),
                "opportunities": count(&db, "opportunity"),
                "contracts": count(&db, "contract"),
                "activities": count(&db, "activity"),
                "tasks": count(&db, "task"),
                "users": count(&db, "user"),
                "metrics": metric_values,
                "chart_rows": charts,
                "admin": {"login": admin.0, "must_change_pwd": admin.1, "failed_attempts": admin.2, "locked_until": admin.3, "status": admin.4},
                "default_login_password_matches": default_login_matches,
                "known_login_password_matches": known_login_matches,
                "saved_view_rows": views,
            })
        );
        return Ok(());
    }
    if existing_accounts > 0 {
        return Err(format!(
            "库里已有 {existing_accounts} 个客户，为避免重复造数已中止（先备份/换 profile 再试）"
        ));
    }

    let backup_path = arg("--backup").map(PathBuf::from).unwrap_or_else(|| {
        data_root.join("backups").join(format!(
            "demo-seed-{}.db",
            Utc::now().format("%Y%m%d-%H%M%S")
        ))
    });
    crm_core::backup::backup_to(&db, &backup_path).map_err(|e| e.message)?;
    seed(&mut db, &backup_path)?;
    eprintln!("演示数据已写入：{}", db_path.display());
    eprintln!("写入前备份：{}", backup_path.display());
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Planned {
    Lead,
    Active,
    Customer,
    Dormant,
    Churned,
}

fn planned(i: usize) -> Planned {
    match i {
        0..=7 => Planned::Customer,
        8..=11 => Planned::Active,
        12..=13 => Planned::Churned,
        14..=15 => Planned::Dormant,
        16..=17 => Planned::Churned,
        18..=19 => Planned::Active,
        20..=29 => Planned::Customer,
        30..=35 => Planned::Active,
        36..=38 => Planned::Dormant,
        39..=41 => Planned::Churned,
        _ => Planned::Lead,
    }
}

fn seed(db: &mut Db, backup_path: &Path) -> Result<(), String> {
    let (admin_id, team_id, display_name): (String, String, String) = db
        .conn()
        .query_row(
            "SELECT u.id, u.team_id, u.display_name FROM user u JOIN role r ON r.id=u.role_id
             WHERE r.code='admin' AND u.deleted_at IS NULL LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| format!("读取 admin 失败：{e}"))?;
    let admin_id = Id::from_str_checked(&admin_id).map_err(|e| e.message)?;
    let team_id = Id::from_str_checked(&team_id).map_err(|e| e.message)?;
    let actor = Actor {
        user_id: admin_id.clone(),
        display_name,
        role: RoleCode::Admin,
        scope: Scope::All,
        team_id,
        team_path: "/root/".into(),
        device_id: "demo-seed".into(),
        locale: Locale::ZhCn,
    };

    const PREFIXES: [&str; 10] = [
        "杭州", "苏州", "深圳", "上海", "北京", "成都", "武汉", "南京", "宁波", "无锡",
    ];
    const PROVINCES: [&str; 10] = [
        "浙江省",
        "江苏省",
        "广东省",
        "上海市",
        "北京市",
        "四川省",
        "湖北省",
        "江苏省",
        "浙江省",
        "江苏省",
    ];
    const CITIES: [&str; 10] = [
        "杭州市",
        "苏州市",
        "深圳市",
        "上海市",
        "北京市",
        "成都市",
        "武汉市",
        "南京市",
        "宁波市",
        "无锡市",
    ];
    const CORES: [&str; 10] = [
        "云帆", "启明", "恒达", "瑞泽", "星河", "领航", "博远", "天成", "嘉合", "德润",
    ];
    const SUFFIXES: [(&str, Industry); 8] = [
        ("科技有限公司", Industry::IT),
        ("精密制造有限公司", Industry::Manufacturing),
        ("供应链管理有限公司", Industry::Wholesale),
        ("建设工程有限公司", Industry::Construction),
        ("生物医药有限公司", Industry::Pharma),
        ("金融服务有限公司", Industry::Finance),
        ("教育咨询有限公司", Industry::Education),
        ("实业有限公司", Industry::Other),
    ];
    const SOURCES: [AccountSource; 7] = [
        AccountSource::SelfBuilt,
        AccountSource::Referral,
        AccountSource::Exhibition,
        AccountSource::Website,
        AccountSource::Phone,
        AccountSource::ExcelImport,
        AccountSource::Other,
    ];
    const LEVELS: [Level; 8] = [
        Level::A,
        Level::B,
        Level::C,
        Level::B,
        Level::A,
        Level::C,
        Level::D,
        Level::B,
    ];
    const NATION: [&str; 8] = ["010", "021", "025", "028", "0571", "0512", "0755", "027"];

    let mut accounts: Vec<Account> = Vec::new();
    let mut meta: Vec<(Planned, NaiveDate, NaiveDate)> = Vec::new();
    for i in 0..44usize {
        let p = planned(i);
        let suffix = &SUFFIXES[i % SUFFIXES.len()];
        let name = format!(
            "{}{}{}",
            PREFIXES[i % PREFIXES.len()],
            CORES[(i / PREFIXES.len()) % CORES.len()],
            suffix.0
        );
        let created = if i < 20 {
            add(date(2025, 7, 1), (i as i64) * 7)
        } else {
            add(date(2026, 1, 5), ((i - 20) as i64) * 11)
        };
        let active = if i < 20 {
            add(created, 10)
        } else {
            add(created, 5)
        };
        let industry = suffix.1;
        let source = SOURCES[(i * 3 + 1) % SOURCES.len()];
        let level = LEVELS[i % LEVELS.len()];
        let phone = format!("{}{:08}", NATION[i % NATION.len()], i + 1);
        let email = format!("hello{i}@example-{i}.com");
        let domain = format!("example-{i}.com");
        let input = NewAccount {
            name: name.clone(),
            short_name: Some(name.chars().take(6).collect()),
            domain: Some(domain),
            industry: Some(industry),
            scale: Some([Scale::S1, Scale::S2, Scale::S3, Scale::S4][i % 4]),
            province: Some(PROVINCES[i % PROVINCES.len()].into()),
            city: Some(CITIES[i % CITIES.len()].into()),
            phone: Some(phone),
            email: Some(email),
            address: Some(format!("{}高新路 {} 号", CITIES[i % CITIES.len()], 10 + i)),
            source: Some(source),
            level: Some(level),
            ..Default::default()
        };
        let account = match store::create_account(db, &actor, &iso(created, 9), input)
            .map_err(|e| e.message)?
        {
            CreateAccountOutcome::Created(a) => a,
            CreateAccountOutcome::Duplicates(c) => {
                return Err(format!(
                    "客户 {} 被去重拦截（命中 {c:?}），请调整造数名称",
                    name
                ))
            }
        };
        if p != Planned::Lead {
            store::transition_account(
                db,
                &actor,
                &iso(active, 10),
                &account.id,
                AccountStatus::Active,
                None,
            )
            .map_err(|e| format!("客户 {i} 转 active 失败：{}", e.message))?;
        }
        accounts.push(account);
        meta.push((p, created, active));
    }

    // 联系人：每个客户 1 个主联系人（每 13 个留 1 个空缺，避免完整率恒为 100%）。
    const SURNAMES: [&str; 12] = [
        "王", "李", "张", "刘", "陈", "杨", "赵", "黄", "周", "吴", "徐", "孙",
    ];
    const GIVEN: [&str; 12] = [
        "伟", "芳", "娜", "敏", "静", "磊", "洋", "艳", "勇", "军", "杰", "丽",
    ];
    const ROLES: [&str; 4] = ["决策者", "影响者", "使用者", "守门人"];
    let mut contacts: HashMap<usize, Id> = HashMap::new();
    for i in 0..accounts.len() {
        if i % 13 == 0 {
            continue;
        }
        let cid = Id::new();
        let (_, created, _) = meta[i];
        let at = iso(add(created, 2), 9);
        db.conn()
            .execute(
                "INSERT INTO contact (id, account_id, name, title, dept, mobile, email, is_primary,
                 decision_role, status, created_at, created_by, updated_at, updated_by,
                 row_version, origin_device_id)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,1,?8,'active',?9,?10,?9,?10,1,'demo-seed')",
                params![
                    cid.as_str(),
                    accounts[i].id.as_str(),
                    format!(
                        "{}{}",
                        SURNAMES[i % SURNAMES.len()],
                        GIVEN[(i * 5) % GIVEN.len()]
                    ),
                    ["采购经理", "销售副总", "总经理", "技术总监"][i % 4],
                    ["采购部", "销售部", "总经办", "技术部"][i % 4],
                    format!("139{:08}", i + 1),
                    format!("contact{i}@example-{i}.com"),
                    ROLES[i % ROLES.len()],
                    at,
                    admin_id.as_str(),
                ],
            )
            .map_err(|e| format!("插入联系人 {i} 失败：{e}"))?;
        contacts.insert(i, cid);
    }

    // 商机：每个客户 1 个；客户→W、流失→L、线索→S0，其余轮流 S0–S3。
    let open_pool = [OppStage::S2, OppStage::S3, OppStage::S1, OppStage::S0];
    let mut open_idx = 0usize;
    let mut opps: HashMap<usize, Opportunity> = HashMap::new();
    for i in 0..accounts.len() {
        let p = meta[i].0;
        let (_, created, _) = meta[i];
        let target = match p {
            Planned::Customer => OppStage::W,
            Planned::Churned => OppStage::L,
            Planned::Lead => OppStage::S0,
            Planned::Active | Planned::Dormant => {
                let stage = open_pool[open_idx % open_pool.len()];
                open_idx += 1;
                stage
            }
        };
        let start = match i {
            12..=13 => date(2026, 1, 15) + Duration::days(((i - 12) as i64) * 20),
            _ => add(created, 15),
        };
        let amount_cents = (80_000 + ((i % 12) as i64) * 45_000) * 100;
        let expected = add(start, 60);
        let input = NewOpportunity {
            name: format!(
                "{} {}",
                accounts[i].name,
                ["CRM 平台", "数据中台", "智能产线", "年度服务"][i % 4]
            ),
            account_id: accounts[i].id.clone(),
            amount_cents,
            currency: Currency::CNY,
            probability: None,
            expected_close_date: Some(expected.format("%Y-%m-%d").to_string()),
            owner_id: None,
            competitor: Some(["无", "竞品A", "竞品B"][i % 3].into()),
            source: Some("自建".into()),
        };
        let mut opp = store::create_opportunity(db, &actor, &iso(start, 9), input)
            .map_err(|e| format!("客户 {i} 建商机失败：{}", e.message))?;

        let s1 = add(start, 7);
        let s2 = add(start, 14);
        let s3 = add(start, 21);
        let end = add(start, 35);
        let opp_id = opp.id.clone();
        let mut rung = |stage: OppStage, at: NaiveDate, reason: Option<&str>, wl: Option<&str>| {
            store::transition_opportunity(
                db,
                &actor,
                &iso(at, 10),
                &opp_id,
                OpportunityTransition {
                    to: stage,
                    reason: reason.map(str::to_string),
                    win_loss_reason: wl.map(str::to_string),
                    waiver_amount: false,
                },
            )
            .map_err(|e| format!("商机 {opp_id} 迁到 {stage} 失败：{}", e.message))
        };
        match target {
            OppStage::S0 => {}
            OppStage::S1 => opp = rung(OppStage::S1, s1, None, None)?,
            OppStage::S2 => {
                rung(OppStage::S1, s1, None, None)?;
                opp = rung(OppStage::S2, s2, None, None)?;
            }
            OppStage::S3 => {
                rung(OppStage::S1, s1, None, None)?;
                rung(OppStage::S2, s2, None, None)?;
                opp = rung(OppStage::S3, s3, None, None)?;
            }
            OppStage::W => {
                rung(OppStage::S1, s1, None, None)?;
                rung(OppStage::S2, s2, None, None)?;
                rung(OppStage::S3, s3, None, None)?;
                opp = rung(OppStage::W, end, None, Some("功能"))?;
            }
            OppStage::L => {
                rung(OppStage::S1, s1, None, None)?;
                rung(OppStage::S2, s2, None, None)?;
                rung(OppStage::S3, s3, None, None)?;
                opp = rung(
                    OppStage::L,
                    end,
                    None,
                    Some(["预算", "价格", "其他"][i % 3]),
                )?;
            }
        }
        opps.insert(i, opp);
    }

    // 合同：成交客户签 effective，其中混合 performing/completed/terminated；另给两个活跃客户留 draft/pending。
    const ITEMS: [&str; 6] = [
        "CRM 年度订阅",
        "实施服务",
        "数据迁移",
        "培训套餐",
        "定制开发",
        "运维支持",
    ];
    let mut contract_status: Vec<(usize, ContractStatus)> = Vec::new();
    for i in 0..accounts.len() {
        let p = meta[i].0;
        if p == Planned::Customer {
            match i {
                26 | 27 => contract_status.push((i, ContractStatus::Performing)),
                28 => contract_status.push((i, ContractStatus::Completed)),
                29 => contract_status.push((i, ContractStatus::Terminated)),
                _ => contract_status.push((i, ContractStatus::Effective)),
            }
        }
    }
    contract_status.push((30, ContractStatus::Draft));
    contract_status.push((31, ContractStatus::PendingApproval));
    for (i, target_status) in contract_status {
        let opp = opps
            .get(&i)
            .ok_or_else(|| format!("客户 {i} 没有可关联商机"))?;
        let sign = if let Some(actual) = opp.actual_close_date.as_deref() {
            add(day(actual), 5)
        } else {
            add(meta[i].1, 40)
        };
        let sign = min_day(sign, date(2026, 12, 10));
        let amount_cents = opp.amount_cents;
        let input = NewContract {
            contract_no: None,
            title: format!("{} {}", accounts[i].name, ITEMS[i % ITEMS.len()]),
            account_id: accounts[i].id.clone(),
            opportunity_id: Some(opp.id.clone()),
            amount_cents,
            currency: Currency::CNY,
            sign_date: sign.format("%Y-%m-%d").to_string(),
            start_date: Some(sign.format("%Y-%m-%d").to_string()),
            end_date: Some(add(sign, 365).format("%Y-%m-%d").to_string()),
            payment_terms: Some(["一次性", "分期", "里程碑"][i % 3].to_string()),
            lines: vec![ContractLineInput {
                product_id: None,
                item_name: ITEMS[i % ITEMS.len()].to_string(),
                qty_milli: 1000,
                unit_price_cents: amount_cents,
                discount_bp: 0,
            }],
        };
        let mut contract = store::create_contract(db, &actor, &iso(sign, 9), input)
            .map_err(|e| format!("客户 {i} 建合同失败：{}", e.message))?;
        if target_status != ContractStatus::Draft {
            contract = store::transition_contract(
                db,
                &actor,
                &iso(add(sign, 1), 9),
                &contract.id,
                ContractStatus::PendingApproval,
                None,
            )
            .map_err(|e| format!("合同 {i} 审批失败：{}", e.message))?;
        }
        if matches!(
            target_status,
            ContractStatus::Effective
                | ContractStatus::Performing
                | ContractStatus::Completed
                | ContractStatus::Terminated
        ) {
            contract = store::transition_contract(
                db,
                &actor,
                &iso(add(sign, 2), 9),
                &contract.id,
                ContractStatus::Effective,
                None,
            )
            .map_err(|e| format!("合同 {i} 生效失败：{}", e.message))?;
        }
        match target_status {
            ContractStatus::Performing => {
                store::transition_contract(
                    db,
                    &actor,
                    &iso(add(sign, 10), 9),
                    &contract.id,
                    ContractStatus::Performing,
                    None,
                )
                .map_err(|e| format!("合同 {i} 履约失败：{}", e.message))?;
            }
            ContractStatus::Completed => {
                store::transition_contract(
                    db,
                    &actor,
                    &iso(add(sign, 15), 9),
                    &contract.id,
                    ContractStatus::Completed,
                    None,
                )
                .map_err(|e| format!("合同 {i} 完成失败：{}", e.message))?;
            }
            ContractStatus::Terminated => {
                store::transition_contract(
                    db,
                    &actor,
                    &iso(add(sign, 5), 9),
                    &contract.id,
                    ContractStatus::Terminated,
                    Some("客户预算调整，双方协商终止".into()),
                )
                .map_err(|e| format!("合同 {i} 终止失败：{}", e.message))?;
            }
            _ => {}
        }
    }

    // 客户状态收尾：沉睡/流失在商机与合同之后发生。
    for i in 0..accounts.len() {
        let (p, created, active) = meta[i];
        match p {
            Planned::Dormant => {
                let at = if i < 20 {
                    date(2026, 5, 1) + Duration::days(((i - 14) as i64) * 40)
                } else {
                    add(active, 40)
                };
                store::transition_account(
                    db,
                    &actor,
                    &iso(min_day(at, date(2026, 12, 10)), 10),
                    &accounts[i].id,
                    AccountStatus::Dormant,
                    None,
                )
                .map_err(|e| format!("客户 {i} 转 dormant 失败：{}", e.message))?;
            }
            Planned::Churned => {
                let at = match i {
                    12 | 13 => {
                        let l_date = opps[&i]
                            .actual_close_date
                            .as_deref()
                            .map(day)
                            .unwrap_or(date(2026, 2, 1));
                        add(l_date, 20)
                    }
                    16 | 17 => add(created, 45),
                    39..=41 => add(active, 60),
                    _ => add(active, 60),
                };
                store::transition_account(
                    db,
                    &actor,
                    &iso(min_day(at, date(2026, 12, 10)), 10),
                    &accounts[i].id,
                    AccountStatus::Churned,
                    Some(["客户业务调整", "预算削减", "战略转型"][i % 3].into()),
                )
                .map_err(|e| format!("客户 {i} 转 churned 失败：{}", e.message))?;
            }
            _ => {}
        }
    }

    // 活动：2026 年内，每个客户 2–4 条。
    const TYPES: [ActivityType; 6] = [
        ActivityType::Phone,
        ActivityType::Visit,
        ActivityType::Email,
        ActivityType::Wechat,
        ActivityType::Meeting,
        ActivityType::Demo,
    ];
    const RESULTS: [ActivityResult; 4] = [
        ActivityResult::Valid,
        ActivityResult::Pending,
        ActivityResult::Won,
        ActivityResult::Rejected,
    ];
    let cap = date(2026, 12, 10);
    for i in 0..accounts.len() {
        let (_, created, _) = meta[i];
        let base = min_day(
            max_day(
                add(date(2026, 1, 20), ((i * 7) % 300) as i64),
                add(created, 10),
            ),
            cap,
        );
        let count = 2 + (i % 3);
        for j in 0..count {
            let at = min_day(add(base, (j as i64) * 12), cap);
            let typ = TYPES[(i + j) % TYPES.len()];
            let subject = format!(
                "{}：{}",
                typ.as_str(),
                ["需求沟通", "方案演示", "报价确认", "回访"][j % 4]
            );
            let content = format!(
                "与{}就{}项目进行沟通，记录了预算、决策链与下一步计划。",
                accounts[i].name,
                ["CRM 平台", "数据中台", "智能产线", "年度服务"][i % 4]
            );
            store::create_activity(
                db,
                &actor,
                &iso(at, 14),
                typ,
                &subject,
                &accounts[i].id,
                contacts.get(&i),
                opps.get(&i).map(|o| &o.id),
                None,
                &iso(at, 14),
                &content,
                RESULTS[(i + j) % RESULTS.len()],
            )
            .map_err(|e| format!("客户 {i} 建活动失败：{}", e.message))?;
        }
    }

    // 任务：10 准时完成 + 4 逾期完成 + 4 过期 + 6 待办，due_at 均在 2026 年。
    for i in 0..24usize {
        let (due, create_at, finish) = match i {
            0..=9 => {
                let d = add(date(2026, 2, 10), (i as i64) * 9);
                (d, add(d, -3), Some(add(d, -1)))
            }
            10..=13 => {
                let d = add(date(2026, 4, 10), ((i - 10) as i64) * 7);
                (d, add(d, -5), Some(add(d, 2)))
            }
            14..=17 => {
                let d = add(date(2026, 5, 10), ((i - 14) as i64) * 7);
                (d, add(d, -5), Some(add(d, 2)))
            }
            _ => {
                let d = add(date(2026, 12, 20), ((i - 18) as i64) * 2);
                (d, date(2026, 12, 1), None)
            }
        };
        let task = store::create_task(
            db,
            &actor,
            &iso(create_at, 9),
            &format!("回访：确认{}后续计划", accounts[i].name),
            &iso(due, 17),
            None,
            &admin_id,
            RelatedType::Account,
            &accounts[i].id,
            None,
        )
        .map_err(|e| format!("任务 {i} 创建失败：{}", e.message))?;
        match finish {
            Some(_) if i >= 14 => {
                store::transition_task(
                    db,
                    &actor,
                    &iso(add(due, 2), 9),
                    &task.id,
                    TaskStatus::Expired,
                )
                .map_err(|e| format!("任务 {i} 过期失败：{}", e.message))?;
            }
            Some(done) => {
                store::transition_task(db, &actor, &iso(done, 9), &task.id, TaskStatus::Done)
                    .map_err(|e| format!("任务 {i} 完成失败：{}", e.message))?;
            }
            None => {}
        }
    }

    // 标签（无领域写入口，直接写表）+ 通过统一写入链打标签链接。
    let tag_names: [(&str, &str); 3] = [
        ("重点客户", "#EF4444"),
        ("新签", "#22C55E"),
        ("续费", "#3B82F6"),
    ];
    let mut tag_ids = Vec::new();
    for (name, color) in tag_names {
        let tag_id = Id::new();
        db.conn()
            .execute(
                "INSERT INTO tag (id, name, scope, color, is_system, created_at, created_by,
                 updated_at, updated_by, row_version, origin_device_id)
                 VALUES (?1,?2,'account',?3,0,?4,?5,?4,?5,1,'demo-seed')",
                params![
                    tag_id.as_str(),
                    name,
                    color,
                    iso(date(2026, 1, 5), 9),
                    admin_id.as_str()
                ],
            )
            .map_err(|e| format!("标签 {name} 插入失败：{e}"))?;
        tag_ids.push(tag_id);
    }
    for (ti, range) in [(0usize, 0..6usize), (1, 20..26), (2, 0..4)] {
        for i in range {
            store::add_tag_link(
                db,
                &actor,
                &iso(date(2026, 1, 6), 9),
                &tag_ids[ti],
                "account",
                &accounts[i].id,
            )
            .map_err(|e| format!("客户 {i} 打标签失败：{}", e.message))?;
        }
    }

    // 自定义字段：定义 + 部分客户取值。
    let budget = store::define_custom_field(
        db,
        &actor,
        &iso(date(2026, 1, 5), 9),
        NewCustomField {
            entity_type: "account".into(),
            field_key: "annual_budget".into(),
            label: "年度预算（元）".into(),
            data_type: CustomDataType::Number,
            enum_options: None,
            required: false,
            max_len: None,
            visible_roles: Some(vec![
                "admin".into(),
                "director".into(),
                "manager".into(),
                "rep".into(),
            ]),
            editable_roles: Some(vec!["admin".into(), "manager".into()]),
            indexed: true,
        },
    )
    .map_err(|e| format!("定义预算字段失败：{}", e.message))?;
    let channel = store::define_custom_field(
        db,
        &actor,
        &iso(date(2026, 1, 5), 9),
        NewCustomField {
            entity_type: "account".into(),
            field_key: "channel_note".into(),
            label: "渠道备注".into(),
            data_type: CustomDataType::Text,
            enum_options: None,
            required: false,
            max_len: Some(200),
            visible_roles: Some(vec![
                "admin".into(),
                "director".into(),
                "manager".into(),
                "rep".into(),
            ]),
            editable_roles: Some(vec!["admin".into(), "manager".into(), "rep".into()]),
            indexed: false,
        },
    )
    .map_err(|e| format!("定义渠道备注字段失败：{}", e.message))?;
    for i in 0..12usize {
        let at = iso(date(2026, 2, 1), 9);
        store::set_custom_value(
            db,
            &actor,
            &at,
            &budget.id,
            &accounts[i].id,
            json!((i as i64 + 1) * 120_000),
        )
        .map_err(|e| format!("客户 {i} 设预算失败：{}", e.message))?;
        store::set_custom_value(
            db,
            &actor,
            &at,
            &channel.id,
            &accounts[i].id,
            json!(["官网", "展会", "转介绍", "电话"][i % 4]),
        )
        .map_err(|e| format!("客户 {i} 设渠道备注失败：{}", e.message))?;
    }

    // 保存视图：先建“活跃客户”，再建“全部客户”（顺序保证“全部客户”排在前面并默认选中）。
    store::create_saved_view(
        db,
        &actor,
        &iso(date(2026, 12, 10), 9),
        "活跃客户",
        "account",
        ViewScope::All,
        json!({"conditions": [{"field": "status", "op": "eq", "value": "active"}]}),
        json!({"field": "updated_at", "direction": "desc"}),
        json!([
            "name",
            "status",
            "industry",
            "level",
            "owner_id",
            "updated_at"
        ]),
    )
    .map_err(|e| format!("建活跃客户视图失败：{}", e.message))?;
    store::create_saved_view(
        db,
        &actor,
        &iso(date(2026, 12, 11), 9),
        "全部客户",
        "account",
        ViewScope::All,
        json!({"conditions": []}),
        json!({"field": "updated_at", "direction": "desc"}),
        json!([
            "name",
            "status",
            "industry",
            "level",
            "owner_id",
            "updated_at"
        ]),
    )
    .map_err(|e| format!("建全部客户视图失败：{}", e.message))?;

    // 汇总。
    let count = |table: &str| -> i64 {
        db.conn()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap_or(-1)
    };
    println!(
        "{}",
        json!({
            "ok": true,
            "accounts": count("account"),
            "contacts": count("contact"),
            "opportunities": count("opportunity"),
            "stage_history": count("stage_history"),
            "contracts": count("contract"),
            "contract_lines": count("contract_line"),
            "activities": count("activity"),
            "tasks": count("task"),
            "tags": count("tag"),
            "tag_links": count("tag_link"),
            "custom_fields": count("custom_field_def"),
            "custom_values": count("custom_field_value"),
            "saved_views": count("saved_view"),
            "audit_rows": count("audit_log"),
            "change_log_rows": count("change_log"),
            "backup": backup_path.display().to_string(),
        })
    );
    Ok(())
}

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).expect("valid date")
}
