//! S6 跟进规则：BR-03 任务提醒、BR-04 商机停滞。
//!
//! 两条规则都是「扫描型」规则：宿主（桌面托盘服务 / server 定时任务）按固定节拍调用，
//! 领域层只依赖注入的 `Notifier` 端口与数据库，不直接碰系统通知 API。
//!
//! BR-05（合同 effective 自动转客户）在 `store::auto_promote_account_on_contract`，
//! 由 `transition_contract` 在同一次用例调用内触发，本模块不重复实现。

use crate::foundation::{iso, parse_iso, AppError, Id, Result};
use crate::models::*;
use crate::ports::Notifier;
use crate::store::{self, Db};
use chrono::{Datelike, Duration, FixedOffset, TimeZone, Timelike, Weekday};
use rusqlite::params;
use serde_json::json;

/// 免打扰策略（BR-03）。默认 20:00–08:00 与周六日；时区固定 Asia/Shanghai（UTC+8，无夏令时）。
#[derive(Clone, Copy, Debug)]
pub struct ReminderPolicy {
    /// 夜间免打扰开始小时（含），默认 20。
    pub quiet_start_hour: u32,
    /// 夜间免打扰结束小时（不含），默认 8。
    pub quiet_end_hour: u32,
    /// 周六日是否全天免打扰。
    pub quiet_weekends: bool,
    /// 同一任务提醒的去重窗口（小时），默认 24。
    pub dedupe_hours: i64,
}

impl Default for ReminderPolicy {
    fn default() -> Self {
        ReminderPolicy {
            quiet_start_hour: 20,
            quiet_end_hour: 8,
            quiet_weekends: true,
            dedupe_hours: 24,
        }
    }
}

/// 一次提醒扫描的结果，供门禁断言与运营日志使用。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReminderRun {
    /// 已发通知且已写 audit(action=notify) 的任务数。
    pub notified: usize,
    /// 已到点但落在免打扰时段、顺延到下一工作时段的任务数。
    pub postponed: usize,
    /// 已到点但同一任务在去重窗口内已提醒过、被抑制的任务数。
    pub suppressed: usize,
    /// 已到点但任务已 done/cancelled/expired，按 BR-03 不提醒的任务数。
    pub skipped_terminal: usize,
}

fn shanghai() -> FixedOffset {
    FixedOffset::east_opt(8 * 3600).expect("UTC+8 valid")
}

/// 判断某一时刻是否处于默认免打扰时段：夜间 20:00–08:00 或周六日。
pub fn is_quiet_hours(now: &str, policy: &ReminderPolicy) -> Result<bool> {
    let utc = parse_iso(now)?;
    let local = utc.with_timezone(&shanghai());
    if policy.quiet_weekends && matches!(local.weekday(), Weekday::Sat | Weekday::Sun) {
        return Ok(true);
    }
    let hour = local.hour();
    if policy.quiet_start_hour == policy.quiet_end_hour {
        return Ok(false);
    }
    if policy.quiet_start_hour > policy.quiet_end_hour {
        // 跨午夜：20:00–24:00 或 00:00–08:00。
        Ok(hour >= policy.quiet_start_hour || hour < policy.quiet_end_hour)
    } else {
        Ok(hour >= policy.quiet_start_hour && hour < policy.quiet_end_hour)
    }
}

/// 免打扰顺延后的下一工作时段起点（用于日志/报告；扫描本身只需跳过）。
pub fn next_work_start(now: &str, policy: &ReminderPolicy) -> Result<String> {
    let utc = parse_iso(now)?;
    let local = utc.with_timezone(&shanghai());
    let start_hour = if policy.quiet_start_hour == policy.quiet_end_hour {
        0
    } else {
        policy.quiet_end_hour
    };
    let mut cursor = local
        .date_naive()
        .and_hms_opt(start_hour, 0, 0)
        .ok_or_else(|| AppError::validation("非法的免打扰结束小时"))?;
    if local.time() >= cursor.time() {
        cursor += Duration::days(1);
    }
    if policy.quiet_weekends {
        let mut guard = 0;
        while matches!(cursor.weekday(), Weekday::Sat | Weekday::Sun) {
            cursor += Duration::days(1);
            guard += 1;
            if guard > 14 {
                return Err(AppError::internal("免打扰顺延超过 14 天"));
            }
        }
    }
    let start_local = shanghai()
        .from_local_datetime(&cursor)
        .single()
        .ok_or_else(|| AppError::internal("免打扰顺延时间无法解析"))?;
    Ok(iso(start_local.with_timezone(&chrono::Utc)))
}

fn audit_notify(db: &mut Db, actor: &Actor, task: &Task, now: &str, key: &str) -> Result<()> {
    let tx = db.conn_mut().transaction()?;
    let ctx = store::WriteCtx::new(actor, "M4", AuditAction::Notify, "task", task.id.as_str())
        .at(now)
        .reason(Some(format!("system:BR-03 key={key}")))
        .changes(json!([{
            "field": "remind_at",
            "before": task.remind_at,
            "after": now,
        }]));
    store::insert_audit(&tx, &ctx, AuditResult::Success)?;
    tx.commit()?;
    Ok(())
}

fn notified_within(conn: &rusqlite::Connection, task: &Id, cutoff: &str) -> Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM audit_log
         WHERE action='notify' AND entity_type='task' AND entity_id=?1 AND result='success' AND at > ?2",
        params![task.as_str(), cutoff],
        |r| r.get(0),
    )?;
    Ok(count > 0)
}

