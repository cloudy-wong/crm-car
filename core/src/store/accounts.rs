use super::*;
use crate::foundation::{format_date, parse_date, Id, Locale, Result};
use crate::models::*;
use crate::rules;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

pub const ACCOUNT_COLS: &str = "id, name, norm_name, short_name, domain, tax_no, industry, scale, province, city, phone, email, address, source, level, status, owner_id, team_id, parent_id, merged_into_id, internal_note, last_activity_at, next_follow_at, archived_at, loss_reason, churn_reason, depth, created_at, created_by, updated_at, updated_by, row_version, origin_device_id, deleted_at";

pub fn map_account(row: &rusqlite::Row<'_>) -> rusqlite::Result<Account> {
    Ok(Account {
        id: id_from_str(&row.get::<_, String>(0)?).map_err(to_sql_err)?,
        name: row.get(1)?,
        norm_name: row.get(2)?,
        short_name: row.get(3)?,
        domain: row.get(4)?,
        tax_no: row.get(5)?,
        industry: Industry::parse(&row.get::<_, String>(6)?).map_err(to_sql_err)?,
        scale: row.get::<_, Option<String>>(7)?.map(|s| Scale::parse(&s)).transpose().map_err(to_sql_err)?,
        province: row.get(8)?,
        city: row.get(9)?,
        phone: row.get(10)?,
        email: row.get(11)?,
        address: row.get(12)?,
        source: AccountSource::parse(&row.get::<_, String>(13)?).map_err(to_sql_err)?,
        level: Level::parse(&row.get::<_, String>(14)?).map_err(to_sql_err)?,
        status: AccountStatus::parse(&row.get::<_, String>(15)?).map_err(to_sql_err)?,
        owner_id: id_from_str(&row.get::<_, String>(16)?).map_err(to_sql_err)?,
        team_id: id_from_str(&row.get::<_, String>(17)?).map_err(to_sql_err)?,
        parent_id: opt_id(row.get(18)?).map_err(to_sql_err)?,
        merged_into_id: opt_id(row.get(19)?).map_err(to_sql_err)?,
        internal_note: row.get(20)?,
        last_activity_at: row.get(21)?,
        next_follow_at: row.get(22)?,
        archived_at: row.get(23)?,
        loss_reason: row.get(24)?,
        churn_reason: row.get(25)?,
        depth: row.get(26)?,
        created_at: row.get(27)?,
        created_by: row.get(28)?,
        updated_at: row.get(29)?,
        updated_by: row.get(30)?,
        row_version: row.get(31)?,
        origin_device_id: row.get(32)?,
        deleted_at: row.get(33)?,
    })
}

pub fn get_account(conn: &Connection, id: &Id) -> Result<Account> {
    let sql = format!("SELECT {ACCOUNT_COLS} FROM account WHERE id=?1 AND deleted_at IS NULL");
    conn.query_row(&sql, [id.as_str()], map_account).optional()?.ok_or_else(|| AppError::not_found(format!("客户不存在：{id}")))
}

pub fn list_accounts(conn: &Connection, actor: &Actor, limit: i64, offset: i64) -> Result<Vec<Account>> {
    let sql = format!("SELECT {ACCOUNT_COLS} FROM account WHERE deleted_at IS NULL ORDER BY updated_at DESC LIMIT ?1 OFFSET ?2");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![limit, offset], map_account)?;
    let mut out = Vec::new();
    for row in rows {
        let account = row?;
        let path = team_path(conn, &account.team_id)?;
        if rules::scope_allows(actor, &account.owner_id, &path) {
            out.push(account);
        }
    }
    Ok(out)
}

#[derive(Debug)]
pub enum CreateAccountOutcome {
    Created(Account),
    Duplicates(Vec<DuplicateCandidate>),
}

pub fn dedupe_candidates(conn: &Connection, input: &rules::DedupeInput, exclude: Option<&Id>) -> Result<Vec<DuplicateCandidate>> {
    let sql = "SELECT id, name, norm_name, domain, tax_no, phone, owner_id FROM account WHERE deleted_at IS NULL AND status<>'merged'";
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, String>(6)?,
        ))
    })?;
    let mut candidates = Vec::new();
    for row in rows {
        let (id, name, norm, domain, tax, phone, owner) = row?;
        if let Some(ex) = exclude {
            if ex.as_str() == id {
                continue;
            }
        }
        let hits = rules::dedupe_hit_keys(input, &name, &norm, domain.as_deref(), tax.as_deref(), phone.as_deref());
        if !hits.is_empty() {
            candidates.push(DuplicateCandidate {
                account_id: id_from_str(&id)?,
                name,
                owner_id: id_from_str(&owner)?,
                score: hits.len() as i32,
                hit_keys: hits,
            });
        }
    }
    candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.name.cmp(&b.name)));
    candidates.truncate(10);
    Ok(candidates)
}

