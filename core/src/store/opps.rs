use super::*;
use crate::foundation::{date_from_dt, parse_date, Currency, Id, Result};
use crate::models::*;
use crate::rules;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

pub const OPP_COLS: &str = "id, code, name, account_id, stage, amount_cents, currency, probability, expected_close_date, actual_close_date, win_loss_reason, competitor, owner_id, team_id, source, stage_entered_at, is_stale, frozen, stage_weight, created_at, created_by, updated_at, updated_by, row_version, origin_device_id, deleted_at";

pub fn map_opportunity(row: &rusqlite::Row<'_>) -> rusqlite::Result<Opportunity> {
    Ok(Opportunity {
        id: id_from_str(&row.get::<_, String>(0)?).map_err(to_sql_err)?,
        code: row.get(1)?,
        name: row.get(2)?,
        account_id: id_from_str(&row.get::<_, String>(3)?).map_err(to_sql_err)?,
        stage: OppStage::parse(&row.get::<_, String>(4)?).map_err(to_sql_err)?,
        amount_cents: row.get(5)?,
        currency: Currency::parse(&row.get::<_, String>(6)?).map_err(to_sql_err)?,
        probability: row.get(7)?,
        expected_close_date: row.get(8)?,
        actual_close_date: row.get(9)?,
        win_loss_reason: row.get(10)?,
        competitor: row.get(11)?,
        owner_id: id_from_str(&row.get::<_, String>(12)?).map_err(to_sql_err)?,
        team_id: id_from_str(&row.get::<_, String>(13)?).map_err(to_sql_err)?,
        source: row.get(14)?,
        stage_entered_at: row.get(15)?,
        is_stale: row.get::<_, i64>(16)? != 0,
        frozen: row.get::<_, i64>(17)? != 0,
        stage_weight: row.get(18)?,
        created_at: row.get(19)?,
        created_by: row.get(20)?,
        updated_at: row.get(21)?,
        updated_by: row.get(22)?,
        row_version: row.get(23)?,
        origin_device_id: row.get(24)?,
        deleted_at: row.get(25)?,
    })
}

pub fn get_opportunity(conn: &Connection, id: &Id) -> Result<Opportunity> {
    let sql = format!("SELECT {OPP_COLS} FROM opportunity WHERE id=?1 AND deleted_at IS NULL");
    conn.query_row(&sql, [id.as_str()], map_opportunity)
        .optional()?
        .ok_or_else(|| AppError::not_found(format!("商机不存在：{id}")))
}

