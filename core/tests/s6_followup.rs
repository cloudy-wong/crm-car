//! S6 合同跟进门禁用例：状态机 C/D、BR-03 提醒、BR-04 停滞、BR-05 自动转客户回归。
//!
//! 用例先于实现编写：`cargo test -p crm-core --test s6_followup` 应先红后绿。

use chrono::Duration;
use crm_core::followup::{self, ReminderPolicy, StaleThresholds};
use crm_core::foundation::{iso, parse_iso};
use crm_core::models::*;
use crm_core::ports::MemoryNotifier;
use crm_core::store;
use crm_core::testkit::*;
use crm_core::{Currency, Id};
use rusqlite::params;

// ---------------------------------------------------------------------------
// 夹具助手
// ---------------------------------------------------------------------------

fn make_task(
    fx: &mut Fixture,
    owner: &Actor,
    account: &Id,
    title: &str,
    due: &str,
    remind: Option<&str>,
) -> Task {
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    store::create_task(
        &mut fx.db,
        &admin,
        &now,
        title,
        due,
        remind,
        &owner.user_id,
        RelatedType::Account,
        account,
        None,
    )
    .unwrap()
}

fn make_task_with_key(
    fx: &mut Fixture,
    owner: &Actor,
    account: &Id,
    title: &str,
    due: &str,
    remind: Option<&str>,
    rule_key: &str,
) -> Task {
    let now = fx.now.clone();
    let admin = fx.admin.clone();
    store::create_task(
        &mut fx.db,
        &admin,
        &now,
        title,
        due,
        remind,
        &owner.user_id,
        RelatedType::Account,
        account,
        Some(rule_key),
    )
    .unwrap()
}

fn count_notify_audits(conn: &rusqlite::Connection, task: &Id) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM audit_log WHERE action='notify' AND entity_type='task' AND entity_id=?1",
        [task.as_str()],
        |r| r.get(0),
    )
    .unwrap()
}

fn task_status(conn: &rusqlite::Connection, task: &Id) -> String {
    conn.query_row(
        "SELECT status FROM task WHERE id=?1",
        [task.as_str()],
        |r| r.get(0),
    )
    .unwrap()
}

fn age_opportunity(fx: &mut Fixture, id: &Id, stage: OppStage, days_ago: i64) {
    let now = parse_iso(&fx.now).unwrap();
    let entered = iso(now - Duration::days(days_ago));
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET stage=?2, stage_entered_at=?3, stage_weight=?4 WHERE id=?1",
            params![
                id.as_str(),
                stage.as_str(),
                entered,
                crm_core::rules::stage_weight(stage)
            ],
        )
        .unwrap();
}

fn opportunity_is_stale(conn: &rusqlite::Connection, id: &Id) -> bool {
    conn.query_row(
        "SELECT is_stale FROM opportunity WHERE id=?1",
        [id.as_str()],
        |r| r.get::<_, i64>(0),
    )
    .unwrap()
        != 0
}