pub fn can_assign_owner(conn: &Connection, actor: &Actor, target: &Id) -> Result<()> {
    if target == &actor.user_id {
        return Ok(());
    }
    let target_user = load_user(conn, target)?;
    match actor.role {
        RoleCode::Admin | RoleCode::Director => Ok(()),
        RoleCode::Manager => {
            if target_user.team_path.starts_with(&actor.team_path) {
                Ok(())
            } else {
                Err(AppError::denied("manager 只能把记录分给本团队树内的用户"))
            }
        }
        _ => Err(AppError::denied("仅本人或管理者可指定 owner")),
    }
}

fn owner_team(conn: &Connection, owner: &Id) -> Result<Id> {
    conn.query_row("SELECT team_id FROM user WHERE id=?1 AND deleted_at IS NULL", [owner.as_str()], |r| r.get::<_, String>(0))
        .optional()?
        .ok_or_else(|| AppError::validation("owner 用户不存在"))?
        .parse::<String>()
        .map_err(|_| AppError::validation("owner 数据损坏"))
        .and_then(|s| Id::from_str_checked(&s))
}

fn ancestor_chain(conn: &Connection, parent: &Id) -> Result<Vec<String>> {
    let mut chain = Vec::new();
    let mut cursor = Some(parent.clone());
    let mut guard = 0;
    while let Some(id) = cursor {
        guard += 1;
        if guard > 64 {
            return Err(AppError::internal("客户层级异常：疑似环"));
        }
        chain.push(id.as_str().to_string());
        let next: Option<String> = conn.query_row("SELECT parent_id FROM account WHERE id=?1", [id.as_str()], |r| r.get::<_, Option<String>>(0))?;
        cursor = next.and_then(|s| Id::from_str_checked(&s).ok());
    }
    Ok(chain)
}

fn parent_depth(conn: &Connection, parent: &Id) -> Result<i32> {
    let depth: Option<i32> = conn.query_row("SELECT depth FROM account WHERE id=?1 AND deleted_at IS NULL", [parent.as_str()], |r| r.get::<_, i32>(0)).optional()?;
    depth.ok_or_else(|| AppError::validation("父级客户不存在或已删除"))
}

pub fn create_account(db: &mut Db, actor: &Actor, now: &str, input: NewAccount) -> Result<CreateAccountOutcome> {
    rules::validate_account_fields(&input.name, input.tax_no.as_deref())?;
    crate::foundation::ensure_no_absolute_path(&input.name)?;
    let owner = input.owner_id.clone().unwrap_or_else(|| actor.user_id.clone());
    ensure_active_owner(db.conn(), &owner)?;
    can_assign_owner(db.conn(), actor, &owner)?;
    let team = owner_team(db.conn(), &owner)?;

    let mut depth = 1;
    if let Some(parent) = &input.parent_id {
        let pd = parent_depth(db.conn(), parent)?;
        depth = rules::validate_parent_depth(pd)?;
        let chain = ancestor_chain(db.conn(), parent)?;
        let new_id_placeholder = Id::new();
        rules::ensure_no_cycle(&new_id_placeholder, &chain)?;
    }

    let dedupe = rules::dedupe_input(&input.name, input.domain.as_deref(), input.tax_no.as_deref(), input.phone.as_deref());
    let candidates = dedupe_candidates(db.conn(), &dedupe, None)?;
    let override_reason = input.override_reason.clone().unwrap_or_default();
    if !candidates.is_empty() {
        if override_reason.trim().is_empty() {
            return Ok(CreateAccountOutcome::Duplicates(candidates));
        }
        if !actor.is_admin() {
            return Err(AppError::denied("仅 admin 可强制新建 override，且必须填写 reason"));
        }
    }

    let id = Id::new();
    let team_id = team.clone();
    let created = write(
        db,
        WriteCtx::new(actor, "M1", AuditAction::Create, "account", id.as_str())
            .at(now)
            .reason(if override_reason.is_empty() { None } else { Some(override_reason.clone()) })
            .changes(changes_json(vec![
                ("status", Value::Null, json!("lead")),
                ("name", Value::Null, json!(input.name.as_str())),
                ("owner_id", Value::Null, json!(owner.as_str())),
            ])),
        'C',
        None,
        |tx| {
            insert_account_row(tx, &id, &input, actor, now, &owner, &team_id, depth)?;
            let payload = row_to_json(tx, "account", id.as_str())?.unwrap_or(json!({}));
            append_change(tx, "account", id.as_str(), ChangeOp::Upsert, 1, &payload, None, &actor.device_id, now)?;
            Ok(())
        },
    )?;
    let _ = created;
    Ok(CreateAccountOutcome::Created(get_account(db.conn(), &id)?))
}