pub fn list_opportunities(conn: &Connection, account_id: Option<&Id>) -> Result<Vec<Opportunity>> {
    let sql = format!("SELECT {OPP_COLS} FROM opportunity WHERE deleted_at IS NULL AND (?1 IS NULL OR account_id=?1) ORDER BY updated_at DESC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([account_id.map(|a| a.as_str())], map_opportunity)?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

fn next_opp_code(conn: &Connection, now: &str) -> Result<String> {
    let day = &now[0..10].replace('-', "");
    let base: i64 = conn.query_row(
        "SELECT COUNT(*) FROM opportunity WHERE code LIKE ?1",
        [format!("OPP-{day}-%")],
        |r| r.get(0),
    )?;
    Ok(format!("OPP-{day}-{:04}", base + 1))
}

pub fn create_opportunity(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    input: NewOpportunity,
) -> Result<Opportunity> {
    create_opportunity_with_id(db, actor, now, input, None)
}

/// 同步离线创建：保留客户端 ULID 主键，其余守卫与在线创建完全一致。
pub fn create_opportunity_with_id(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    input: NewOpportunity,
    client_id: Option<Id>,
) -> Result<Opportunity> {
    rules::validate_opportunity_fields(
        input.amount_cents,
        input.probability,
        input.expected_close_date.as_deref(),
    )?;
    let account = get_account(db.conn(), &input.account_id)?;
    if account.status == AccountStatus::Merged {
        return Err(AppError::validation("不能给 merged 客户新建商机"));
    }
    let owner = input
        .owner_id
        .clone()
        .unwrap_or_else(|| actor.user_id.clone());
    ensure_active_owner(db.conn(), &owner)?;
    can_assign_owner(db.conn(), actor, &owner)?;
    let team_id = load_user(db.conn(), &owner)?.team_id;
    let stage = OppStage::S0;
    let code = next_opp_code(db.conn(), now)?;
    let id = client_id.unwrap_or_else(Id::new);
    let expected = input
        .expected_close_date
        .clone()
        .unwrap_or_else(|| month_end(now));
    let probability = input
        .probability
        .unwrap_or_else(|| rules::stage_weight(stage));
    let account_path = team_path(db.conn(), &account.team_id)?;
    write(
        db,
        WriteCtx::new(actor, "M2", AuditAction::Create, "opportunity", id.as_str())
            .at(now)
            .changes(changes_json(vec![
                ("stage", Value::Null, json!("S0")),
                ("amount", Value::Null, json!(input.amount_cents)),
            ])),
        'C',
        None,
        |tx| {
            tx.execute(
                "INSERT INTO opportunity (id, code, name, account_id, stage, amount_cents, currency, probability, expected_close_date, owner_id, team_id, source, stage_entered_at, stage_weight, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                 VALUES (?1,?2,?3,?4,'S0',?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?14,?15,1,?16)",
                params![
                    id.as_str(), code, input.name, account.id.as_str(), input.amount_cents, input.currency.as_str(),
                    probability, expected, owner.as_str(), team_id.as_str(), input.source.clone().unwrap_or_else(|| "自建".into()),
                    now, rules::stage_weight(stage), now, actor.user_id.as_str(), actor.device_id
                ],
            )?;
            insert_stage_history(
                tx,
                &id,
                None,
                stage,
                input.amount_cents,
                probability,
                None,
                actor,
                now,
            )?;
            let payload = row_to_json(tx, "opportunity", id.as_str())?.unwrap_or(json!({}));
            append_change(
                tx,
                "opportunity",
                id.as_str(),
                ChangeOp::Upsert,
                1,
                &payload,
                None,
                &actor.device_id,
                now,
            )?;
            Ok(())
        },
    )?;
    let _ = account_path;
    get_opportunity(db.conn(), &id)
}

fn month_end(now: &str) -> String {
    use chrono::{Datelike, NaiveDate};
    let d = NaiveDate::parse_from_str(&now[0..10], "%Y-%m-%d")
        .unwrap_or_else(|_| NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    let (y, m) = (d.year(), d.month());
    let next = if m == 12 {
        NaiveDate::from_ymd_opt(y + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(y, m + 1, 1)
    };
    let end = next.and_then(|n| n.pred_opt()).unwrap_or(d);
    end.format("%Y-%m-%d").to_string()
}

#[allow(clippy::too_many_arguments)]
fn insert_stage_history(
    tx: &rusqlite::Transaction<'_>,
    opp: &Id,
    from: Option<OppStage>,
    to: OppStage,
    amount_cents: i64,
    probability: i32,
    reason: Option<&str>,
    actor: &Actor,
    now: &str,
) -> Result<()> {
    tx.execute(
        "INSERT INTO stage_history (id, opportunity_id, from_stage, to_stage, amount_cents, probability_at_change, reason, changed_by, changed_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![Id::new().as_str(), opp.as_str(), from.map(|f| f.as_str()), to.as_str(), amount_cents, probability, reason, actor.user_id.as_str(), now],
    )?;
    Ok(())
}

pub struct OpportunityTransition {
    pub to: OppStage,
    pub reason: Option<String>,
    pub win_loss_reason: Option<String>,
    pub waiver_amount: bool,
}

pub fn transition_opportunity(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    id: &Id,
    input: OpportunityTransition,
) -> Result<Opportunity> {
    let opp = get_opportunity(db.conn(), id)?;
    let path = team_path(db.conn(), &opp.team_id)?;
    if rules::is_terminal_opp(opp.stage) {
        return Err(AppError::validation(
            "已进入 W/L 的商机不能用普通迁移，撤销请用 undo_win",
        ));
    }
    if input.waiver_amount && !actor.is_admin() {
        return Err(AppError::denied("金额校验豁免仅 admin"));
    }
    if input.waiver_amount && input.reason.as_deref().unwrap_or("").trim().is_empty() {
        return Err(AppError::validation(
            "admin 豁免 amount 校验必须填写 reason",
        ));
    }
    let guard = rules::OppGuard {
        amount_cents: opp.amount_cents,
        expected_close_date: opp.expected_close_date.clone(),
        win_loss_reason: input.win_loss_reason.clone(),
        reason: input.reason.clone(),
        actual_close_date: opp.actual_close_date.clone(),
        admin_waive_amount: input.waiver_amount && actor.is_admin(),
    };
    rules::validate_opportunity_transition(opp.stage, input.to, &guard)?;

    let new_probability = rules::default_probability(input.to, None).0;
    let close_date = if input.to == OppStage::W {
        Some(date_from_dt(crate::foundation::parse_iso(now)?))
    } else {
        None
    };
    let reason_for_history = input
        .reason
        .clone()
        .or(input.win_loss_reason.clone())
        .or_else(|| {
            if input.to == OppStage::W {
                Some("未填写".into())
            } else {
                None
            }
        });
    let status_before = opp.stage.as_str().to_string();
    write(
        db,
        WriteCtx::new(actor, "M2", AuditAction::Update, "opportunity", id.as_str())
            .at(now)
            .reason(input.reason.clone())
            .changes(changes_json(vec![(
                "stage",
                json!(status_before),
                json!(input.to.as_str()),
            )])),
        'U',
        Some(ScopeRecord {
            owner_id: &opp.owner_id,
            team_path: &path,
        }),
        |tx| {
            let wl = if input.to == OppStage::L {
                Some(rules::win_loss_reason_or_default(
                    input.win_loss_reason.clone(),
                ))
            } else if input.to == OppStage::W {
                Some(rules::win_loss_reason_or_default(
                    input.win_loss_reason.clone(),
                ))
            } else {
                opp.win_loss_reason.clone()
            };
            tx.execute(
                "UPDATE opportunity SET stage=?2, probability=?3, actual_close_date=?4, win_loss_reason=?5, stage_entered_at=?6, stage_weight=?7, is_stale=0, updated_at=?6, updated_by=?8, row_version=row_version+1 WHERE id=?1",
                params![id.as_str(), input.to.as_str(), new_probability, close_date, wl, now, rules::stage_weight(input.to), actor.user_id.as_str()],
            )?;
            insert_stage_history(
                tx,
                id,
                Some(opp.stage),
                input.to,
                opp.amount_cents,
                new_probability,
                reason_for_history.as_deref(),
                actor,
                now,
            )?;
            let payload = row_to_json(tx, "opportunity", id.as_str())?.unwrap_or(json!({}));
            let rv = payload
                .get("row_version")
                .and_then(|v| v.as_i64())
                .unwrap_or(1);
            append_change(
                tx,
                "opportunity",
                id.as_str(),
                ChangeOp::Upsert,
                rv,
                &payload,
                None,
                &actor.device_id,
                now,
            )?;
            Ok(())
        },
    )?;
    get_opportunity(db.conn(), id)
}

pub fn undo_win(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    id: &Id,
    reason: Option<String>,
) -> Result<Opportunity> {
    let opp = get_opportunity(db.conn(), id)?;
    if opp.stage != OppStage::W && opp.stage != OppStage::L {
        return Err(AppError::validation("只有 W/L 商机可以撤销"));
    }
    let entered = crate::foundation::parse_iso(&opp.stage_entered_at)?;
    let current = crate::foundation::parse_iso(now)?;
    let within = current - entered <= chrono::Duration::hours(24);
    rules::validate_win_undo(actor.is_admin(), within)?;
    let path = team_path(db.conn(), &opp.team_id)?;
    write(
        db,
        WriteCtx::new(actor, "M2", AuditAction::Update, "opportunity", id.as_str())
            .at(now)
            .reason(reason.clone())
            .changes(changes_json(vec![(
                "stage",
                json!(opp.stage.as_str()),
                json!("S3"),
            )])),
        'U',
        Some(ScopeRecord {
            owner_id: &opp.owner_id,
            team_path: &path,
        }),
        |tx| {
            tx.execute(
                "UPDATE opportunity SET stage='S3', actual_close_date=NULL, probability=75, stage_entered_at=?2, stage_weight=75, is_stale=0, updated_at=?2, updated_by=?3, row_version=row_version+1 WHERE id=?1",
                params![id.as_str(), now, actor.user_id.as_str()],
            )?;
            insert_stage_history(
                tx,
                id,
                Some(opp.stage),
                OppStage::S3,
                opp.amount_cents,
                75,
                reason.as_deref().or(Some("撤销赢单")),
                actor,
                now,
            )?;
            Ok(())
        },
    )?;
    get_opportunity(db.conn(), id)
}

/// BR-04 的持久化落点：在同一事务里置 `is_stale=1` 并插入停滞跟进任务。
///
/// 任务用 `rule_key=stale:{opp_id}:{stage}` + `INSERT OR IGNORE` 幂等；返回 1 表示
/// 本次确实插入了任务，0 表示同阶段任务已存在。策略阈值由 `followup` 决定，本函数只落库。
pub fn mark_stale_and_create_task(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    opp: &Opportunity,
    rule_key: &str,
) -> Result<usize> {
    let path = team_path(db.conn(), &opp.team_id)?;
    let task_id = Id::new();
    let due_at = add_days(now, 3)?;
    let title = format!("商机停滞跟进：{}", opp.name);
    write(
        db,
        WriteCtx::new(
            actor,
            "M2",
            AuditAction::Update,
            "opportunity",
            opp.id.as_str(),
        )
        .at(now)
        .reason(Some(format!("system:BR-04 {rule_key}")))
        .changes(changes_json(vec![("is_stale", json!(false), json!(true))])),
        'U',
        Some(ScopeRecord {
            owner_id: &opp.owner_id,
            team_path: &path,
        }),
        |tx| {
            tx.execute(
                "UPDATE opportunity SET is_stale=1, updated_at=?2, updated_by=?3, row_version=row_version+1 WHERE id=?1",
                params![opp.id.as_str(), now, actor.user_id.as_str()],
            )?;
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO task
                   (id,title,type,due_at,remind_at,status,urgency,owner_id,related_type,related_id,rule_key,source,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
                 VALUES (?1,?2,'回访',?3,NULL,'open','normal',?4,'opportunity',?5,?6,'规则生成',?7,?8,?7,?8,1,?9)",
                params![
                    task_id.as_str(),
                    title,
                    due_at,
                    opp.owner_id.as_str(),
                    opp.id.as_str(),
                    rule_key,
                    now,
                    actor.user_id.as_str(),
                    actor.device_id,
                ],
            )?;
            if inserted > 0 {
                let task_payload = row_to_json(tx, "task", task_id.as_str())?.unwrap_or(json!({}));
                append_change(
                    tx,
                    "task",
                    task_id.as_str(),
                    ChangeOp::Upsert,
                    1,
                    &task_payload,
                    None,
                    &actor.device_id,
                    now,
                )?;
                bump_epoch(tx, "task")?;
            }
            let payload = row_to_json(tx, "opportunity", opp.id.as_str())?.unwrap_or(json!({}));
            let rv = payload
                .get("row_version")
                .and_then(|v| v.as_i64())
                .unwrap_or(1);
            append_change(
                tx,
                "opportunity",
                opp.id.as_str(),
                ChangeOp::Upsert,
                rv,
                &payload,
                None,
                &actor.device_id,
                now,
            )?;
            Ok(inserted)
        },
    )
}

// ---------------------------------------------------------------------------
// 合同
// ---------------------------------------------------------------------------

pub const CONTRACT_COLS: &str = "id, contract_no, title, account_id, opportunity_id, amount_cents, currency, sign_date, start_date, end_date, status, payment_terms, terminate_reason, attachment_id, created_at, created_by, updated_at, updated_by, row_version, origin_device_id, deleted_at";

pub fn map_contract(row: &rusqlite::Row<'_>) -> rusqlite::Result<Contract> {
    Ok(Contract {
        id: id_from_str(&row.get::<_, String>(0)?).map_err(to_sql_err)?,
        contract_no: row.get(1)?,
        title: row.get(2)?,
        account_id: id_from_str(&row.get::<_, String>(3)?).map_err(to_sql_err)?,
        opportunity_id: opt_id(row.get(4)?).map_err(to_sql_err)?,
        amount_cents: row.get(5)?,
        currency: Currency::parse(&row.get::<_, String>(6)?).map_err(to_sql_err)?,
        sign_date: row.get(7)?,
        start_date: row.get(8)?,
        end_date: row.get(9)?,
        status: ContractStatus::parse(&row.get::<_, String>(10)?).map_err(to_sql_err)?,
        payment_terms: row.get(11)?,
        terminate_reason: row.get(12)?,
        attachment_id: opt_id(row.get(13)?).map_err(to_sql_err)?,
        created_at: row.get(14)?,
        created_by: row.get(15)?,
        updated_at: row.get(16)?,
        updated_by: row.get(17)?,
        row_version: row.get(18)?,
        origin_device_id: row.get(19)?,
        deleted_at: row.get(20)?,
    })
}

pub fn get_contract(conn: &Connection, id: &Id) -> Result<Contract> {
    let sql = format!("SELECT {CONTRACT_COLS} FROM contract WHERE id=?1 AND deleted_at IS NULL");
    conn.query_row(&sql, [id.as_str()], map_contract)
        .optional()?
        .ok_or_else(|| AppError::not_found(format!("合同不存在：{id}")))
}

pub fn list_contract_lines(conn: &Connection, contract_id: &Id) -> Result<Vec<ContractLine>> {
    let mut stmt = conn.prepare("SELECT id, contract_id, seq, product_id, item_name, qty_milli, unit_price_cents, discount_bp, amount_cents, row_version, deleted_at FROM contract_line WHERE contract_id=?1 AND deleted_at IS NULL ORDER BY seq")?;
    let rows = stmt.query_map([contract_id.as_str()], |row| {
        Ok(ContractLine {
            id: id_from_str(&row.get::<_, String>(0)?).map_err(to_sql_err)?,
            contract_id: id_from_str(&row.get::<_, String>(1)?).map_err(to_sql_err)?,
            seq: row.get(2)?,
            product_id: opt_id(row.get(3)?).map_err(to_sql_err)?,
            item_name: row.get(4)?,
            qty_milli: row.get(5)?,
            unit_price_cents: row.get(6)?,
            discount_bp: row.get(7)?,
            amount_cents: row.get(8)?,
            row_version: row.get(9)?,
            deleted_at: row.get(10)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub struct NewContract {
    pub contract_no: Option<String>,
    pub title: String,
    pub account_id: Id,
    pub opportunity_id: Option<Id>,
    pub amount_cents: i64,
    pub currency: Currency,
    pub sign_date: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub payment_terms: Option<String>,
    pub lines: Vec<ContractLineInput>,
}

pub fn create_contract(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    input: NewContract,
) -> Result<Contract> {
    rules::validate_sign_date(&input.sign_date, &now[0..10])?;
    let account = get_account(db.conn(), &input.account_id)?;
    if let Some(opp_id) = &input.opportunity_id {
        let opp = get_opportunity(db.conn(), opp_id)?;
        if opp.account_id != input.account_id {
            return Err(AppError::validation("合同关联的商机必须属于同一客户"));
        }
    }
    let total = rules::validate_contract_total(input.amount_cents, &input.lines)?;
    let contract_no = input
        .contract_no
        .clone()
        .unwrap_or_else(|| format!("HT-{}", &Id::new().as_str()[18..26]));
    let id = Id::new();
    let start = input
        .start_date
        .clone()
        .unwrap_or_else(|| input.sign_date.clone());
    let end = input.end_date.clone().unwrap_or_else(|| {
        add_days(&format!("{}T00:00:00Z", input.sign_date), 365)
            .unwrap_or_else(|_| input.sign_date.clone())
    });
    validate_dates(&input.sign_date, &start, &end)?;
    let path = team_path(db.conn(), &account.team_id)?;
    write(
        db,
        WriteCtx::new(actor, "M3", AuditAction::Create, "contract", id.as_str())
            .at(now)
            .changes(changes_json(vec![
                ("status", Value::Null, json!("draft")),
                ("amount", Value::Null, json!(total)),
            ])),
        'C',
        Some(ScopeRecord {
            owner_id: &account.owner_id,
            team_path: &path,
        }),
        |tx| {
            tx.execute(
                "INSERT INTO contract (id, contract_no, title, account_id, opportunity_id, amount_cents, currency, sign_date, start_date, end_date, status, payment_terms, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'draft',?11,?12,?13,?12,?13,1,?14)",
                params![id.as_str(), contract_no, input.title, input.account_id.as_str(), input.opportunity_id.as_ref().map(|o| o.as_str()), total, input.currency.as_str(), input.sign_date, start, end, input.payment_terms.clone().unwrap_or_else(|| "一次性".into()), now, actor.user_id.as_str(), actor.device_id],
            )?;
            for (idx, line) in input.lines.iter().enumerate() {
                insert_contract_line(tx, &id, (idx + 1) as i32, line, actor, now)?;
            }
            let payload = row_to_json(tx, "contract", id.as_str())?.unwrap_or(json!({}));
            append_change(
                tx,
                "contract",
                id.as_str(),
                ChangeOp::Upsert,
                1,
                &payload,
                None,
                &actor.device_id,
                now,
            )?;
            Ok(())
        },
    )?;
    get_contract(db.conn(), &id)
}

fn insert_contract_line(
    tx: &rusqlite::Transaction<'_>,
    contract_id: &Id,
    seq: i32,
    line: &ContractLineInput,
    actor: &Actor,
    now: &str,
) -> Result<()> {
    tx.execute(
        "INSERT INTO contract_line (id, contract_id, seq, product_id, item_name, qty_milli, unit_price_cents, discount_bp, amount_cents, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?10,?11,1,?12)",
        params![
            Id::new().as_str(), contract_id.as_str(), seq, line.product_id.as_ref().map(|p| p.as_str()), line.item_name,
            line.qty_milli, line.unit_price_cents, line.discount_bp, line.amount_cents(), now, actor.user_id.as_str(), actor.device_id
        ],
    )?;
    Ok(())
}

/// 保存明细行：合计与合同金额差 >0.01 阻断；≤0.01 以明细合计校准合同金额。
pub fn replace_contract_lines(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    contract_id: &Id,
    lines: Vec<ContractLineInput>,
) -> Result<Contract> {
    let contract = get_contract(db.conn(), contract_id)?;
    let total = rules::validate_contract_total(contract.amount_cents, &lines)?;
    let account = get_account(db.conn(), &contract.account_id)?;
    let path = team_path(db.conn(), &account.team_id)?;
    write(
        db,
        WriteCtx::new(
            actor,
            "M3",
            AuditAction::Update,
            "contract",
            contract_id.as_str(),
        )
        .at(now)
        .changes(changes_json(vec![(
            "amount",
            json!(contract.amount_cents),
            json!(total),
        )])),
        'U',
        Some(ScopeRecord {
            owner_id: &account.owner_id,
            team_path: &path,
        }),
        |tx| {
            tx.execute("UPDATE contract_line SET deleted_at=?2, updated_at=?2, updated_by=?3, row_version=row_version+1 WHERE contract_id=?1 AND deleted_at IS NULL", params![contract_id.as_str(), now, actor.user_id.as_str()])?;
            for (idx, line) in lines.iter().enumerate() {
                insert_contract_line(tx, contract_id, (idx + 1) as i32, line, actor, now)?;
            }
            tx.execute("UPDATE contract SET amount_cents=?2, updated_at=?3, updated_by=?4, row_version=row_version+1 WHERE id=?1", params![contract_id.as_str(), total, now, actor.user_id.as_str()])?;
            let payload = row_to_json(tx, "contract", contract_id.as_str())?.unwrap_or(json!({}));
            let rv = payload
                .get("row_version")
                .and_then(|v| v.as_i64())
                .unwrap_or(1);
            append_change(
                tx,
                "contract",
                contract_id.as_str(),
                ChangeOp::Upsert,
                rv,
                &payload,
                None,
                &actor.device_id,
                now,
            )?;
            Ok(())
        },
    )?;
    get_contract(db.conn(), contract_id)
}

pub fn transition_contract(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    id: &Id,
    to: ContractStatus,
    terminate_reason: Option<String>,
) -> Result<Contract> {
    let contract = get_contract(db.conn(), id)?;
    rules::validate_contract_transition(contract.status, to, terminate_reason.as_deref())?;
    let account = get_account(db.conn(), &contract.account_id)?;
    let path = team_path(db.conn(), &account.team_id)?;
    write(
        db,
        WriteCtx::new(actor, "M3", AuditAction::Update, "contract", id.as_str())
            .at(now)
            .reason(terminate_reason.clone())
            .changes(changes_json(vec![(
                "status",
                json!(contract.status.as_str()),
                json!(to.as_str()),
            )])),
        'U',
        Some(ScopeRecord {
            owner_id: &account.owner_id,
            team_path: &path,
        }),
        |tx| {
            tx.execute(
                "UPDATE contract SET status=?2, terminate_reason=?3, updated_at=?4, updated_by=?5, row_version=row_version+1 WHERE id=?1",
                params![id.as_str(), to.as_str(), terminate_reason, now, actor.user_id.as_str()],
            )?;
            let payload = row_to_json(tx, "contract", id.as_str())?.unwrap_or(json!({}));
            let rv = payload
                .get("row_version")
                .and_then(|v| v.as_i64())
                .unwrap_or(1);
            append_change(
                tx,
                "contract",
                id.as_str(),
                ChangeOp::Upsert,
                rv,
                &payload,
                None,
                &actor.device_id,
                now,
            )?;
            Ok(())
        },
    )?;
    if to == ContractStatus::Effective {
        auto_promote_account_on_contract(
            db,
            actor,
            now,
            &contract.account_id,
            &contract.id,
            contract.amount_cents,
        )?;
    }
    get_contract(db.conn(), id)
}

/// 合同只能关联一个商机；已有关联时再改指第 2 个商机必须拒绝（R-018 1）。
pub fn link_contract_opportunity(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    contract_id: &Id,
    opportunity_id: Option<&Id>,
) -> Result<Contract> {
    let contract = get_contract(db.conn(), contract_id)?;
    if let Some(existing) = &contract.opportunity_id {
        match opportunity_id {
            Some(new) if new == existing => return Ok(contract),
            _ => {
                return Err(AppError::validation(
                    "合同已关联商机，不能再关联第 2 个商机",
                ))
            }
        }
    }
    if let Some(opp_id) = opportunity_id {
        let opp = get_opportunity(db.conn(), opp_id)?;
        if opp.account_id != contract.account_id {
            return Err(AppError::validation("合同关联的商机必须属于同一客户"));
        }
    }
    let account = get_account(db.conn(), &contract.account_id)?;
    let path = team_path(db.conn(), &account.team_id)?;
    write(
        db,
        WriteCtx::new(
            actor,
            "M3",
            AuditAction::Update,
            "contract",
            contract_id.as_str(),
        )
        .at(now)
        .changes(changes_json(vec![(
            "opportunity_id",
            json!(null),
            json!(opportunity_id.map(|o| o.as_str())),
        )])),
        'U',
        Some(ScopeRecord {
            owner_id: &account.owner_id,
            team_path: &path,
        }),
        |tx| {
            tx.execute(
                "UPDATE contract SET opportunity_id=?2, updated_at=?3, updated_by=?4, row_version=row_version+1 WHERE id=?1",
                params![contract_id.as_str(), opportunity_id.map(|o| o.as_str()), now, actor.user_id.as_str()],
            )?;
            let payload = row_to_json(tx, "contract", contract_id.as_str())?.unwrap_or(json!({}));
            let rv = payload
                .get("row_version")
                .and_then(|v| v.as_i64())
                .unwrap_or(1);
            append_change(
                tx,
                "contract",
                contract_id.as_str(),
                ChangeOp::Upsert,
                rv,
                &payload,
                None,
                &actor.device_id,
                now,
            )?;
            Ok(())
        },
    )?;
    get_contract(db.conn(), contract_id)
}

// ---------------------------------------------------------------------------
// 活动
// ---------------------------------------------------------------------------

pub fn create_activity(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    activity_type: ActivityType,
    subject: &str,
    account_id: &Id,
    contact_id: Option<&Id>,
    opportunity_id: Option<&Id>,
    contract_id: Option<&Id>,
    occurred_at: &str,
    content: &str,
    result: ActivityResult,
) -> Result<Activity> {
    if content.chars().count() > 5000 {
        return Err(AppError::validation("活动内容不得超过 5000 字"));
    }
    let account = get_account(db.conn(), account_id)?;
    if let Some(cid) = contact_id {
        let c_account: Option<String> = db
            .conn()
            .query_row(
                "SELECT account_id FROM contact WHERE id=?1 AND deleted_at IS NULL",
                [cid.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        if c_account.as_deref() != Some(account_id.as_str()) {
            return Err(AppError::validation("联系人必须属于同一客户"));
        }
    }
    if let Some(oid) = opportunity_id {
        if get_opportunity(db.conn(), oid)?.account_id != *account_id {
            return Err(AppError::validation("商机必须属于同一客户"));
        }
    }
    if let Some(cid) = contract_id {
        if get_contract(db.conn(), cid)?.account_id != *account_id {
            return Err(AppError::validation("合同必须属于同一客户"));
        }
    }
    let occ = crate::foundation::parse_iso(occurred_at)?;
    let created = crate::foundation::parse_iso(now)?;
    let is_backfill = created - occ > chrono::Duration::days(7);
    let id = Id::new();
    let path = team_path(db.conn(), &account.team_id)?;
    write(
        db,
        WriteCtx::new(actor, "M4", AuditAction::Create, "activity", id.as_str())
            .at(now)
            .changes(changes_json(vec![(
                "account_id",
                Value::Null,
                json!(account_id.as_str()),
            )])),
        'C',
        Some(ScopeRecord {
            owner_id: &account.owner_id,
            team_path: &path,
        }),
        |tx| {
            tx.execute(
                "INSERT INTO activity (id, type, subject, account_id, contact_id, opportunity_id, contract_id, occurred_at, content, result, source, is_backfill, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?13,?14,1,?15)",
                params![
                    id.as_str(), activity_type.as_str(), subject, account_id.as_str(), contact_id.map(|c| c.as_str()), opportunity_id.map(|o| o.as_str()),
                    contract_id.map(|c| c.as_str()), occurred_at, content, result.as_str(), if is_backfill { "导入" } else { "手工" }, is_backfill as i64,
                    now, actor.user_id.as_str(), actor.device_id
                ],
            )?;
            tx.execute("UPDATE account SET last_activity_at=?2, updated_at=?2, updated_by=?3, row_version=row_version+1 WHERE id=?1", params![account_id.as_str(), occurred_at, actor.user_id.as_str()])?;
            let payload = row_to_json(tx, "activity", id.as_str())?.unwrap_or(json!({}));
            append_change(
                tx,
                "activity",
                id.as_str(),
                ChangeOp::Upsert,
                1,
                &payload,
                None,
                &actor.device_id,
                now,
            )?;
            Ok(())
        },
    )?;
    let sql = "SELECT id, type, subject, account_id, contact_id, opportunity_id, contract_id, occurred_at, duration_min, content, result, next_action, source, is_backfill, row_version FROM activity WHERE id=?1";
    let activity = db.conn().query_row(sql, [id.as_str()], |row| {
        Ok(Activity {
            id: id_from_str(&row.get::<_, String>(0)?).map_err(to_sql_err)?,
            activity_type: ActivityType::parse(&row.get::<_, String>(1)?).map_err(to_sql_err)?,
            subject: row.get(2)?,
            account_id: id_from_str(&row.get::<_, String>(3)?).map_err(to_sql_err)?,
            contact_id: opt_id(row.get(4)?).map_err(to_sql_err)?,
            opportunity_id: opt_id(row.get(5)?).map_err(to_sql_err)?,
            contract_id: opt_id(row.get(6)?).map_err(to_sql_err)?,
            occurred_at: row.get(7)?,
            duration_min: row.get(8)?,
            content: row.get(9)?,
            result: ActivityResult::parse(&row.get::<_, String>(10)?).map_err(to_sql_err)?,
            next_action: row.get(11)?,
            source: row.get(12)?,
            is_backfill: row.get::<_, i64>(13)? != 0,
            row_version: row.get(14)?,
        })
    })?;
    Ok(activity)
}

// ---------------------------------------------------------------------------
// 任务
// ---------------------------------------------------------------------------

pub const TASK_COLS: &str = "id, title, type, due_at, remind_at, status, urgency, owner_id, related_type, related_id, rule_key, source, completed_at, row_version";

pub fn map_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: id_from_str(&row.get::<_, String>(0)?).map_err(to_sql_err)?,
        title: row.get(1)?,
        task_type: TaskType::parse(&row.get::<_, String>(2)?).map_err(to_sql_err)?,
        due_at: row.get(3)?,
        remind_at: row.get(4)?,
        status: TaskStatus::parse(&row.get::<_, String>(5)?).map_err(to_sql_err)?,
        urgency: Urgency::parse(&row.get::<_, String>(6)?).map_err(to_sql_err)?,
        owner_id: id_from_str(&row.get::<_, String>(7)?).map_err(to_sql_err)?,
        related_type: RelatedType::parse(&row.get::<_, String>(8)?).map_err(to_sql_err)?,
        related_id: id_from_str(&row.get::<_, String>(9)?).map_err(to_sql_err)?,
        rule_key: row.get(10)?,
        source: row.get(11)?,
        completed_at: row.get(12)?,
        row_version: row.get(13)?,
    })
}

pub fn get_task(conn: &Connection, id: &Id) -> Result<Task> {
    let sql = format!("SELECT {TASK_COLS} FROM task WHERE id=?1 AND deleted_at IS NULL");
    conn.query_row(&sql, [id.as_str()], map_task)
        .optional()?
        .ok_or_else(|| AppError::not_found(format!("任务不存在：{id}")))
}

pub fn list_tasks(
    conn: &Connection,
    owner: Option<&Id>,
    status: Option<TaskStatus>,
) -> Result<Vec<Task>> {
    let sql = format!("SELECT {TASK_COLS} FROM task WHERE deleted_at IS NULL AND (?1 IS NULL OR owner_id=?1) AND (?2 IS NULL OR status=?2) ORDER BY due_at ASC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        params![owner.map(|o| o.as_str()), status.map(|s| s.as_str())],
        map_task,
    )?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn create_task(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    title: &str,
    due_at: &str,
    remind_at: Option<&str>,
    owner: &Id,
    related_type: RelatedType,
    related_id: &Id,
    rule_key: Option<&str>,
) -> Result<Task> {
    let due = crate::foundation::parse_iso(due_at)?;
    if let Some(r) = remind_at {
        let remind = crate::foundation::parse_iso(r)?;
        if remind > due {
            return Err(AppError::validation("remind_at 必须 ≤ due_at"));
        }
    }
    ensure_active_owner(db.conn(), owner)?;
    let id = Id::new();
    write(
        db,
        WriteCtx::new(actor, "M4", AuditAction::Create, "task", id.as_str())
            .at(now)
            .changes(changes_json(vec![("status", Value::Null, json!("open"))])),
        'C',
        None,
        |tx| {
            tx.execute(
                "INSERT INTO task (id, title, type, due_at, remind_at, status, urgency, owner_id, related_type, related_id, rule_key, source, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                 VALUES (?1,?2,'回访',?3,?4,'open','normal',?5,?6,?7,?8,'手工',?9,?10,?9,?10,1,?11)",
                params![id.as_str(), title, due_at, remind_at, owner.as_str(), related_type.as_str(), related_id.as_str(), rule_key, now, actor.user_id.as_str(), actor.device_id],
            )?;
            let payload = row_to_json(tx, "task", id.as_str())?.unwrap_or(json!({}));
            append_change(
                tx,
                "task",
                id.as_str(),
                ChangeOp::Upsert,
                1,
                &payload,
                None,
                &actor.device_id,
                now,
            )?;
            Ok(())
        },
    )?;
    get_task(db.conn(), &id)
}

pub fn transition_task(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    id: &Id,
    to: TaskStatus,
) -> Result<Task> {
    let task = get_task(db.conn(), id)?;
    let is_owner = task.owner_id == actor.user_id;
    let within = if task.status == TaskStatus::Done {
        task.completed_at
            .as_deref()
            .and_then(|c| crate::foundation::parse_iso(c).ok())
            .map(|c| {
                crate::foundation::parse_iso(now)
                    .map(|n| n - c <= chrono::Duration::hours(24))
                    .unwrap_or(false)
            })
            .unwrap_or(false)
    } else {
        false
    };
    rules::validate_task_transition(task.status, to, is_owner, within)?;
    write(
        db,
        WriteCtx::new(actor, "M4", AuditAction::Update, "task", id.as_str())
            .at(now)
            .changes(changes_json(vec![(
                "status",
                json!(task.status.as_str()),
                json!(to.as_str()),
            )])),
        'U',
        None,
        |tx| {
            let completed = if to == TaskStatus::Done {
                Some(now)
            } else {
                None
            };
            tx.execute(
                "UPDATE task SET status=?2, completed_at=COALESCE(?3, completed_at), updated_at=?4, updated_by=?5, row_version=row_version+1 WHERE id=?1",
                params![id.as_str(), to.as_str(), completed, now, actor.user_id.as_str()],
            )?;
            let payload = row_to_json(tx, "task", id.as_str())?.unwrap_or(json!({}));
            let rv = payload
                .get("row_version")
                .and_then(|v| v.as_i64())
                .unwrap_or(1);
            append_change(
                tx,
                "task",
                id.as_str(),
                ChangeOp::Upsert,
                rv,
                &payload,
                None,
                &actor.device_id,
                now,
            )?;
            Ok(())
        },
    )?;
    get_task(db.conn(), id)
}

pub fn expire_tasks(db: &mut Db, actor: &Actor, now: &str) -> Result<usize> {
    let cutoff = add_days(now, -3)?;
    let ids: Vec<String> = {
        let mut stmt = db.conn().prepare(
            "SELECT id FROM task WHERE status='open' AND deleted_at IS NULL AND due_at < ?1",
        )?;
        let rows = stmt.query_map([cutoff.as_str()], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    for id in &ids {
        let id = Id::from_str_checked(id)?;
        transition_task(db, actor, now, &id, TaskStatus::Expired)?;
    }
    Ok(ids.len())
}

/// 校验日期合法（供测试/应用层复用）。
pub fn validate_dates(sign_date: &str, start: &str, end: &str) -> Result<()> {
    let s = parse_date(sign_date)?;
    let st = parse_date(start)?;
    let en = parse_date(end)?;
    if en < st {
        return Err(AppError::validation("合同 end_date 必须 ≥ start_date"));
    }
    let _ = s;
    Ok(())
}