fn task_for_opp(fx: &Fixture, opp: &Id) -> Vec<(String, String, String)> {
    let mut stmt = fx
        .db
        .conn()
        .prepare("SELECT title, rule_key, urgency FROM task WHERE related_type='opportunity' AND related_id=?1 ORDER BY rule_key")
        .unwrap();
    let rows = stmt
        .query_map([opp.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap();
    rows.collect::<std::result::Result<Vec<_>, _>>().unwrap()
}

// ---------------------------------------------------------------------------
// 状态机 C：合同
// ---------------------------------------------------------------------------

#[test]
fn test_s6_contract_transition_matrix() {
    use ContractStatus::*;
    let all = [
        Draft,
        PendingApproval,
        Effective,
        Performing,
        Completed,
        Terminated,
    ];
    let allowed = [
        (Draft, PendingApproval),
        (PendingApproval, Draft),
        (PendingApproval, Effective),
        (Effective, Performing),
        (Effective, Completed),
        (Effective, Terminated),
        (Performing, Completed),
        (Performing, Terminated),
    ];
    for from in all {
        for to in all {
            let expected = allowed.contains(&(from, to));
            let reason = if to == Terminated {
                Some("客户解约")
            } else {
                None
            };
            let got = crm_core::rules::validate_contract_transition(from, to, reason).is_ok();
            assert_eq!(
                got,
                expected,
                "合同迁移 {} → {} 期望 {expected}，实际 {got}",
                from.as_str(),
                to.as_str()
            );
        }
    }
    // terminated 只能自 effective/performing 迁出，且必须给 reason。
    let no_reason =
        crm_core::rules::validate_contract_transition(Effective, Terminated, None).unwrap_err();
    assert!(
        no_reason.message.contains("terminate_reason"),
        "{}",
        no_reason.message
    );
    let blank_reason =
        crm_core::rules::validate_contract_transition(Performing, Terminated, Some("   "))
            .unwrap_err();
    assert!(
        blank_reason.message.contains("terminate_reason"),
        "{}",
        blank_reason.message
    );
}

// ---------------------------------------------------------------------------
// 状态机 D：任务
// ---------------------------------------------------------------------------

#[test]
fn test_s6_task_transition_matrix() {
    use TaskStatus::*;
    let all = [Open, Done, Cancelled, Expired];
    for from in all {
        for to in all {
            let expected = matches!(
                (from, to),
                (Open, Done | Cancelled | Expired) | (Done, Open)
            );
            let got = crm_core::rules::validate_task_transition(from, to, true, true).is_ok();
            assert_eq!(
                got,
                expected,
                "任务迁移 {} → {} 期望 {expected}，实际 {got}",
                from.as_str(),
                to.as_str()
            );
        }
    }
    // done→open 的两个附加条件：本人 + 24h 内。
    assert!(
        crm_core::rules::validate_task_transition(Done, Open, false, true)
            .unwrap_err()
            .message
            .contains("本人")
    );
    assert!(
        crm_core::rules::validate_task_transition(Done, Open, true, false)
            .unwrap_err()
            .message
            .contains("24 小时")
    );
    // expired 不可回 open，与状态机 D 需求一致。
    assert!(crm_core::rules::validate_task_transition(Expired, Open, true, true).is_err());
}

#[test]
fn test_s6_task_done_undo_owner_24h() {
    let mut fx = fixture_at("2026-06-01T10:00:00Z");
    let admin = fx.admin.clone();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &admin, "任务撤销客户", AccountStatus::Active).unwrap();
    let task = make_task(
        &mut fx,
        &rep,
        &account.id,
        "回访任务",
        "2026-06-01T12:00:00Z",
        Some("2026-06-01T11:00:00Z"),
    );

    let done = store::transition_task(
        &mut fx.db,
        &rep,
        "2026-06-01T10:10:00Z",
        &task.id,
        TaskStatus::Done,
    )
    .unwrap();
    assert_eq!(done.status, TaskStatus::Done);
    assert_eq!(done.completed_at.as_deref(), Some("2026-06-01T10:10:00Z"));

    // 非本人即使 24h 内也不能撤销。
    let denied = store::transition_task(
        &mut fx.db,
        &admin,
        "2026-06-01T10:20:00Z",
        &task.id,
        TaskStatus::Open,
    )
    .unwrap_err();
    assert_eq!(
        denied.code,
        crm_core::ErrorCode::Denied,
        "{}",
        denied.message
    );

    // 本人 24h 内可撤销回 open。
    let reopened = store::transition_task(
        &mut fx.db,
        &rep,
        "2026-06-01T23:00:00Z",
        &task.id,
        TaskStatus::Open,
    )
    .unwrap();
    assert_eq!(reopened.status, TaskStatus::Open);

    // 再次完成后超过 24h，本人也不能撤销。
    store::transition_task(
        &mut fx.db,
        &rep,
        "2026-06-02T08:00:00Z",
        &task.id,
        TaskStatus::Done,
    )
    .unwrap();
    let late = store::transition_task(
        &mut fx.db,
        &rep,
        "2026-06-03T09:00:00Z",
        &task.id,
        TaskStatus::Open,
    )
    .unwrap_err();
    assert!(late.message.contains("24 小时"), "{}", late.message);
}

#[test]
fn test_s6_task_expired_auto_and_immutable() {
    let mut fx = fixture_at("2026-06-10T00:00:00Z");
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "任务过期客户", AccountStatus::Active).unwrap();
    let old = make_task(
        &mut fx,
        &admin,
        &account.id,
        "过期任务",
        "2026-06-05T00:00:00Z",
        Some("2026-06-04T00:00:00Z"),
    );
    let recent = make_task(
        &mut fx,
        &admin,
        &account.id,
        "未过期任务",
        "2026-06-07T00:00:00Z",
        Some("2026-06-06T00:00:00Z"),
    );
    let boundary = make_task(
        &mut fx,
        &admin,
        &account.id,
        "边界任务",
        "2026-06-07T00:00:00Z",
        None,
    );

    let expired = store::expire_tasks(&mut fx.db, &admin, &fx.now.clone()).unwrap();
    assert_eq!(expired, 1, "只过期 due_at < now-3d 的任务");
    assert_eq!(task_status(fx.db.conn(), &old.id), "expired");
    assert_eq!(task_status(fx.db.conn(), &recent.id), "open");
    assert_eq!(task_status(fx.db.conn(), &boundary.id), "open");

    let reopen = store::transition_task(
        &mut fx.db,
        &admin,
        "2026-06-10T00:00:00Z",
        &old.id,
        TaskStatus::Open,
    )
    .unwrap_err();
    assert!(reopen.message.contains("非法"), "{}", reopen.message);
}