#[allow(clippy::too_many_arguments)]
pub fn insert_account_row(conn: &Connection, id: &Id, input: &NewAccount, actor: &Actor, now: &str, owner: &Id, team: &Id, depth: i32) -> Result<()> {
    let norm = rules::normalize_name(&input.name);
    let domain = input.domain.as_deref().map(rules::normalize_domain).filter(|s| !s.is_empty());
    let tax = input.tax_no.as_deref().map(rules::normalize_tax_no).filter(|s| !s.is_empty());
    conn.execute(
        "INSERT INTO account (id, name, norm_name, short_name, domain, tax_no, industry, scale, province, city, phone, email, address, source, level, status, owner_id, team_id, parent_id, merged_into_id, internal_note, depth, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,'lead',?16,?17,?18,NULL,?19,?20,?21,?22,?21,?22,1,?23)",
        params![
            id.as_str(),
            input.name.trim(),
            norm,
            input.short_name,
            domain,
            tax,
            input.industry.unwrap_or(Industry::Other).as_str(),
            input.scale.map(|s| s.as_str()),
            input.province,
            input.city,
            input.phone.as_deref().map(|s| s.trim()),
            input.email.as_deref().map(|s| s.trim()),
            input.address,
            input.source.unwrap_or(AccountSource::SelfBuilt).as_str(),
            input.level.unwrap_or(Level::C).as_str(),
            owner.as_str(),
            team.as_str(),
            input.parent_id.as_ref().map(|p| p.as_str()),
            input.internal_note,
            depth,
            now,
            actor.user_id.as_str(),
            actor.device_id,
        ],
    )?;
    Ok(())
}

