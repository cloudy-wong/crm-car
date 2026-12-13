//! 应用层用例：宿主（Tauri 命令层 / axum handler）只做参数校验与调用这里，UI 内不写业务判断。

use crate::foundation::{Id, Result};
use crate::models::*;
use crate::ports::Ports;
use crate::store::{self, Db};
use serde_json::Value;

pub struct App {
    pub db: Db,
    pub ports: Ports,
}

impl App {
    pub fn new(db: Db, ports: Ports) -> Self {
        App { db, ports }
    }

    pub fn now(&self) -> String {
        crate::foundation::iso(self.ports.clock.now())
    }

    pub fn actor(&self) -> Result<Actor> {
        self.ports.identity.current_actor()
    }

    pub fn create_account(&mut self, input: NewAccount) -> Result<store::CreateAccountOutcome> {
        let actor = self.actor()?;
        let now = self.now();
        store::create_account(&mut self.db, &actor, &now, input)
    }

    pub fn update_account(
        &mut self,
        id: &Id,
        patch: AccountPatch,
        expected: Option<i64>,
    ) -> Result<Account> {
        let actor = self.actor()?;
        let now = self.now();
        store::update_account(&mut self.db, &actor, &now, id, patch, expected)
    }

    pub fn create_opportunity(&mut self, input: NewOpportunity) -> Result<Opportunity> {
        let actor = self.actor()?;
        let now = self.now();
        store::create_opportunity(&mut self.db, &actor, &now, input)
    }

    pub fn transition_opportunity(
        &mut self,
        id: &Id,
        input: store::OpportunityTransition,
    ) -> Result<Opportunity> {
        let actor = self.actor()?;
        let now = self.now();
        store::transition_opportunity(&mut self.db, &actor, &now, id, input)
    }

    pub fn create_contract(&mut self, input: store::NewContract) -> Result<Contract> {
        let actor = self.actor()?;
        let now = self.now();
        store::create_contract(&mut self.db, &actor, &now, input)
    }

    /// BR-03：扫描到点任务并提醒（宿主定时调用）。
    pub fn run_due_reminders(&mut self) -> Result<crate::followup::ReminderRun> {
        let actor = self.actor()?;
        let now = self.now();
        let notifier = self.ports.notifier.clone();
        crate::followup::run_due_reminders(
            &mut self.db,
            &actor,
            &now,
            notifier.as_ref(),
            crate::followup::ReminderPolicy::default(),
        )
    }

    /// BR-04：扫描停滞商机并生成跟进任务（宿主定时调用）。
    pub fn mark_stale_opportunities(&mut self) -> Result<crate::followup::StaleRun> {
        let actor = self.actor()?;
        let now = self.now();
        crate::followup::mark_stale_opportunities(
            &mut self.db,
            &actor,
            &now,
            crate::followup::StaleThresholds::default(),
        )
    }

    pub fn push_sync(&mut self, changes: &[PushChange]) -> Result<Vec<PushResult>> {
        let actor = self.actor()?;
        let now = self.now();
        crate::sync::push(&mut self.db, &actor, &now, changes)
    }

    pub fn pull_sync(&self, since: i64, limit: i64) -> Result<crate::sync::PullPage> {
        let actor = self.actor()?;
        crate::sync::pull(&self.db, &actor, since, limit)
    }

    pub fn sync_status(&self) -> Result<Value> {
        let actor = self.actor()?;
        let now = self.now();
        crate::sync::sync_status(&self.db, &actor, &now)
    }

    pub fn metrics(&self, start: &str, end: &str) -> Result<Vec<crate::metrics::MetricResult>> {
        crate::metrics::compute_all(self.db.conn(), start, end)
    }
}
