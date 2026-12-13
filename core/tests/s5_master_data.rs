//! S5 主数据门禁：客户层级子树深度、状态机 A/B 正反例、阶段历史只追加、BR-05 自动转客户。
use crm_core::models::*;
use crm_core::store::{self, OpportunityTransition};
use crm_core::testkit::*;
use rusqlite::params;

fn new_account(
    fx: &mut Fixture,
    actor: &Actor,
    name: &str,
    parent: Option<&crm_core::Id>,
) -> crm_core::Id {
    let now = fx.now.clone();
    match store::create_account(
        &mut fx.db,
        actor,
        &now,
        NewAccount {
            name: name.into(),
            parent_id: parent.cloned(),
            ..Default::default()
        },
    )
    .unwrap()
    {
        store::CreateAccountOutcome::Created(a) => a.id,
        store::CreateAccountOutcome::Duplicates(c) => panic!("意外重复：{c:?}"),
    }
}

#[test]
fn test_s5_subtree_depth_guard() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let mut parent: Option<crm_core::Id> = None;
    let mut chain = Vec::new();
    for level in 1..=5 {
        let id = new_account(&mut fx, &admin, &format!("S5层次{level}"), parent.as_ref());
        chain.push(id.clone());
        parent = Some(id);
    }
    let x = new_account(&mut fx, &admin, "S5子树根", None);
    let y = new_account(&mut fx, &admin, "S5子树叶", Some(&x));

    // 反例：移动到第 4 层父节点下，子树最深到第 6 层。
    let err = store::update_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &x,
        AccountPatch {
            parent_id: Some(chain[3].clone()),
            ..Default::default()
        },
        None,
    )
    .unwrap_err();
    assert!(
        err.message.contains("5"),
        "子树移动后超过 5 层应拒绝：{}",
        err.message
    );

    // 正例：移动到第 3 层父节点下，子树最深刚好第 5 层。
    store::update_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &x,
        AccountPatch {
            parent_id: Some(chain[2].clone()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let (xd, yd): (i32, i32) = fx
        .db
        .conn()
        .query_row(
            "SELECT (SELECT depth FROM account WHERE id=?1), (SELECT depth FROM account WHERE id=?2)",
            params![x.as_str(), y.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((xd, yd), (4, 5), "合法子树移动后深度正确");

    // 反例：父级指向自身。
    let self_err = store::update_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &chain[0],
        AccountPatch {
            parent_id: Some(chain[0].clone()),
            ..Default::default()
        },
        None,
    )
    .unwrap_err();
    assert!(
        self_err.message.contains("环"),
        "自环应拒绝：{}",
        self_err.message
    );
}

#[test]
fn test_s5_account_transition_matrix() {
    let mut fx = fixture();
    let admin = fx.admin.clone();

    let lead = insert_account(&mut fx, &admin, "S5线索", AccountStatus::Lead).unwrap();
    let forbidden = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &lead.id,
        AccountStatus::Dormant,
        None,
    )
    .unwrap_err();
    assert!(forbidden.message.contains("沉睡"), "{}", forbidden.message);
    let active = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &lead.id,
        AccountStatus::Active,
        None,
    )
    .unwrap();
    assert_eq!(active.status, AccountStatus::Active, "正例：lead→active");

    let dormant = insert_account(&mut fx, &admin, "S5沉睡", AccountStatus::Dormant).unwrap();
    let to_customer = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &dormant.id,
        AccountStatus::Customer,
        None,
    )
    .unwrap_err();
    assert!(
        to_customer.message.contains("成交"),
        "{}",
        to_customer.message
    );
    let churned = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &dormant.id,
        AccountStatus::Churned,
        Some("长期无合作".into()),
    )
    .unwrap();
    assert_eq!(
        churned.status,
        AccountStatus::Churned,
        "正例：dormant→churned"
    );

    let customer = insert_account(&mut fx, &admin, "S5成交", AccountStatus::Customer).unwrap();
    let customer_to_active = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &customer.id,
        AccountStatus::Active,
        None,
    )
    .unwrap();
    assert_eq!(
        customer_to_active.status,
        AccountStatus::Active,
        "正例：customer→active"
    );
    let customer_dormant =
        insert_account(&mut fx, &admin, "S5成交沉睡", AccountStatus::Customer).unwrap();
    let to_dormant = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &customer_dormant.id,
        AccountStatus::Dormant,
        None,
    )
    .unwrap();
    assert_eq!(
        to_dormant.status,
        AccountStatus::Dormant,
        "正例：customer→dormant"
    );

    let churned_from_customer = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &customer.id,
        AccountStatus::Churned,
        None,
    )
    .unwrap_err();
    assert!(
        churned_from_customer.message.contains("churn_reason"),
        "{}",
        churned_from_customer.message
    );

    let revive = insert_account(&mut fx, &admin, "S5流失复活", AccountStatus::Churned).unwrap();
    let no_reason = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &revive.id,
        AccountStatus::Active,
        None,
    )
    .unwrap_err();
    assert!(
        no_reason.message.contains("reason"),
        "{}",
        no_reason.message
    );
    let no_task = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &revive.id,
        AccountStatus::Active,
        Some("客户回访".into()),
    )
    .unwrap_err();
    assert!(no_task.message.contains("复活确认"), "{}", no_task.message);
    store::create_task(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        "客户复活确认",
        "2026-06-05T18:00:00Z",
        None,
        &admin.user_id,
        RelatedType::Account,
        &revive.id,
        Some("revive-s5"),
    )
    .unwrap();
    let revived = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &revive.id,
        AccountStatus::Active,
        Some("客户回访".into()),
    )
    .unwrap();
    assert_eq!(
        revived.status,
        AccountStatus::Active,
        "正例：churned→active（有原因+任务）"
    );

    // 反例：merged 只能由合并产生，不能手工迁入。
    let direct_merge = store::transition_account(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &lead.id,
        AccountStatus::Merged,
        None,
    )
    .unwrap_err();
    assert!(
        direct_merge.message.contains("合并"),
        "{}",
        direct_merge.message
    );
}