pub fn update_account(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    id: &Id,
    patch: AccountPatch,
    expected_version: Option<i64>,
) -> Result<Account> {
    let current = get_account(db.conn(), id)?;
    let path = team_path(db.conn(), &current.team_id)?;
    let mut changes: Vec<(&str, Value, Value)> = Vec::new();
    let mut ignored: Vec<String> = Vec::new();

    let mut next = current.clone();
    if let Some(v) = &patch.name {
        rules::validate_account_fields(v, None)?;
        if v != &next.name {
            changes.push(("name", json!(next.name), json!(v)));
            next.name = v.clone();
            next.norm_name = rules::normalize_name(v);
        }
    }
    if let Some(v) = &patch.short_name {
        changes.push(("short_name", json!(next.short_name), json!(v)));
        next.short_name = Some(v.clone());
    }
    if let Some(v) = &patch.domain {
        let norm = rules::normalize_domain(v);
        changes.push(("domain", json!(next.domain), json!(norm)));
        next.domain = if norm.is_empty() { None } else { Some(norm) };
    }
    if let Some(v) = &patch.tax_no {
        rules::validate_account_fields(&next.name, Some(v))?;
        changes.push(("tax_no", json!(next.tax_no), json!(v)));
        next.tax_no = Some(rules::normalize_tax_no(v));
    }
    if let Some(v) = &patch.industry {
        changes.push(("industry", json!(next.industry.as_str()), json!(v.as_str())));
        next.industry = *v;
    }
    if let Some(v) = patch.scale {
        changes.push(("scale", json!(next.scale.map(|s| s.as_str())), json!(v.as_str())));
        next.scale = Some(v);
    }
    if let Some(v) = &patch.phone {
        changes.push(("phone", json!(next.phone), json!(v)));
        next.phone = Some(v.clone());
    }
    if let Some(v) = &patch.email {
        changes.push(("email", json!(next.email), json!(v)));
        next.email = Some(v.clone());
    }
    if let Some(v) = &patch.address {
        changes.push(("address", json!(next.address), json!(v)));
        next.address = Some(v.clone());
    }
    if let Some(v) = patch.level {
        changes.push(("level", json!(next.level.as_str()), json!(v.as_str())));
        next.level = v;
    }
    if let Some(v) = &patch.internal_note {
        if rules::can_view_field(actor, rules::Field::AccountInternalNote) {
            changes.push(("internal_note", json!(next.internal_note), json!(v)));
            next.internal_note = Some(v.clone());
        } else {
            ignored.push("internal_note".to_string());
        }
    }
    if let Some(parent) = &patch.parent_id {
        if Some(parent) != current.parent_id.as_ref() {
            let pd = parent_depth(db.conn(), parent)?;
            let depth = rules::validate_parent_depth(pd)?;
            let chain = ancestor_chain(db.conn(), parent)?;
            rules::ensure_no_cycle(id, &chain)?;
            changes.push(("parent_id", json!(next.parent_id), json!(parent)));
            next.parent_id = Some(parent.clone());
            next.depth = depth;
        }
    }
    if let Some(to) = patch.status {
        if to != next.status {
            let guard = account_guard(db.conn(), &next, &patch)?;
            rules::validate_account_transition(next.status, to, &guard)?;
            changes.push(("status", json!(next.status.as_str()), json!(to.as_str())));
            next.status = to;
            if to == AccountStatus::Churned {
                let reason = patch.churn_reason.clone().or(patch.loss_reason.clone()).or(patch.reason.clone()).unwrap_or_default();
                changes.push(("churn_reason", json!(next.churn_reason), json!(reason)));
                next.churn_reason = Some(reason);
                next.loss_reason = patch.loss_reason.clone().or(next.loss_reason);
            }
        }
    }
    if let Some(v) = &patch.loss_reason {
        if next.loss_reason.as_deref() != Some(v.as_str()) {
            changes.push(("loss_reason", json!(next.loss_reason), json!(v)));
            next.loss_reason = Some(v.clone());
        }
    }
    if let Some(v) = &patch.churn_reason {
        if next.churn_reason.as_deref() != Some(v.as_str()) {
            changes.push(("churn_reason", json!(next.churn_reason), json!(v)));
            next.churn_reason = Some(v.clone());
        }
    }

    if changes.is_empty() && ignored.is_empty() {
        return Ok(current);
    }

    let ctx = WriteCtx::new(actor, "M1", AuditAction::Update, "account", id.as_str())
        .at(now)
        .changes(changes_json(changes.clone()));
    let record = ScopeRecord { owner_id: &current.owner_id, team_path: &path };
    let scoped = write(db, ctx, 'U', Some(record), |tx| {
        if let Some(expected) = expected_version {
            let rows = tx.execute(
                "UPDATE account SET name=?2, norm_name=?3, short_name=?4, domain=?5, tax_no=?6, industry=?7, scale=?8, province=?9, city=?10, phone=?11, email=?12, address=?13, level=?14, parent_id=?15, internal_note=?16, status=?17, loss_reason=?18, churn_reason=?19, depth=?20, updated_at=?21, updated_by=?22, row_version=row_version+1 WHERE id=?1 AND row_version=?23 AND deleted_at IS NULL",
                params![
                    id.as_str(), next.name, next.norm_name, next.short_name, next.domain, next.tax_no, next.industry.as_str(),
                    next.scale.map(|s| s.as_str()), next.province, next.city, next.phone, next.email, next.address,
                    next.level.as_str(), next.parent_id.as_ref().map(|p| p.as_str()), next.internal_note, next.status.as_str(),
                    next.loss_reason, next.churn_reason, next.depth, now, actor.user_id.as_str(), expected
                ],
            )?;
            if rows == 0 {
                return Err(AppError::conflict("row_version 不一致，乐观锁拒绝提交").with_details(json!({"server_row_version": current.row_version, "expected": expected})));
            }
        } else {
            tx.execute(
                "UPDATE account SET name=?2, norm_name=?3, short_name=?4, domain=?5, tax_no=?6, industry=?7, scale=?8, province=?9, city=?10, phone=?11, email=?12, address=?13, level=?14, parent_id=?15, internal_note=?16, status=?17, loss_reason=?18, churn_reason=?19, depth=?20, updated_at=?21, updated_by=?22, row_version=row_version+1 WHERE id=?1 AND deleted_at IS NULL",
                params![
                    id.as_str(), next.name, next.norm_name, next.short_name, next.domain, next.tax_no, next.industry.as_str(),
                    next.scale.map(|s| s.as_str()), next.province, next.city, next.phone, next.email, next.address,
                    next.level.as_str(), next.parent_id.as_ref().map(|p| p.as_str()), next.internal_note, next.status.as_str(),
                    next.loss_reason, next.churn_reason, next.depth, now, actor.user_id.as_str()
                ],
            )?;
        }
        let payload = row_to_json(tx, "account", id.as_str())?.unwrap_or(json!({}));
        let rv = payload.get("row_version").and_then(|v| v.as_i64()).unwrap_or(2);
        append_change(tx, "account", id.as_str(), ChangeOp::Upsert, rv, &payload, None, &actor.device_id, now)?;
        Ok(())
    });
    scoped?;
    if !ignored.is_empty() {
        let denied = WriteCtx::new(actor, "M1", AuditAction::Update, "account", id.as_str())
            .at(now)
            .reason(Some(format!("不可见字段被忽略：{}", ignored.join(","))))
            .changes(changes_json(ignored.iter().map(|f| (f.as_str(), json!(null), json!("ignored"))).collect()));
        audit_denied(db.conn_mut(), &denied, "字段不可见，写操作静默忽略");
    }
    get_account(db.conn(), id)
}