#[test]
fn test_s6_task_create_validation() {
    let mut fx = fixture_at("2026-06-01T10:00:00Z");
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "任务校验客户", AccountStatus::Active).unwrap();

    let now = fx.now.clone();
    let bad_remind = store::create_task(
        &mut fx.db,
        &admin,
        &now,
        "提醒晚于到期",
        "2026-06-01T12:00:00Z",
        Some("2026-06-01T13:00:00Z"),
        &admin.user_id,
        RelatedType::Account,
        &account.id,
        None,
    )
    .unwrap_err();
    assert!(
        bad_remind.message.contains("remind_at"),
        "{}",
        bad_remind.message
    );

    fx.db
        .conn()
        .execute(
            "UPDATE user SET status='disabled' WHERE id=?1",
            [admin.user_id.as_str()],
        )
        .unwrap();
    let disabled_owner = store::create_task(
        &mut fx.db,
        &admin,
        &now,
        "失效负责人",
        "2026-06-01T12:00:00Z",
        None,
        &admin.user_id,
        RelatedType::Account,
        &account.id,
        None,
    )
    .unwrap_err();
    assert!(
        disabled_owner.message.contains("active"),
        "{}",
        disabled_owner.message
    );
}

// ---------------------------------------------------------------------------
// BR-03 提醒
// ---------------------------------------------------------------------------