/// BR-03 提醒扫描：`status=open && remind_at ≤ now` 的任务发通知并写 `audit(action=notify)`。
///
/// - 免打扰：夜间 20:00–08:00、周六日不发送，等下一工作时段扫描再补发（结果计 `postponed`）。
/// - 去重：同一任务在 `dedupe_hours` 窗口内只提醒一次，按任务 id 查 `audit(action=notify)`；
///   `ux_task_rule_key` 保证同一 rule_key 只有一条任务，因此等价于「同 rule_key 24h 一次」，结果计 `suppressed`。
/// - 终态：done/cancelled/expired 不提醒，结果计 `skipped_terminal`。
pub fn run_due_reminders(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    notifier: &dyn Notifier,
    policy: ReminderPolicy,
) -> Result<ReminderRun> {
    let now_dt = parse_iso(now)?;
    let cutoff = iso(now_dt - Duration::hours(policy.dedupe_hours));
    let mut run = ReminderRun::default();

    run.skipped_terminal = store::get_i64(
        db.conn(),
        "SELECT COUNT(*) FROM task
         WHERE status IN ('done','cancelled','expired') AND remind_at IS NOT NULL
           AND remind_at <= ?1 AND deleted_at IS NULL",
        [now],
    )? as usize;

    let due: Vec<Task> = {
        let sql = format!(
            "SELECT {} FROM task
             WHERE status='open' AND remind_at IS NOT NULL AND remind_at <= ?1 AND deleted_at IS NULL
             ORDER BY remind_at, id",
            store::TASK_COLS
        );
        let mut stmt = db.conn().prepare(&sql)?;
        let rows = stmt.query_map([now], store::map_task)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };

    if is_quiet_hours(now, &policy)? {
        run.postponed = due.len();
        return Ok(run);
    }

    for task in due {
        if notified_within(db.conn(), &task.id, &cutoff)? {
            run.suppressed += 1;
            continue;
        }
        let key = task
            .rule_key
            .as_deref()
            .map(|k| k.to_string())
            .unwrap_or_else(|| format!("task:{}", task.id));
        let title = format!("任务提醒：{}", task.title);
        let body = format!(
            "任务「{}」将于 {} 到期，请及时跟进。",
            task.title, task.due_at
        );
        notifier.notify(&task.owner_id, &title, &body, task.rule_key.as_deref())?;
        audit_notify(db, actor, &task, now, &key)?;
        run.notified += 1;
    }
    Ok(run)
}

/// BR-04 商机停滞阈值（天）。S1=14、S2=21、S3=14，可按阶段配置。
#[derive(Clone, Copy, Debug)]
pub struct StaleThresholds {
    pub s1_days: i64,
    pub s2_days: i64,
    pub s3_days: i64,
}

impl Default for StaleThresholds {
    fn default() -> Self {
        StaleThresholds {
            s1_days: 14,
            s2_days: 21,
            s3_days: 14,
        }
    }
}

impl StaleThresholds {
    pub fn days_for(&self, stage: OppStage) -> Option<i64> {
        match stage {
            OppStage::S1 => Some(self.s1_days),
            OppStage::S2 => Some(self.s2_days),
            OppStage::S3 => Some(self.s3_days),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StaleRun {
    /// 本次新置 is_stale=true 的商机数。
    pub marked: usize,
    /// 本次实际插入的停滞跟进任务数（唯一 rule_key 幂等）。
    pub tasks_created: usize,
}

/// BR-04 商机停滞扫描：S1/S2/S3 超过阶段阈值 → `is_stale=true` 并为 owner 生成跟进任务。
///
/// - 阈值：S1 14d / S2 21d / S3 14d（可用 `StaleThresholds` 覆盖）；
/// - 跳过：`frozen=true`、`amount_cents=0`、非 S1/S2/S3；
/// - 幂等：`rule_key=stale:{opp_id}:{stage}`，同一商机同一阶段只生成一次；
/// - 阶段变更在 `transition_opportunity`/`undo_win` 内复位 `is_stale`，新阶段重新计时。
pub fn mark_stale_opportunities(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    thresholds: StaleThresholds,
) -> Result<StaleRun> {
    let now_dt = parse_iso(now)?;
    let sql = format!(
        "SELECT {} FROM opportunity
         WHERE deleted_at IS NULL AND stage IN ('S1','S2','S3')
           AND is_stale=0 AND frozen=0 AND amount_cents>0
         ORDER BY stage_entered_at, id",
        store::OPP_COLS
    );
    let candidates: Vec<Opportunity> = {
        let mut stmt = db.conn().prepare(&sql)?;
        let rows = stmt.query_map([], store::map_opportunity)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };

    let mut run = StaleRun::default();
    for opp in candidates {
        let Some(days) = thresholds.days_for(opp.stage) else {
            continue;
        };
        let entered = parse_iso(&opp.stage_entered_at)?;
        if now_dt - entered <= Duration::days(days) {
            continue;
        }
        let rule_key = format!("stale:{}:{}", opp.id.as_str(), opp.stage.as_str());
        let inserted = store::mark_stale_and_create_task(db, actor, now, &opp, &rule_key)?;
        run.marked += 1;
        run.tasks_created += inserted;
    }
    Ok(run)
}