pub fn account_guard(conn: &Connection, account: &Account, patch: &AccountPatch) -> Result<rules::AccountGuard> {
    let has_contract = get_i64(
        conn,
        "SELECT COUNT(*) FROM contract WHERE account_id=?1 AND status IN ('effective','performing','completed') AND deleted_at IS NULL",
        &[&account.id.as_str()],
    )? > 0;
    let has_open = get_i64(conn, "SELECT COUNT(*) FROM opportunity WHERE account_id=?1 AND stage NOT IN ('W','L') AND deleted_at IS NULL", &[&account.id.as_str()])? > 0;
    let revive = get_i64(
        conn,
        "SELECT COUNT(*) FROM task WHERE related_type='account' AND related_id=?1 AND status='open' AND title LIKE '%复活确认%' AND deleted_at IS NULL",
        &[&account.id.as_str()],
    )? > 0;
    Ok(rules::AccountGuard {
        has_effective_contract: has_contract,
        has_open_opportunity: has_open,
        loss_reason: patch.loss_reason.clone().or_else(|| account.loss_reason.clone()),
        churn_reason: patch.churn_reason.clone().or_else(|| account.churn_reason.clone()),
        reason: patch.reason.clone(),
        has_revive_task: revive,
    })
}

pub fn transition_account(db: &mut Db, actor: &Actor, now: &str, id: &Id, to: AccountStatus, reason: Option<String>) -> Result<Account> {
    let patch = AccountPatch {
        status: Some(to),
        reason: reason.clone(),
        churn_reason: reason.clone(),
        loss_reason: reason,
        ..Default::default()
    };
    update_account(db, actor, now, id, patch, None)
}

pub fn delete_account(db: &mut Db, actor: &Actor, now: &str, id: &Id) -> Result<()> {
    let account = get_account(db.conn(), id)?;
    let open = get_i64(
        db.conn(),
        "SELECT COUNT(*) FROM opportunity WHERE account_id=?1 AND stage NOT IN ('W','L') AND deleted_at IS NULL",
        [id.as_str()],
    )?;
    if open > 0 {
        return Err(AppError::validation(format!("客户存在 {open} 个未终结商机，禁止删除")));
    }
    let path = team_path(db.conn(), &account.team_id)?;
    let ctx = WriteCtx::new(actor, "M1", AuditAction::Delete, "account", id.as_str())
        .at(now)
        .changes(changes_json(vec![("deleted_at", json!(null), json!(now))]));
    let record = ScopeRecord { owner_id: &account.owner_id, team_path: &path };
    write(db, ctx, 'D', Some(record), |tx| {
        tx.execute(
            "UPDATE account SET deleted_at=?2, updated_at=?2, updated_by=?3, row_version=row_version+1 WHERE id=?1 AND deleted_at IS NULL",
            params![id.as_str(), now, actor.user_id.as_str()],
        )?;
        tx.execute("UPDATE contact SET deleted_at=?2, updated_at=?2, updated_by=?3, row_version=row_version+1 WHERE account_id=?1 AND deleted_at IS NULL", params![id.as_str(), now, actor.user_id.as_str()])?;
        let rv = get_i64(tx, "SELECT row_version FROM account WHERE id=?1", &[&id.as_str()])?;
        append_change(tx, "account", id.as_str(), ChangeOp::Delete, rv, &json!({}), Some(now), &actor.device_id, now)?;
        Ok(())
    })
}