#[test]
fn test_s6_br03_due_reminder_notifies_once_per_24h() {
    let mut fx = fixture_at("2026-06-01T10:00:00Z");
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "提醒客户", AccountStatus::Active).unwrap();
    let task = make_task_with_key(
        &mut fx,
        &admin,
        &account.id,
        "合同到期提醒",
        "2026-06-01T12:00:00Z",
        Some("2026-06-01T09:00:00Z"),
        "contract:test:1",
    );
    let notifier = MemoryNotifier::default();

    let first = followup::run_due_reminders(
        &mut fx.db,
        &admin,
        "2026-06-01T10:00:00Z",
        &notifier,
        ReminderPolicy::default(),
    )
    .unwrap();
    assert_eq!(first.notified, 1);
    assert_eq!(notifier.sent.lock().unwrap().len(), 1);
    assert_eq!(count_notify_audits(fx.db.conn(), &task.id), 1);
    let (reason, action): (Option<String>, String) = fx
        .db
        .conn()
        .query_row(
            "SELECT reason, action FROM audit_log WHERE entity_type='task' AND entity_id=?1 ORDER BY rowid DESC LIMIT 1",
            [task.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(action, "notify");
    assert!(
        reason.unwrap_or_default().contains("system:BR-03"),
        "审计要标记系统来源"
    );

    // 同一任务 24h 内只提醒一次。
    let second = followup::run_due_reminders(
        &mut fx.db,
        &admin,
        "2026-06-01T11:00:00Z",
        &notifier,
        ReminderPolicy::default(),
    )
    .unwrap();
    assert_eq!(second.notified, 0);
    assert_eq!(second.suppressed, 1);
    assert_eq!(notifier.sent.lock().unwrap().len(), 1);

    // 超过 24h 且任务仍未终结，可再次提醒。
    let third = followup::run_due_reminders(
        &mut fx.db,
        &admin,
        "2026-06-02T10:01:00Z",
        &notifier,
        ReminderPolicy::default(),
    )
    .unwrap();
    assert_eq!(third.notified, 1);
    assert_eq!(notifier.sent.lock().unwrap().len(), 2);
}

#[test]
fn test_s6_br03_not_before_remind_and_terminal_skip() {
    let mut fx = fixture_at("2026-06-01T10:00:00Z");
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "提醒终态客户", AccountStatus::Active).unwrap();
    let notifier = MemoryNotifier::default();

    let future = make_task(
        &mut fx,
        &admin,
        &account.id,
        "尚未到点",
        "2026-06-01T12:00:00Z",
        Some("2026-06-01T11:00:00Z"),
    );
    let done = make_task(
        &mut fx,
        &admin,
        &account.id,
        "已完成",
        "2026-06-01T12:00:00Z",
        Some("2026-06-01T09:00:00Z"),
    );
    let cancelled = make_task(
        &mut fx,
        &admin,
        &account.id,
        "已取消",
        "2026-06-01T12:00:00Z",
        Some("2026-06-01T09:00:00Z"),
    );
    let expired = make_task(
        &mut fx,
        &admin,
        &account.id,
        "已过期",
        "2026-06-01T12:00:00Z",
        Some("2026-06-01T09:00:00Z"),
    );
    store::transition_task(
        &mut fx.db,
        &admin,
        "2026-06-01T09:30:00Z",
        &done.id,
        TaskStatus::Done,
    )
    .unwrap();
    store::transition_task(
        &mut fx.db,
        &admin,
        "2026-06-01T09:30:00Z",
        &cancelled.id,
        TaskStatus::Cancelled,
    )
    .unwrap();
    store::transition_task(
        &mut fx.db,
        &admin,
        "2026-06-01T09:30:00Z",
        &expired.id,
        TaskStatus::Expired,
    )
    .unwrap();

    let run = followup::run_due_reminders(
        &mut fx.db,
        &admin,
        "2026-06-01T10:00:00Z",
        &notifier,
        ReminderPolicy::default(),
    )
    .unwrap();
    assert_eq!(run.notified, 0, "只有 remind_at≤now 且 open 的任务提醒");
    assert_eq!(run.skipped_terminal, 3, "done/cancelled/expired 都不提醒");
    assert_eq!(notifier.sent.lock().unwrap().len(), 0);
    assert_eq!(count_notify_audits(fx.db.conn(), &future.id), 0);
    assert_eq!(count_notify_audits(fx.db.conn(), &done.id), 0);
}