fn go(
    fx: &mut Fixture,
    actor: &Actor,
    opp: &crm_core::Id,
    to: OppStage,
    reason: Option<&str>,
    wl: Option<&str>,
) -> crm_core::foundation::Result<Opportunity> {
    store::transition_opportunity(
        &mut fx.db,
        actor,
        &fx.now.clone(),
        opp,
        OpportunityTransition {
            to,
            reason: reason.map(|s| s.into()),
            win_loss_reason: wl.map(|s| s.into()),
            waiver_amount: false,
        },
    )
}

#[test]
fn test_s5_opportunity_forward_skip_and_undo() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &rep, "S5商机客户", AccountStatus::Active).unwrap();

    // 正例：S0→S1 相邻前进无需 reason。
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S0).unwrap();
    let s1 = go(&mut fx, &rep, &opp, OppStage::S1, None, None).unwrap();
    assert_eq!(s1.stage, OppStage::S1);

    // 反例：S0→W 禁止。
    let s0_for_win = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S0).unwrap();
    let bad_win = go(
        &mut fx,
        &rep,
        &s0_for_win,
        OppStage::W,
        Some("直接赢单"),
        None,
    )
    .unwrap_err();
    assert!(bad_win.message.contains("非法"), "{}", bad_win.message);

    // 反例：跳级前进未填 reason；正例：填了 reason 可跳级，且 amount=0 允许。
    let skip = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S0).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE opportunity SET amount_cents=0 WHERE id=?1",
            [skip.as_str()],
        )
        .unwrap();
    let no_reason = go(&mut fx, &rep, &skip, OppStage::S2, None, None).unwrap_err();
    assert!(no_reason.message.contains("跳级"), "{}", no_reason.message);
    let s2 = go(
        &mut fx,
        &rep,
        &skip,
        OppStage::S2,
        Some("客户跳过需求确认"),
        None,
    )
    .unwrap();
    assert_eq!(s2.stage, OppStage::S2);

    // 正例：S1→S2→S3→W 全链路。
    let full = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S1).unwrap();
    go(&mut fx, &rep, &full, OppStage::S2, None, None).unwrap();
    go(&mut fx, &rep, &full, OppStage::S3, None, None).unwrap();
    let won = go(&mut fx, &rep, &full, OppStage::W, Some("签约"), None).unwrap();
    assert_eq!(won.stage, OppStage::W);

    // 正例：L 撤销规则同 W（管理员 ≤24h 回 S3）。
    let lost = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S2).unwrap();
    let l = go(&mut fx, &rep, &lost, OppStage::L, None, Some("价格")).unwrap();
    assert_eq!(l.stage, OppStage::L);
    let undone = store::undo_win(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &lost,
        Some("输单复核".into()),
    )
    .unwrap();
    assert_eq!(undone.stage, OppStage::S3, "L 撤销回 S3");
}