pub fn transfer_account(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    account_id: &Id,
    target_user: &Id,
    transfer_opportunities: bool,
) -> Result<Account> {
    let account = get_account(db.conn(), account_id)?;
    let target = load_user(db.conn(), target_user)?;
    rules::validate_transfer(actor, target.status == UserStatus::Active, &target.team_path)?;
    let path = team_path(db.conn(), &account.team_id)?;
    let ctx = WriteCtx::new(actor, "M1", AuditAction::Update, "account", account_id.as_str())
        .at(now)
        .changes(changes_json(vec![
            ("owner_id", json!(account.owner_id.as_str()), json!(target.id.as_str())),
            ("team_id", json!(account.team_id.as_str()), json!(target.team_id.as_str())),
        ]));
    let record = ScopeRecord { owner_id: &account.owner_id, team_path: &path };
    write(db, ctx, 'U', Some(record), |tx| {
        tx.execute(
            "UPDATE account SET owner_id=?2, team_id=?3, updated_at=?4, updated_by=?5, row_version=row_version+1 WHERE id=?1",
            params![account_id.as_str(), target.id.as_str(), target.team_id.as_str(), now, actor.user_id.as_str()],
        )?;
        if transfer_opportunities {
            tx.execute(
                "UPDATE opportunity SET owner_id=?2, team_id=?3, updated_at=?4, updated_by=?5, row_version=row_version+1 WHERE account_id=?1 AND deleted_at IS NULL",
                params![account_id.as_str(), target.id.as_str(), target.team_id.as_str(), now, actor.user_id.as_str()],
            )?;
        }
        let payload = row_to_json(tx, "account", account_id.as_str())?.unwrap_or(json!({}));
        let rv = payload.get("row_version").and_then(|v| v.as_i64()).unwrap_or(1);
        append_change(tx, "account", account_id.as_str(), ChangeOp::Upsert, rv, &payload, None, &actor.device_id, now)?;
        Ok(())
    })?;
    get_account(db.conn(), account_id)
}