#[test]
fn test_s6_br03_quiet_hours_postpone_to_work_start() {
    // 周五 21:00（Asia/Shanghai）创建到点提醒：免打扰，顺延到周一 08:00。
    let mut fx = fixture_at("2026-06-05T13:00:00Z");
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "免打扰客户", AccountStatus::Active).unwrap();
    let task = make_task(
        &mut fx,
        &admin,
        &account.id,
        "周末提醒",
        "2026-06-05T15:00:00Z",
        Some("2026-06-05T13:00:00Z"),
    );
    let notifier = MemoryNotifier::default();

    // 周五 21:30 CST：夜间免打扰。
    let friday = followup::run_due_reminders(
        &mut fx.db,
        &admin,
        "2026-06-05T13:30:00Z",
        &notifier,
        ReminderPolicy::default(),
    )
    .unwrap();
    assert_eq!(friday.notified, 0);
    assert_eq!(friday.postponed, 1);
    assert_eq!(
        followup::next_work_start("2026-06-05T13:30:00Z", &ReminderPolicy::default()).unwrap(),
        "2026-06-08T00:00:00Z",
        "周五夜间顺延到周一 08:00 CST"
    );

    // 周六 10:00 CST：周末免打扰。
    let saturday = followup::run_due_reminders(
        &mut fx.db,
        &admin,
        "2026-06-06T02:00:00Z",
        &notifier,
        ReminderPolicy::default(),
    )
    .unwrap();
    assert_eq!(saturday.notified, 0);
    assert_eq!(saturday.postponed, 1);

    // 周一 07:59 CST：仍处夜间免打扰。
    let before = followup::run_due_reminders(
        &mut fx.db,
        &admin,
        "2026-06-07T23:59:00Z",
        &notifier,
        ReminderPolicy::default(),
    )
    .unwrap();
    assert_eq!(before.notified, 0);
    assert_eq!(before.postponed, 1);

    // 周一 08:00 CST：工作时段起点，补发一次。
    let monday = followup::run_due_reminders(
        &mut fx.db,
        &admin,
        "2026-06-08T00:00:00Z",
        &notifier,
        ReminderPolicy::default(),
    )
    .unwrap();
    assert_eq!(monday.notified, 1);
    assert_eq!(notifier.sent.lock().unwrap().len(), 1);
    assert_eq!(count_notify_audits(fx.db.conn(), &task.id), 1);
}

// ---------------------------------------------------------------------------
// BR-04 商机停滞
// ---------------------------------------------------------------------------