#[test]
fn test_s5_stage_history_append_only() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let account = insert_account(&mut fx, &rep, "S5阶段历史客户", AccountStatus::Active).unwrap();
    let opp = add_open_opportunity(&mut fx, &rep, &account.id, OppStage::S0).unwrap();
    go(&mut fx, &rep, &opp, OppStage::S1, None, None).unwrap();
    let before: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM stage_history WHERE opportunity_id=?1",
            [opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(before, 1);

    let update_err = fx
        .db
        .conn()
        .execute(
            "UPDATE stage_history SET reason='篡改' WHERE opportunity_id=?1",
            [opp.as_str()],
        )
        .unwrap_err();
    assert!(
        update_err.to_string().contains("append_only"),
        "E04 禁改：{update_err}"
    );
    let delete_err = fx
        .db
        .conn()
        .execute(
            "DELETE FROM stage_history WHERE opportunity_id=?1",
            [opp.as_str()],
        )
        .unwrap_err();
    assert!(
        delete_err.to_string().contains("append_only"),
        "E04 禁删：{delete_err}"
    );

    // 插入仍允许：下一次迁移继续追加。
    go(&mut fx, &rep, &opp, OppStage::S2, Some("继续推进"), None).unwrap();
    let after: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM stage_history WHERE opportunity_id=?1",
            [opp.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(after, before + 1, "只追加");
    let row: (String, String) = fx
        .db
        .conn()
        .query_row("SELECT from_stage, to_stage FROM stage_history WHERE opportunity_id=?1 ORDER BY rowid DESC LIMIT 1", [opp.as_str()], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    assert_eq!((row.0.as_str(), row.1.as_str()), ("S1", "S2"));
}

fn insert_contract_with_amount(
    fx: &mut Fixture,
    account: &crm_core::Id,
    amount: i64,
) -> crm_core::Id {
    let id = crm_core::Id::new();
    let now = fx.now.clone();
    let today = &now[0..10];
    fx.db
        .conn()
        .execute(
            "INSERT INTO contract (id,contract_no,title,account_id,amount_cents,currency,sign_date,start_date,end_date,status,payment_terms,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
             VALUES (?1,?2,'BR05合同',?3,?4,'CNY',?5,?5,?5,'draft','一次性',?6,'admin',?6,'admin',1,'dev-admin')",
            params![id.as_str(), format!("HT-BR05-{}", &id.as_str()[18..26]), account.as_str(), amount, today, now],
        )
        .unwrap();
    id
}

fn activate_contract(fx: &mut Fixture, contract: &crm_core::Id) {
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    store::transition_contract(
        &mut fx.db,
        &admin,
        &now,
        contract,
        ContractStatus::PendingApproval,
        None,
    )
    .unwrap();
    store::transition_contract(
        &mut fx.db,
        &admin,
        &now,
        contract,
        ContractStatus::Effective,
        None,
    )
    .unwrap();
}

#[test]
fn test_s5_br05_active_promotes_to_customer_with_system_history() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "BR05活跃客户", AccountStatus::Active).unwrap();
    let contract = insert_contract_with_amount(&mut fx, &account.id, 100000);
    activate_contract(&mut fx, &contract);

    let status: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "customer", "active→customer 自动转客户");
    let (reason, changes): (Option<String>, String) = fx
        .db
        .conn()
        .query_row(
            "SELECT reason, field_changes FROM audit_log WHERE entity_type='account' AND entity_id=?1 AND action='update' ORDER BY rowid DESC LIMIT 1",
            [account.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!(
        reason.unwrap_or_default().contains("system:BR-05"),
        "系统来源写入审计原因"
    );
    assert!(
        changes.contains("\"field\":\"status\"") && changes.contains("customer"),
        "状态变更写 E19 状态历史"
    );

    // 合同再次 effective（另一份）不会把 customer 改回，也不报错。
    let contract2 = insert_contract_with_amount(&mut fx, &account.id, 50000);
    activate_contract(&mut fx, &contract2);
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
}

#[test]
fn test_s5_br05_churned_generates_revive_task_only() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "BR05流失客户", AccountStatus::Churned).unwrap();
    let contract = insert_contract_with_amount(&mut fx, &account.id, 100000);
    activate_contract(&mut fx, &contract);

    let status: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "churned", "churned 不自动改状态");
    let tasks: Vec<(String, String, String)> = {
        let mut stmt = fx
            .db
            .conn()
            .prepare("SELECT title, related_id, rule_key FROM task WHERE related_type='account' AND related_id=?1")
            .unwrap();
        let rows = stmt
            .query_map([account.id.as_str()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        rows.collect::<std::result::Result<Vec<_>, _>>().unwrap()
    };
    assert_eq!(tasks.len(), 1, "生成「客户复活确认」任务");
    assert!(tasks[0].0.contains("复活确认"));
    assert_eq!(tasks[0].1, account.id.as_str());

    // 第二份合同 effective 不重复建任务（rule_key 幂等）。
    let contract2 = insert_contract_with_amount(&mut fx, &account.id, 80000);
    activate_contract(&mut fx, &contract2);
    let count: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM task WHERE related_type='account' AND related_id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1, "复活确认任务不重复");
}

#[test]
fn test_s5_br05_zero_amount_no_trigger() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let account = insert_account(&mut fx, &admin, "BR05零金额客户", AccountStatus::Active).unwrap();
    let contract = insert_contract_with_amount(&mut fx, &account.id, 0);
    activate_contract(&mut fx, &contract);
    let status: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "active", "合同金额 ≤0 不触发自动转客户");
}