pub fn merge_accounts(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    target_id: &Id,
    source_ids: &[Id],
    field_decision: Option<Value>,
) -> Result<MergeOutcome> {
    if source_ids.is_empty() {
        return Err(AppError::validation("至少指定 1 个源客户"));
    }
    let target = get_account(db.conn(), target_id)?;
    if target.status == AccountStatus::Merged {
        return Err(AppError::validation("目标客户不能是 merged 状态"));
    }
    let target_path = team_path(db.conn(), &target.team_id)?;
    let mut sources = Vec::new();
    for sid in source_ids {
        let s = get_account(db.conn(), sid)?;
        if s.status == AccountStatus::Merged {
            return Err(AppError::validation(format!("源客户 {sid} 已合并，不能再次作为源")));
        }
        sources.push(s);
    }
    let merge_id = Id::new();
    let undo_deadline = add_days(now, 7)?;
    let decision = field_decision.unwrap_or_else(|| json!([]));
    let ctx = WriteCtx::new(actor, "M1", AuditAction::Merge, "account", target_id.as_str())
        .at(now)
        .changes(changes_json(vec![("status", json!("active"), json!("merged"))]))
        .reason(Some(format!("merge {}", merge_id.as_str())));
    let record = ScopeRecord { owner_id: &target.owner_id, team_path: &target_path };
    let outcome = write(db, ctx, 'U', Some(record), |tx| {
        let mut repointed: serde_json::Map<String, Value> = serde_json::Map::new();
        for source in &sources {
            let pairs: [(&str, &str); 7] = [
                ("contact", "account_id"),
                ("opportunity", "account_id"),
                ("contract", "account_id"),
                ("activity", "account_id"),
                ("attachment", "entity_id"),
                ("custom_field_value", "entity_id"),
                ("tag_link", "entity_id"),
            ];
            for (table, col) in pairs {
                let ids: Vec<String> = {
                    let mut stmt = tx.prepare(&format!("SELECT id FROM {table} WHERE {col}=?1 AND deleted_at IS NULL"))?;
                    let rows = stmt.query_map([source.id.as_str()], |r| r.get::<_, String>(0))?;
                    rows.collect::<std::result::Result<Vec<_>, _>>()?
                };
                if ids.is_empty() {
                    continue;
                }
                tx.execute(&format!("UPDATE {table} SET {col}=?2, updated_at=?3, updated_by=?4, row_version=row_version+1 WHERE {col}=?1 AND deleted_at IS NULL"), params![source.id.as_str(), target.id.as_str(), now, actor.user_id.as_str()])?;
                repointed.entry(table.to_string()).or_insert_with(|| json!([])).as_array_mut().map(|a| {
                    for id in ids {
                        a.push(json!({"id": id, "from": source.id.as_str()}));
                    }
                });
            }
            // 源商机 owner 保留 + 归属确认任务
            let open_opps: Vec<String> = {
                let mut stmt = tx.prepare("SELECT id FROM opportunity WHERE account_id=?1 AND stage NOT IN ('W','L') AND deleted_at IS NULL")?;
                let rows = stmt.query_map([target.id.as_str()], |r| r.get::<_, String>(0))?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            };
            for opp in open_opps {
                let task_id = Id::new();
                tx.execute(
                    "INSERT INTO task (id,title,type,due_at,remind_at,status,urgency,owner_id,related_type,related_id,rule_key,source,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
                     VALUES (?1,?2,'内部',?3,NULL,'open','normal',?4,'opportunity',?5,?6,'规则生成',?3,?7,?3,?7,1,?8)",
                    params![task_id.as_str(), format!("归属确认：商机 {opp} 原 owner 保留"), add_days(now, 3)?, target.owner_id.as_str(), opp, format!("merge-owner:{opp}"), actor.user_id.as_str(), actor.device_id],
                )?;
            }
            tx.execute(
                "UPDATE account SET status='merged', merged_into_id=?2, updated_at=?3, updated_by=?4, row_version=row_version+1 WHERE id=?1",
                params![source.id.as_str(), target.id.as_str(), now, actor.user_id.as_str()],
            )?;
            let payload = row_to_json(tx, "account", source.id.as_str())?.unwrap_or(json!({}));
            let rv = payload.get("row_version").and_then(|v| v.as_i64()).unwrap_or(1);
            append_change(tx, "account", source.id.as_str(), ChangeOp::Upsert, rv, &payload, None, &actor.device_id, now)?;
        }
        tx.execute(
            "INSERT INTO merge_log (id, entity_type, target_id, source_ids, field_decision, merged_by, merged_at, undo_deadline)
             VALUES (?1,'account',?2,?3,?4,?5,?6,?7)",
            params![
                merge_id.as_str(),
                target_id.as_str(),
                serde_json::to_string(&source_ids.iter().map(|s| s.as_str()).collect::<Vec<_>>())?,
                serde_json::to_string(&json!({"fields": decision, "repointed": repointed}))?,
                actor.user_id.as_str(),
                now,
                undo_deadline
            ],
        )?;
        Ok(MergeOutcome { merge_id: merge_id.clone(), target_id: target_id.clone(), source_ids: source_ids.to_vec(), undo_deadline: undo_deadline.clone() })
    })?;
    Ok(outcome)
}