#[test]
fn test_s6_br04_stale_thresholds_and_task_once() {
    let mut fx = fixture_at("2026-06-01T00:00:00Z");
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "停滞商机客户", AccountStatus::Active).unwrap();

    let s1_boundary = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S1).unwrap();
    age_opportunity(&mut fx, &s1_boundary, OppStage::S1, 14);
    let s1_over = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S1).unwrap();
    age_opportunity(&mut fx, &s1_over, OppStage::S1, 15);
    let s2_boundary = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S2).unwrap();
    age_opportunity(&mut fx, &s2_boundary, OppStage::S2, 21);
    let s2_over = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S2).unwrap();
    age_opportunity(&mut fx, &s2_over, OppStage::S2, 22);
    let s3_over = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S3).unwrap();
    age_opportunity(&mut fx, &s3_over, OppStage::S3, 15);

    let run = followup::mark_stale_opportunities(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        StaleThresholds::default(),
    )
    .unwrap();
    assert_eq!(run.marked, 3, "S1=14d/S2=21d/S3=14d 超阈值才置 stale");
    assert_eq!(run.tasks_created, 3);
    assert!(
        !opportunity_is_stale(fx.db.conn(), &s1_boundary),
        "恰好 14 天不算超阈值"
    );
    assert!(
        !opportunity_is_stale(fx.db.conn(), &s2_boundary),
        "恰好 21 天不算超阈值"
    );
    assert!(opportunity_is_stale(fx.db.conn(), &s1_over));
    assert!(opportunity_is_stale(fx.db.conn(), &s2_over));
    assert!(opportunity_is_stale(fx.db.conn(), &s3_over));

    let tasks = task_for_opp(&fx, &s1_over);
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].1, format!("stale:{}:S1", s1_over.as_str()));
    assert_eq!(tasks[0].2, "normal", "停滞任务 urgency=normal");
    let task_id: String = fx
        .db
        .conn()
        .query_row(
            "SELECT id FROM task WHERE rule_key=?1",
            [tasks[0].1.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    let synced: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM change_log WHERE entity='task' AND entity_id=?1",
            [task_id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(synced, 1, "规则生成的任务要写 change_log 供同步");

    // 同一商机同一阶段只生成一次。
    let again = followup::mark_stale_opportunities(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        StaleThresholds::default(),
    )
    .unwrap();
    assert_eq!(again.marked, 0);
    assert_eq!(again.tasks_created, 0);
    assert_eq!(task_for_opp(&fx, &s1_over).len(), 1);
}

#[test]
fn test_s6_br04_frozen_and_zero_amount_skip() {
    let mut fx = fixture_at("2026-06-01T00:00:00Z");
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "停滞豁免客户", AccountStatus::Active).unwrap();
    let frozen = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S1).unwrap();
    age_opportunity(&mut fx, &frozen, OppStage::S1, 30);
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET frozen=1 WHERE id=?1",
            [frozen.as_str()],
        )
        .unwrap();
    let zero = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S2).unwrap();
    age_opportunity(&mut fx, &zero, OppStage::S2, 30);
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET amount_cents=0 WHERE id=?1",
            [zero.as_str()],
        )
        .unwrap();
    let s0 = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S0).unwrap();
    age_opportunity(&mut fx, &s0, OppStage::S0, 30);

    let run = followup::mark_stale_opportunities(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        StaleThresholds::default(),
    )
    .unwrap();
    assert_eq!(run.marked, 0);
    assert_eq!(run.tasks_created, 0);
    assert!(!opportunity_is_stale(fx.db.conn(), &frozen));
    assert!(!opportunity_is_stale(fx.db.conn(), &zero));
    assert!(!opportunity_is_stale(fx.db.conn(), &s0));
    assert!(task_for_opp(&fx, &frozen).is_empty());
    assert!(task_for_opp(&fx, &zero).is_empty());
}

#[test]
fn test_s6_br04_stage_change_resets_stale_and_allows_new_stage_task() {
    let mut fx = fixture_at("2026-06-01T00:00:00Z");
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "阶段变更客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S1).unwrap();
    age_opportunity(&mut fx, &opp, OppStage::S1, 15);

    followup::mark_stale_opportunities(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        StaleThresholds::default(),
    )
    .unwrap();
    assert!(opportunity_is_stale(fx.db.conn(), &opp));

    // 阶段前进后 is_stale 必须复位，新阶段重新计时。
    store::transition_opportunity(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &opp,
        store::OpportunityTransition {
            to: OppStage::S2,
            reason: None,
            win_loss_reason: None,
            waiver_amount: false,
        },
    )
    .unwrap();
    assert!(
        !opportunity_is_stale(fx.db.conn(), &opp),
        "阶段变更后 is_stale 复位"
    );

    let later = iso(parse_iso(&fx.now).unwrap() + Duration::days(22));
    let run =
        followup::mark_stale_opportunities(&mut fx.db, &admin, &later, StaleThresholds::default())
            .unwrap();
    assert_eq!(run.marked, 1, "S2 新阶段超过 21 天再次置 stale");
    assert_eq!(run.tasks_created, 1, "新阶段生成新的 rule_key");
    assert!(opportunity_is_stale(fx.db.conn(), &opp));
    let keys: Vec<String> = task_for_opp(&fx, &opp).into_iter().map(|t| t.1).collect();
    assert!(keys.contains(&format!("stale:{}:S1", opp.as_str())));
    assert!(keys.contains(&format!("stale:{}:S2", opp.as_str())));
}

