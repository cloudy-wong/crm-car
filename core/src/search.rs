//! BR-11 关键词搜索：前缀 + 包含、字段权重 + 最近活动排序、前 50 条、500ms 降级。

use crate::foundation::{AppError, Id, Result};
use crate::models::*;
use crate::rules;
use crate::store::{map_account, team_path, ACCOUNT_COLS};
use rusqlite::Connection;
use std::time::Instant;

pub const SEARCH_LIMIT: usize = 50;
const CANDIDATE_CAP: i64 = 2000;
pub const DEGRADE_BUDGET_MS: u128 = 500;

#[derive(Clone, Debug)]
pub struct SearchOutcome {
    pub items: Vec<Account>,
    pub degraded: bool,
    pub took_ms: u128,
    pub hint: Option<String>,
}

struct Candidate {
    account: Account,
    score: i32,
    last_activity: String,
}

fn escape_like(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    for c in raw.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn contact_score(conn: &Connection, account_id: &Id, query: &str) -> i32 {
    let mut stmt =
        match conn.prepare("SELECT name FROM contact WHERE account_id=?1 AND deleted_at IS NULL") {
            Ok(s) => s,
            Err(_) => return 0,
        };
    let rows = match stmt.query_map([account_id.as_str()], |r| r.get::<_, String>(0)) {
        Ok(rows) => rows,
        Err(_) => return 0,
    };
    let mut best = 0;
    for row in rows.flatten() {
        let name = row.to_lowercase();
        if name.starts_with(query) {
            best = best.max(70);
        } else if name.contains(query) {
            best = best.max(35);
        }
    }
    best
}

fn run(
    conn: &Connection,
    actor: &Actor,
    query: &str,
    limit: usize,
    allow_contains: bool,
) -> Result<Vec<Candidate>> {
    let q = query.trim().to_lowercase();
    let escaped = escape_like(&q);
    let prefix = format!("{escaped}%");
    let contains = format!("%{escaped}%");
    let sql = format!(
        "SELECT {ACCOUNT_COLS}, \
         EXISTS(SELECT 1 FROM contact c WHERE c.account_id=account.id AND c.deleted_at IS NULL AND lower(c.name) LIKE ?1 ESCAPE '\\') AS contact_hit \
         FROM account WHERE deleted_at IS NULL AND ( \
           lower(name) LIKE ?1 ESCAPE '\\' OR lower(norm_name) LIKE ?1 ESCAPE '\\' \
           OR lower(coalesce(phone,'')) LIKE ?1 ESCAPE '\\' OR lower(coalesce(email,'')) LIKE ?1 ESCAPE '\\' \
           OR EXISTS(SELECT 1 FROM contact c WHERE c.account_id=account.id AND c.deleted_at IS NULL AND lower(c.name) LIKE ?1 ESCAPE '\\') \
           OR (?2=1 AND (lower(name) LIKE ?3 ESCAPE '\\' OR lower(norm_name) LIKE ?3 ESCAPE '\\' OR lower(coalesce(domain,'')) LIKE ?3 ESCAPE '\\' \
                OR lower(coalesce(phone,'')) LIKE ?3 ESCAPE '\\' OR lower(coalesce(email,'')) LIKE ?3 ESCAPE '\\' \
                OR EXISTS(SELECT 1 FROM contact c WHERE c.account_id=account.id AND c.deleted_at IS NULL AND lower(c.name) LIKE ?3 ESCAPE '\\')))) \
         ORDER BY COALESCE(last_activity_at, updated_at) DESC LIMIT ?4"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        rusqlite::params![prefix, allow_contains as i64, contains, CANDIDATE_CAP],
        |r| {
            let account = map_account(r)?;
            let contact_hit: i64 = r.get(34)?;
            Ok((account, contact_hit))
        },
    )?;
    let mut out: Vec<Candidate> = Vec::new();
    for row in rows {
        let (account, contact_hit) = row?;
        let path = team_path(conn, &account.team_id)?;
        if !rules::scope_allows(actor, &account.owner_id, &path) {
            continue;
        }
        let name = account.name.to_lowercase();
        let norm = account.norm_name.to_lowercase();
        let phone = account.phone.as_deref().unwrap_or("").to_lowercase();
        let email = account.email.as_deref().unwrap_or("").to_lowercase();
        let domain = account.domain.as_deref().unwrap_or("").to_lowercase();
        let mut score = 0;
        if name.starts_with(&q) {
            score += 100;
        } else if name.contains(&q) {
            score += 60;
        }
        if norm.starts_with(&q) {
            score += 50;
        }
        if phone.starts_with(&q) || email.starts_with(&q) {
            score += 40;
        }
        if domain.starts_with(&q) {
            score += 30;
        }
        if contact_hit != 0 {
            score += contact_score(conn, &account.id, &q);
        }
        if score == 0 {
            continue;
        }
        let last_activity = account
            .last_activity_at
            .clone()
            .unwrap_or_else(|| account.updated_at.clone());
        out.push(Candidate {
            account,
            score,
            last_activity,
        });
    }
    out.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| b.last_activity.cmp(&a.last_activity))
    });
    out.truncate(limit.min(SEARCH_LIMIT));
    Ok(out)
}

/// 关键词搜索：`budget_ms` 为 500ms 预算；测试可注入 0 强制降级。
pub fn search_accounts(
    conn: &Connection,
    actor: &Actor,
    query: &str,
    limit: usize,
    budget_ms: u128,
) -> Result<SearchOutcome> {
    let q = query.trim();
    if q.is_empty() {
        return Err(AppError::validation("搜索关键词至少 1 个字符"));
    }
    let allow_contains = q.chars().count() >= 2;
    let started = Instant::now();
    let mut items = run(conn, actor, q, limit, allow_contains)?;
    let mut took_ms = started.elapsed().as_millis();
    let mut degraded = false;
    if allow_contains && took_ms > budget_ms {
        // 降级：放弃包含匹配，只做前缀，避免全表扫描拖垮交互。
        items = run(conn, actor, q, limit, false)?;
        took_ms = started.elapsed().as_millis();
        degraded = true;
    }
    let hint = if items.is_empty() {
        Some("没有匹配结果，可按标签/自定义字段精确查询".to_string())
    } else {
        None
    };
    Ok(SearchOutcome {
        items: items.into_iter().map(|c| c.account).collect(),
        degraded,
        took_ms,
        hint,
    })
}