pub fn undo_merge(db: &mut Db, actor: &Actor, now: &str, merge_id: &Id) -> Result<()> {
    let (target, sources_json, decision_json, deadline): (String, String, String, String) = db
        .conn()
        .query_row(
            "SELECT target_id, source_ids, field_decision, undo_deadline FROM merge_log WHERE id=?1",
            [merge_id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("合并记录不存在"))?;
    let undone: Option<String> = db
        .conn()
        .query_row("SELECT id FROM merge_log WHERE json_extract(field_decision, '$.undo_of')=?1", [merge_id.as_str()], |r| r.get(0))
        .optional()?;
    if undone.is_some() {
        return Err(AppError::validation("该合并已撤销"));
    }
    rules::merge_undo_allowed(now, &deadline)?;
    let target_id = Id::from_str_checked(&target)?;
    let target_account = get_account(db.conn(), &target_id)?;
    let target_path = team_path(db.conn(), &target_account.team_id)?;
    let record = ScopeRecord { owner_id: &target_account.owner_id, team_path: &target_path };
    let ctx = WriteCtx::new(actor, "M1", AuditAction::MergeUndo, "account", target_id.as_str()).at(now);
    write(db, ctx, 'U', Some(record), |tx| {
        let sources: Vec<String> = serde_json::from_str(&sources_json)?;
        let decision: Value = serde_json::from_str(&decision_json)?;
        if let Some(repointed) = decision.get("repointed").and_then(|v| v.as_object()) {
            for (table, entries) in repointed {
                if let Some(arr) = entries.as_array() {
                    for entry in arr {
                        let id = entry.get("id").and_then(|v| v.as_str()).unwrap_or("");
                        let from = entry.get("from").and_then(|v| v.as_str()).unwrap_or("");
                        if id.is_empty() || from.is_empty() {
                            continue;
                        }
                        let col = if table == "attachment" || table == "custom_field_value" || table == "tag_link" {
                            "entity_id"
                        } else {
                            "account_id"
                        };
                        if ["contact", "opportunity", "contract", "activity", "attachment", "custom_field_value", "tag_link"].contains(&table.as_str()) {
                            tx.execute(&format!("UPDATE {table} SET {col}=?2, updated_at=?3, updated_by=?4, row_version=row_version+1 WHERE id=?1"), params![id, from, now, actor.user_id.as_str()])?;
                        }
                    }
                }
            }
        }
        for source in sources {
            tx.execute("UPDATE account SET status='active', merged_into_id=NULL, updated_at=?2, updated_by=?3, row_version=row_version+1 WHERE id=?1", params![source, now, actor.user_id.as_str()])?;
        }
        let undo_id = Id::new();
        tx.execute(
            "INSERT INTO merge_log (id, entity_type, target_id, source_ids, field_decision, merged_by, merged_at, undo_deadline) VALUES (?1,'account',?2,?3,?4,?5,?6,?6)",
            params![undo_id.as_str(), target_id.as_str(), sources_json, serde_json::to_string(&json!({"undo_of": merge_id.as_str()}))?, actor.user_id.as_str(), now],
        )?;
        Ok(())
    })
}

pub fn add_days(now: &str, days: i64) -> Result<String> {
    let dt = crate::foundation::parse_iso(now)?;
    Ok(crate::foundation::iso(dt + chrono::Duration::days(days)))
}

/// BR-05：合同 effective 后自动把 active 客户置 customer；churned 生成复活确认任务。
pub fn auto_promote_account_on_contract(db: &mut Db, actor: &Actor, now: &str, account_id: &Id) -> Result<()> {
    let account = get_account(db.conn(), account_id)?;
    if account.status == AccountStatus::Active {
        let patch = AccountPatch { status: Some(AccountStatus::Customer), ..Default::default() };
        update_account(db, actor, now, account_id, patch, None)?;
    } else if account.status == AccountStatus::Churned {
        let task_id = Id::new();
        db.conn().execute(
            "INSERT INTO task (id,title,type,due_at,remind_at,status,urgency,owner_id,related_type,related_id,rule_key,source,created_at,created_by,updated_at,updated_by,row_version,origin_device_id)
             VALUES (?1,'客户复活确认','内部',?2,NULL,'open','high',?3,'account',?4,?5,'规则生成',?2,?6,?2,?6,1,?7)",
            params![task_id.as_str(), add_days(now, 3)?, account.owner_id.as_str(), account_id.as_str(), format!("revive:{account_id}"), actor.user_id.as_str(), actor.device_id],
        )?;
    }
    Ok(())
}

/// 12 个月无活动的 dormant/churned 自动归档。
pub fn archive_stale_accounts(db: &mut Db, actor: &Actor, now: &str) -> Result<usize> {
    let cutoff = add_days(now, -365)?;
    let ids: Vec<String> = {
        let mut stmt = db.conn().prepare(
            "SELECT id FROM account WHERE deleted_at IS NULL AND archived_at IS NULL AND status IN ('dormant','churned') AND COALESCE(last_activity_at, created_at) < ?1",
        )?;
        let rows = stmt.query_map([cutoff.as_str()], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    for id in &ids {
        let account = get_account(db.conn(), &Id::from_str_checked(id)?)?;
        let path = team_path(db.conn(), &account.team_id)?;
        let ctx = WriteCtx::new(actor, "M1", AuditAction::Update, "account", id.as_str())
            .at(now)
            .changes(changes_json(vec![("archived_at", json!(null), json!(now))]));
        write(db, ctx, 'U', Some(ScopeRecord { owner_id: &account.owner_id, team_path: &path }), |tx| {
            tx.execute("UPDATE account SET archived_at=?2, updated_at=?2, updated_by=?3, row_version=row_version+1 WHERE id=?1", params![id, now, actor.user_id.as_str()])?;
            Ok(())
        })?;
    }
    Ok(ids.len())
}