// ---------------------------------------------------------------------------
// BR-05 自动转客户（S5 回归，S6 复跑）
// ---------------------------------------------------------------------------

#[test]
fn test_s6_br05_effective_promotes_only_active_and_is_idempotent() {
    let mut fx = fixture_at("2026-06-01T00:00:00Z");
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "S6 自动转客户", AccountStatus::Active).unwrap();

    let now = fx.now.clone();
    let make_contract = |fx: &mut Fixture, amount: i64| {
        store::create_contract(
            &mut fx.db,
            &admin,
            &now,
            store::NewContract {
                contract_no: None,
                title: "S6 合同".into(),
                account_id: account.id.clone(),
                opportunity_id: None,
                amount_cents: amount,
                currency: Currency::CNY,
                sign_date: "2026-06-01".into(),
                start_date: Some("2026-06-01".into()),
                end_date: Some("2027-06-01".into()),
                payment_terms: Some("一次性".into()),
                lines: vec![ContractLineInput {
                    product_id: None,
                    item_name: "服务".into(),
                    qty_milli: 1000,
                    unit_price_cents: amount,
                    discount_bp: 0,
                }],
            },
        )
        .unwrap()
    };

    let c1 = make_contract(&mut fx, 10000);
    for to in [ContractStatus::PendingApproval, ContractStatus::Effective] {
        store::transition_contract(&mut fx.db, &admin, &now, &c1.id, to, None).unwrap();
    }
    let status: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "customer");

    // 第二份合同 effective：已是 customer，不重复写状态；也不报错。
    let c2 = make_contract(&mut fx, 20000);
    for to in [ContractStatus::PendingApproval, ContractStatus::Effective] {
        store::transition_contract(&mut fx.db, &admin, &now, &c2.id, to, None).unwrap();
    }
    let status2: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status2, "customer");

    let count: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM audit_log WHERE entity_type='account' AND action='update' AND reason LIKE 'system:BR-05%'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1, "只在 active→customer 时写一次系统状态变更");

    // churned 客户：不自动改状态，只生成复活确认任务，并写 change_log 供同步。
    let churned = insert_account(&mut fx, &admin, "S6 流失复活", AccountStatus::Churned).unwrap();
    let c4 = store::create_contract(
        &mut fx.db,
        &admin,
        &now,
        store::NewContract {
            contract_no: None,
            title: "流失客户合同".into(),
            account_id: churned.id.clone(),
            opportunity_id: None,
            amount_cents: 30000,
            currency: Currency::CNY,
            sign_date: "2026-06-01".into(),
            start_date: Some("2026-06-01".into()),
            end_date: Some("2027-06-01".into()),
            payment_terms: Some("一次性".into()),
            lines: vec![ContractLineInput {
                product_id: None,
                item_name: "服务".into(),
                qty_milli: 1000,
                unit_price_cents: 30000,
                discount_bp: 0,
            }],
        },
    )
    .unwrap();
    for to in [ContractStatus::PendingApproval, ContractStatus::Effective] {
        store::transition_contract(&mut fx.db, &admin, &now, &c4.id, to, None).unwrap();
    }
    let status3: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM account WHERE id=?1",
            [churned.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status3, "churned", "churned 不自动改状态");
    let revive_task: String = fx
        .db
        .conn()
        .query_row(
            "SELECT id FROM task WHERE rule_key=?1",
            [format!("revive:{}", churned.id.as_str())],
            |r| r.get(0),
        )
        .unwrap();
    let revive_synced: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM change_log WHERE entity='task' AND entity_id=?1",
            [revive_task.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(revive_synced, 1, "复活确认任务要写 change_log 供同步");
}
