//! S9.A1 用户/团队管理域（server 与桌面共用）。
//!
//! 边界：本模块是管理域唯一允许写 `user/team/session/device` 等表的位置；
//! 所有写操作在单个事务内完成，并同事务写 E19 审计与 M11 `cache_epoch`（`identity:*`）。
//! 响应投影固定白名单，绝不返回 `password_hash/failed_attempts/locked_until/access_hash/refresh_hash/token_hash`。

use crate::foundation::{canonical_json, parse_iso, AppError, ErrorCode, Id, Locale, Result};
use crate::models::*;
use argon2::password_hash::{rand_core::OsRng, PasswordHasher, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use rand::seq::SliceRandom;
use rand::Rng;
use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};

use super::{append_change, audit_denied, cache_epoch, get_i64, insert_audit, Db, WriteCtx};

// ---------------------------------------------------------------------------
// 通用错误/投影助手
// ---------------------------------------------------------------------------

fn reason_err(code: ErrorCode, message: impl Into<String>, reason: &str) -> AppError {
    let mut err = AppError::new(code, message);
    err.details = Some(json!({ "reason": reason }));
    err
}

fn with_details(mut err: AppError, details: Value) -> AppError {
    err.details = Some(details);
    err
}

fn user_not_found(id: &Id) -> AppError {
    reason_err(
        ErrorCode::NotFound,
        format!("用户不存在：{id}"),
        "E_USER_NOT_FOUND",
    )
}

fn session_not_found(id: &str) -> AppError {
    reason_err(
        ErrorCode::NotFound,
        format!("会话不存在或不属于该用户：{id}"),
        "E_SESSION_NOT_FOUND",
    )
}

fn device_not_found(id: &str) -> AppError {
    reason_err(
        ErrorCode::NotFound,
        format!("设备不存在或不属于该用户：{id}"),
        "E_DEVICE_NOT_FOUND",
    )
}

fn team_not_found(id: &Id) -> AppError {
    reason_err(
        ErrorCode::NotFound,
        format!("团队不存在：{id}"),
        "E_TEAM_NOT_FOUND",
    )
}

// ---------------------------------------------------------------------------
// 临时密码 + Argon2id(m=64MB,t=3,p=4)
// ---------------------------------------------------------------------------

fn temp_password() -> String {
    const UPPER: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    const LOWER: &[u8] = b"abcdefghijkmnopqrstuvwxyz";
    const DIGIT: &[u8] = b"23456789";
    const ALL: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut rng = rand::thread_rng();
    let mut chars = vec![
        UPPER[rng.gen_range(0..UPPER.len())],
        LOWER[rng.gen_range(0..LOWER.len())],
        DIGIT[rng.gen_range(0..DIGIT.len())],
    ];
    while chars.len() < 16 {
        chars.push(ALL[rng.gen_range(0..ALL.len())]);
    }
    chars.shuffle(&mut rng);
    String::from_utf8(chars).expect("temp password is ascii")
}

fn hash_password(password: &str) -> Result<String> {
    let params = Params::new(64 * 1024, 3, 4, Some(32))
        .map_err(|e| AppError::internal(format!("argon2 参数错误：{e}")))?;
    let salt = SaltString::generate(&mut OsRng);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::internal(format!("口令哈希失败：{e}")))
}

fn bump_key(tx: &Transaction<'_>, key: &str, now: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO cache_epoch(key, epoch, updated_at) VALUES (?1, 1, ?2)
         ON CONFLICT(key) DO UPDATE SET epoch = epoch + 1, updated_at = excluded.updated_at",
        params![key, now],
    )?;
    Ok(())
}

fn bump_identity(tx: &Transaction<'_>, user_id: &Id, now: &str) -> Result<()> {
    bump_key(tx, &format!("identity:user:{}", user_id.as_str()), now)?;
    bump_key(tx, "identity:global", now)?;
    Ok(())
}

fn bump_permission(tx: &Transaction<'_>, now: &str) -> Result<()> {
    bump_key(tx, "permission", now)
}

/// S9.A3：身份实体写入与业务写**同事务**追加 `change_log`（只追加，不回填历史）。
/// payload 用身份白名单投影，绝不包含口令/令牌/锁定字段。
fn append_identity_change(
    tx: &Transaction<'_>,
    entity: &str,
    id: &Id,
    op: ChangeOp,
    deleted_at: Option<&str>,
    actor: &Actor,
    now: &str,
) -> Result<()> {
    let payload = crate::sync::identity_snapshot(tx, entity, id.as_str())?;
    let row_version = payload
        .get("row_version")
        .and_then(Value::as_i64)
        .unwrap_or(1);
    append_change(
        tx,
        entity,
        id.as_str(),
        op,
        row_version,
        &payload,
        deleted_at,
        &actor.device_id,
        now,
    )
}

// ---------------------------------------------------------------------------
// 输入结构
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct CreateUserInput {
    pub login: String,
    pub display_name: String,
    pub email: String,
    pub role_id: String,
    pub team_id: String,
    #[serde(default)]
    pub manager_id: Option<String>,
    #[serde(default)]
    pub locale: Option<String>,
}

fn double_option<'de, D, T>(deserializer: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateUserInput {
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub locale: Option<String>,
    #[serde(default)]
    pub role_id: Option<String>,
    #[serde(default)]
    pub team_id: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub manager_id: Option<Option<String>>,
}

#[derive(Debug, Default, Deserialize)]
pub struct RevokeSessionsInput {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub all: bool,
}

#[derive(Debug, Default, Deserialize)]
pub struct CreateTeamInput {
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub leader_id: Option<String>,
    #[serde(default)]
    pub active: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateTeamInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub parent_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub leader_id: Option<Option<String>>,
    #[serde(default)]
    pub active: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ListUsersQuery {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub team_id: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub cursor: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct AuditQuery {
    #[serde(default)]
    pub actor_id: Option<String>,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub entity_type: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub cursor: Option<String>,
}

// ---------------------------------------------------------------------------
// 投影（白名单）
// ---------------------------------------------------------------------------

const USER_COLS: &str = "u.id, u.login, u.display_name, u.email, u.role_id, r.code, u.team_id, t.path, u.manager_id, u.status, u.must_change_pwd, u.locale, u.last_login_at, u.created_at, u.updated_at, u.row_version";

fn user_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": row.get::<_, String>(0)?,
        "login": row.get::<_, String>(1)?,
        "display_name": row.get::<_, String>(2)?,
        "email": row.get::<_, String>(3)?,
        "role_id": row.get::<_, String>(4)?,
        "role_code": row.get::<_, String>(5)?,
        "team_id": row.get::<_, String>(6)?,
        "team_path": row.get::<_, String>(7)?,
        "manager_id": row.get::<_, Option<String>>(8)?,
        "status": row.get::<_, String>(9)?,
        "must_change_pwd": row.get::<_, i64>(10)? != 0,
        "locale": row.get::<_, String>(11)?,
        "last_login_at": row.get::<_, Option<String>>(12)?,
        "created_at": row.get::<_, String>(13)?,
        "updated_at": row.get::<_, String>(14)?,
        "row_version": row.get::<_, i64>(15)?,
    }))
}

fn user_json(conn: &Connection, id: &Id) -> Result<Option<Value>> {
    let sql = format!(
        "SELECT {USER_COLS} FROM user u JOIN role r ON r.id=u.role_id JOIN team t ON t.id=u.team_id
         WHERE u.id=?1 AND u.deleted_at IS NULL"
    );
    conn.query_row(&sql, [id.as_str()], user_row)
        .optional()
        .map_err(AppError::from)
}

fn sessions_json(conn: &Connection, user_id: &Id) -> Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, user_id, device_id, created_at, last_seen_at, access_expires_at, refresh_expires_at, revoked_at
         FROM session WHERE user_id=?1 ORDER BY created_at DESC, id DESC",
    )?;
    let rows = stmt.query_map([user_id.as_str()], |row| {
        let revoked: Option<String> = row.get(7)?;
        Ok(json!({
            "id": row.get::<_, String>(0)?,
            "user_id": row.get::<_, String>(1)?,
            "device_id": row.get::<_, Option<String>>(2)?,
            "created_at": row.get::<_, String>(3)?,
            "last_seen_at": row.get::<_, Option<String>>(4)?,
            "access_expires_at": row.get::<_, String>(5)?,
            "refresh_expires_at": row.get::<_, String>(6)?,
            "revoked_at": revoked,
            "active": revoked.is_none(),
        }))
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

fn devices_json(conn: &Connection, user_id: &Id) -> Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, user_id, name, platform, registered_at, last_seen_at, revoked_at
         FROM device WHERE user_id=?1 ORDER BY registered_at DESC, id DESC",
    )?;
    let rows = stmt.query_map([user_id.as_str()], |row| {
        let revoked: Option<String> = row.get(6)?;
        Ok(json!({
            "id": row.get::<_, String>(0)?,
            "user_id": row.get::<_, String>(1)?,
            "name": row.get::<_, String>(2)?,
            "platform": row.get::<_, String>(3)?,
            "registered_at": row.get::<_, String>(4)?,
            "last_seen_at": row.get::<_, Option<String>>(5)?,
            "revoked_at": revoked,
            "active": revoked.is_none(),
        }))
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

fn last_audit_json(conn: &Connection, user_id: &Id) -> Result<Value> {
    let row: Option<Value> = conn
        .query_row(
            "SELECT id, at, actor_id, action, result, reason FROM audit_log
             WHERE entity_type='user' AND entity_id=?1 ORDER BY at DESC, rowid DESC LIMIT 1",
            [user_id.as_str()],
            |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "at": row.get::<_, String>(1)?,
                    "actor_id": row.get::<_, String>(2)?,
                    "action": row.get::<_, String>(3)?,
                    "result": row.get::<_, String>(4)?,
                    "reason": row.get::<_, Option<String>>(5)?,
                }))
            },
        )
        .optional()?;
    Ok(row.unwrap_or(Value::Null))
}

fn team_json(conn: &Connection, id: &Id) -> Result<Value> {
    conn.query_row(
        "SELECT id, name, parent_id, leader_id, path, active, created_at, updated_at, row_version
         FROM team WHERE id=?1 AND deleted_at IS NULL",
        [id.as_str()],
        |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "parent_id": row.get::<_, Option<String>>(2)?,
                "leader_id": row.get::<_, Option<String>>(3)?,
                "path": row.get::<_, String>(4)?,
                "active": row.get::<_, i64>(5)? != 0,
                "depth": depth_of(&row.get::<_, String>(4)?),
                "created_at": row.get::<_, String>(6)?,
                "updated_at": row.get::<_, String>(7)?,
                "row_version": row.get::<_, i64>(8)?,
            }))
        },
    )
    .optional()?
    .ok_or_else(|| team_not_found(id))
}

// ---------------------------------------------------------------------------
// 领域校验助手
// ---------------------------------------------------------------------------

pub(super) fn active_admin_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT count(*) FROM user u JOIN role r ON r.id=u.role_id
         WHERE r.code='admin' AND r.deleted_at IS NULL AND u.status='active' AND u.deleted_at IS NULL",
        [],
        |r| r.get(0),
    )?)
}

fn is_active_admin(conn: &Connection, id: &Id) -> Result<bool> {
    let n = get_i64(
        conn,
        "SELECT count(*) FROM user u JOIN role r ON r.id=u.role_id
         WHERE u.id=?1 AND r.code='admin' AND u.status='active' AND u.deleted_at IS NULL",
        [id.as_str()],
    )?;
    Ok(n > 0)
}

fn owner_counts(conn: &Connection, id: &Id) -> Result<Value> {
    let accounts = get_i64(
        conn,
        "SELECT count(*) FROM account WHERE owner_id=?1 AND deleted_at IS NULL",
        [id.as_str()],
    )?;
    let opportunities = get_i64(
        conn,
        "SELECT count(*) FROM opportunity WHERE owner_id=?1 AND deleted_at IS NULL",
        [id.as_str()],
    )?;
    let tasks = get_i64(
        conn,
        "SELECT count(*) FROM task WHERE owner_id=?1 AND deleted_at IS NULL",
        [id.as_str()],
    )?;
    Ok(json!({
        "accounts": accounts,
        "opportunities": opportunities,
        "tasks": tasks,
    }))
}

fn counts_nonzero(counts: &Value) -> bool {
    ["accounts", "opportunities", "tasks"]
        .iter()
        .any(|k| counts.get(*k).and_then(Value::as_i64).unwrap_or(0) > 0)
}

fn deny(db: &mut Db, actor: &Actor, now: &str, target: &Id, reason: &str, changes: Value) {
    let ctx = WriteCtx::new(
        actor,
        "M7",
        AuditAction::PermissionChange,
        "user",
        target.as_str(),
    )
    .at(now)
    .changes(changes);
    audit_denied(db.conn_mut(), &ctx, reason);
}

fn deny_team(db: &mut Db, actor: &Actor, now: &str, target: &Id, reason: &str, changes: Value) {
    let ctx = WriteCtx::new(actor, "M7", AuditAction::Update, "team", target.as_str())
        .at(now)
        .changes(changes);
    audit_denied(db.conn_mut(), &ctx, reason);
}

fn role_code_for(conn: &Connection, role_id: &str) -> Result<String> {
    conn.query_row(
        "SELECT code FROM role WHERE id=?1 AND deleted_at IS NULL",
        [role_id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| {
        reason_err(
            ErrorCode::Validation,
            "角色不存在或已删除",
            "E_ROLE_INVALID",
        )
    })
}

fn team_active_for(conn: &Connection, team_id: &str) -> Result<bool> {
    let active: Option<i64> = conn
        .query_row(
            "SELECT active FROM team WHERE id=?1 AND deleted_at IS NULL",
            [team_id],
            |r| r.get(0),
        )
        .optional()?;
    match active {
        Some(1) => Ok(true),
        Some(_) => Err(reason_err(
            ErrorCode::Validation,
            "团队已停用",
            "E_TEAM_INACTIVE",
        )),
        None => Err(reason_err(
            ErrorCode::Validation,
            "团队不存在或已删除",
            "E_TEAM_INACTIVE",
        )),
    }
}

fn ensure_active_manager(conn: &Connection, manager_id: &str) -> Result<()> {
    let status: Option<String> = conn
        .query_row(
            "SELECT status FROM user WHERE id=?1 AND deleted_at IS NULL",
            [manager_id],
            |r| r.get(0),
        )
        .optional()?;
    match status.as_deref() {
        Some("active") => Ok(()),
        _ => Err(reason_err(
            ErrorCode::Validation,
            "manager 必须是 active 用户",
            "E_MANAGER_INVALID",
        )),
    }
}

fn normalize_locale(raw: Option<&str>) -> Result<Locale> {
    match raw {
        None => Ok(Locale::ZhCn),
        Some(s) => Locale::parse(s).map_err(|_| {
            reason_err(
                ErrorCode::Validation,
                format!("locale 非法：{s}"),
                "E_LOCALE_INVALID",
            )
        }),
    }
}

fn normalize_status(raw: &str) -> Result<UserStatus> {
    UserStatus::parse(raw).map_err(|_| {
        reason_err(
            ErrorCode::Validation,
            format!("status 非法：{raw}"),
            "E_STATUS_INVALID",
        )
    })
}

/// 管理入口只能把用户置为 active/disabled；locked 只由登录失败/解锁流程产生。
fn normalize_editable_status(raw: &str) -> Result<UserStatus> {
    match normalize_status(raw)? {
        UserStatus::Locked => Err(reason_err(
            ErrorCode::Validation,
            "status 只能是 active 或 disabled",
            "E_STATUS_INVALID",
        )),
        other => Ok(other),
    }
}

fn text_field(raw: &str, field: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(reason_err(
            ErrorCode::Validation,
            format!("{field} 不能为空"),
            "E_VALIDATION",
        ));
    }
    Ok(trimmed.to_string())
}

fn path_segment(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| if c == '/' || c == '\\' { '-' } else { c })
        .collect();
    let cleaned = cleaned.trim_matches('-').trim();
    if cleaned.is_empty() {
        "team".to_string()
    } else {
        cleaned.to_string()
    }
}

fn depth_of(path: &str) -> i64 {
    path.split('/').filter(|s| !s.is_empty()).count() as i64
}

fn child_path(parent_path: &str, name: &str) -> String {
    format!("{}{}/", parent_path, path_segment(name))
}

// ---------------------------------------------------------------------------
// 用户：读
// ---------------------------------------------------------------------------

pub fn list_users(conn: &Connection, query: &ListUsersQuery) -> Result<Value> {
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let mut sql = format!(
        "SELECT {USER_COLS} FROM user u JOIN role r ON r.id=u.role_id JOIN team t ON t.id=u.team_id
         WHERE u.deleted_at IS NULL"
    );
    let mut args: Vec<SqlValue> = Vec::new();
    if let Some(q) = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        let like = format!("%{q}%");
        sql.push_str(" AND (u.login LIKE ? OR u.display_name LIKE ? OR u.email LIKE ?)");
        args.push(SqlValue::Text(like.clone()));
        args.push(SqlValue::Text(like.clone()));
        args.push(SqlValue::Text(like));
    }
    if let Some(status) = query.status.as_deref() {
        let status = normalize_status(status)?;
        sql.push_str(" AND u.status=?");
        args.push(SqlValue::Text(status.as_str().to_string()));
    }
    if let Some(team_id) = query.team_id.as_deref().filter(|s| !s.is_empty()) {
        Id::from_str_checked(team_id)?;
        sql.push_str(" AND u.team_id=?");
        args.push(SqlValue::Text(team_id.to_string()));
    }
    if let Some((at, id)) = query.cursor.as_deref().and_then(|c| c.split_once('|')) {
        sql.push_str(" AND (u.created_at < ? OR (u.created_at = ? AND u.id < ?))");
        args.push(SqlValue::Text(at.to_string()));
        args.push(SqlValue::Text(at.to_string()));
        args.push(SqlValue::Text(id.to_string()));
    }
    sql.push_str(" ORDER BY u.created_at DESC, u.id DESC LIMIT ?");
    args.push(SqlValue::Integer(limit + 1));

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), user_row)?;
    let mut items = rows.collect::<std::result::Result<Vec<_>, _>>()?;
    let mut next_cursor = Value::Null;
    if items.len() as i64 > limit {
        items.pop();
        if let Some(last) = items.last() {
            let at = last.get("created_at").and_then(Value::as_str).unwrap_or("");
            let id = last.get("id").and_then(Value::as_str).unwrap_or("");
            next_cursor = json!(format!("{at}|{id}"));
        }
    }
    Ok(json!({ "items": items, "next_cursor": next_cursor }))
}

pub fn get_user_detail(conn: &Connection, id: &Id) -> Result<Value> {
    let user = user_json(conn, id)?.ok_or_else(|| user_not_found(id))?;
    Ok(json!({
        "user": user,
        "sessions": sessions_json(conn, id)?,
        "devices": devices_json(conn, id)?,
        "last_audit": last_audit_json(conn, id)?,
    }))
}

// ---------------------------------------------------------------------------
// 用户：建号
// ---------------------------------------------------------------------------

pub fn create_user(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    input: CreateUserInput,
) -> Result<(Value, String)> {
    let login = text_field(&input.login, "login")?;
    let display_name = text_field(&input.display_name, "display_name")?;
    let email = text_field(&input.email, "email")?;
    if !email.contains('@') {
        return Err(reason_err(
            ErrorCode::Validation,
            "email 格式非法",
            "E_VALIDATION",
        ));
    }
    role_code_for(db.conn(), input.role_id.trim())?;
    team_active_for(db.conn(), input.team_id.trim())?;
    let manager_id = match input.manager_id.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => {
            Id::from_str_checked(raw)?;
            ensure_active_manager(db.conn(), raw.trim())?;
            Some(raw.trim().to_string())
        }
        None => None,
    };
    let locale = normalize_locale(input.locale.as_deref())?;
    if get_i64(
        db.conn(),
        "SELECT count(*) FROM user WHERE login=?1 AND deleted_at IS NULL",
        [login.as_str()],
    )? > 0
    {
        return Err(reason_err(
            ErrorCode::Validation,
            "login 已存在",
            "E_DUP_LOGIN",
        ));
    }
    if get_i64(
        db.conn(),
        "SELECT count(*) FROM user WHERE email=?1 AND deleted_at IS NULL",
        [email.as_str()],
    )? > 0
    {
        return Err(reason_err(
            ErrorCode::Validation,
            "email 已存在",
            "E_DUP_EMAIL",
        ));
    }

    let temp = temp_password();
    let hash = hash_password(&temp)?;
    let id = Id::new();
    let ctx = WriteCtx::new(actor, "M7", AuditAction::Create, "user", id.as_str())
        .at(now)
        .changes(super::changes_json(vec![
            ("login", json!(null), json!(login)),
            ("display_name", json!(null), json!(display_name)),
            ("email", json!(null), json!(email)),
            ("role_id", json!(null), json!(input.role_id.trim())),
            ("team_id", json!(null), json!(input.team_id.trim())),
            ("status", json!(null), json!("active")),
        ]));
    {
        let tx = db.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO user (id, login, display_name, email, password_hash, password_algo, must_change_pwd,
                               pwd_changed_at, role_id, team_id, manager_id, status, failed_attempts, locked_until,
                               locale, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
             VALUES (?1,?2,?3,?4,?5,'argon2id',1,?6,?7,?8,?9,'active',0,NULL,?10,?6,?11,?6,?11,1,?12)",
            params![
                id.as_str(),
                login,
                display_name,
                email,
                hash,
                now,
                input.role_id.trim(),
                input.team_id.trim(),
                manager_id,
                locale.as_str(),
                actor.user_id.as_str(),
                actor.device_id,
            ],
        )?;
        tx.execute(
            "INSERT INTO password_history (id, user_id, password_hash, changed_at) VALUES (?1,?2,?3,?4)",
            params![Id::new().as_str(), id.as_str(), hash, now],
        )?;
        insert_audit(&tx, &ctx, AuditResult::Success)?;
        bump_identity(&tx, &id, now)?;
        append_identity_change(&tx, "user", &id, ChangeOp::Upsert, None, actor, now)?;
        tx.commit()?;
    }
    let user = user_json(db.conn(), &id)?.ok_or_else(|| user_not_found(&id))?;
    Ok((user, temp))
}

// ---------------------------------------------------------------------------
// 用户：更新 / 状态 / 删除
// ---------------------------------------------------------------------------

struct UserBefore {
    display_name: String,
    email: String,
    role_id: String,
    role_code: String,
    team_id: String,
    manager_id: Option<String>,
    status: String,
    locale: String,
}

fn load_before(conn: &Connection, id: &Id) -> Result<UserBefore> {
    conn.query_row(
        "SELECT u.display_name, u.email, u.role_id, r.code, u.team_id, u.manager_id, u.status, u.locale
         FROM user u JOIN role r ON r.id=u.role_id WHERE u.id=?1 AND u.deleted_at IS NULL",
        [id.as_str()],
        |row| {
            Ok(UserBefore {
                display_name: row.get(0)?,
                email: row.get(1)?,
                role_id: row.get(2)?,
                role_code: row.get(3)?,
                team_id: row.get(4)?,
                manager_id: row.get(5)?,
                status: row.get(6)?,
                locale: row.get(7)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| user_not_found(id))
}

pub fn update_user(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    target: &Id,
    input: UpdateUserInput,
) -> Result<Value> {
    let before = load_before(db.conn(), target)?;

    let display_name = match input.display_name {
        Some(raw) => text_field(&raw, "display_name")?,
        None => before.display_name.clone(),
    };
    let email = match input.email {
        Some(raw) => {
            let email = text_field(&raw, "email")?;
            if !email.contains('@') {
                return Err(reason_err(
                    ErrorCode::Validation,
                    "email 格式非法",
                    "E_VALIDATION",
                ));
            }
            email
        }
        None => before.email.clone(),
    };
    let locale = match input.locale.as_deref() {
        Some(raw) => Locale::parse(raw).map_err(|_| {
            reason_err(
                ErrorCode::Validation,
                format!("locale 非法：{raw}"),
                "E_LOCALE_INVALID",
            )
        })?,
        None => Locale::parse(&before.locale)?,
    };
    let role_id = match input.role_id.as_deref() {
        Some(raw) => {
            Id::from_str_checked(raw)?;
            role_code_for(db.conn(), raw.trim())?;
            raw.trim().to_string()
        }
        None => before.role_id.clone(),
    };
    let role_code = role_code_for(db.conn(), &role_id)?;
    let team_id = match input.team_id.as_deref() {
        Some(raw) => {
            Id::from_str_checked(raw)?;
            team_active_for(db.conn(), raw.trim())?;
            raw.trim().to_string()
        }
        None => before.team_id.clone(),
    };
    let manager_id = match input.manager_id {
        None => before.manager_id.clone(),
        Some(None) => None,
        Some(Some(raw)) => {
            let raw = raw.trim();
            if raw.is_empty() {
                None
            } else {
                Id::from_str_checked(raw)?;
                ensure_active_manager(db.conn(), raw)?;
                Some(raw.to_string())
            }
        }
    };
    let status = match input.status.as_deref() {
        Some(raw) => normalize_editable_status(raw)?.as_str().to_string(),
        None => before.status.clone(),
    };

    if email != before.email
        && get_i64(
            db.conn(),
            "SELECT count(*) FROM user WHERE email=?1 AND id<>?2 AND deleted_at IS NULL",
            params![email.as_str(), target.as_str()],
        )? > 0
    {
        return Err(reason_err(
            ErrorCode::Validation,
            "email 已存在",
            "E_DUP_EMAIL",
        ));
    }

    let role_changed = role_id != before.role_id;
    let team_changed = team_id != before.team_id;
    let status_changed = status != before.status;
    let manager_changed = manager_id != before.manager_id;
    let perm_change = role_changed || team_changed || status_changed || manager_changed;

    let demote_from_admin =
        before.role_code == "admin" && before.status == "active" && role_code != "admin";
    let disabling = status == "disabled" && before.status != "disabled";
    if (demote_from_admin || disabling) && is_active_admin(db.conn(), target)? {
        if active_admin_count(db.conn())? <= 1 {
            deny(
                db,
                actor,
                now,
                target,
                "E_LAST_ADMIN",
                super::changes_json(vec![
                    ("role_id", json!(before.role_id), json!(role_id)),
                    ("status", json!(before.status), json!(status)),
                ]),
            );
            return Err(reason_err(
                ErrorCode::Conflict,
                "不能降级/禁用/删除最后一个 active admin",
                "E_LAST_ADMIN",
            ));
        }
    }
    if disabling {
        let counts = owner_counts(db.conn(), target)?;
        if counts_nonzero(&counts) {
            deny(
                db,
                actor,
                now,
                target,
                "E_OWNER_HAS_ACTIVE_RECORDS",
                json!({
                    "field": "status",
                    "before": before.status,
                    "after": "disabled",
                    "counts": counts.clone(),
                }),
            );
            return Err(with_details(
                AppError::conflict("该用户名下仍有未删除的客户/商机/任务，请先转交"),
                json!({
                    "reason": "E_OWNER_HAS_ACTIVE_RECORDS",
                    "counts": counts,
                }),
            ));
        }
    }

    let mut changes: Vec<(&str, Value, Value)> = Vec::new();
    if display_name != before.display_name {
        changes.push((
            "display_name",
            json!(before.display_name),
            json!(display_name),
        ));
    }
    if email != before.email {
        changes.push(("email", json!(before.email), json!(email)));
    }
    if locale.as_str() != before.locale {
        changes.push(("locale", json!(before.locale), json!(locale.as_str())));
    }
    if role_changed {
        changes.push(("role_id", json!(before.role_id), json!(role_id)));
    }
    if team_changed {
        changes.push(("team_id", json!(before.team_id), json!(team_id)));
    }
    if manager_changed {
        changes.push(("manager_id", json!(before.manager_id), json!(manager_id)));
    }
    if status_changed {
        changes.push(("status", json!(before.status), json!(status)));
    }
    let changed_fields: Vec<&str> = changes.iter().map(|(f, _, _)| *f).collect();
    let action = if perm_change {
        AuditAction::PermissionChange
    } else {
        AuditAction::Update
    };
    let ctx = WriteCtx::new(actor, "M7", action, "user", target.as_str())
        .at(now)
        .reason(Some(changed_fields.join(",")))
        .changes(super::changes_json(changes));

    {
        let tx = db.conn_mut().transaction()?;
        tx.execute(
            "UPDATE user SET display_name=?2, email=?3, locale=?4, role_id=?5, team_id=?6, manager_id=?7,
                             status=?8, updated_at=?9, updated_by=?10, row_version=row_version+1
             WHERE id=?1",
            params![
                target.as_str(),
                display_name,
                email,
                locale.as_str(),
                role_id,
                team_id,
                manager_id,
                status,
                now,
                actor.user_id.as_str(),
            ],
        )?;
        if disabling {
            tx.execute(
                "UPDATE session SET revoked_at=?2 WHERE user_id=?1 AND revoked_at IS NULL",
                params![target.as_str(), now],
            )?;
            tx.execute(
                "UPDATE device SET revoked_at=?2 WHERE user_id=?1 AND revoked_at IS NULL",
                params![target.as_str(), now],
            )?;
        }
        insert_audit(&tx, &ctx, AuditResult::Success)?;
        if perm_change {
            bump_permission(&tx, now)?;
        }
        bump_identity(&tx, target, now)?;
        append_identity_change(&tx, "user", target, ChangeOp::Upsert, None, actor, now)?;
        tx.commit()?;
    }
    let user = user_json(db.conn(), target)?.ok_or_else(|| user_not_found(target))?;
    Ok(json!({
        "user": user,
        "permissions_epoch": cache_epoch(db.conn(), "permission")?.max(cache_epoch(db.conn(), "identity:global")?),
    }))
}

pub fn set_user_status(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    target: &Id,
    status: &str,
) -> Result<Value> {
    normalize_editable_status(status)?;
    update_user(
        db,
        actor,
        now,
        target,
        UpdateUserInput {
            status: Some(status.to_string()),
            ..Default::default()
        },
    )
}

pub fn delete_user(db: &mut Db, actor: &Actor, now: &str, target: &Id) -> Result<Value> {
    let before = load_before(db.conn(), target)?;
    if before.role_code == "admin"
        && before.status == "active"
        && is_active_admin(db.conn(), target)?
    {
        if active_admin_count(db.conn())? <= 1 {
            deny(
                db,
                actor,
                now,
                target,
                "E_LAST_ADMIN",
                json!({"field": "deleted_at", "before": null, "after": now}),
            );
            return Err(reason_err(
                ErrorCode::Conflict,
                "不能删除最后一个 active admin",
                "E_LAST_ADMIN",
            ));
        }
    }
    let ctx = WriteCtx::new(actor, "M7", AuditAction::Delete, "user", target.as_str())
        .at(now)
        .changes(json!([{"field": "deleted_at", "before": null, "after": now}]));
    {
        let tx = db.conn_mut().transaction()?;
        tx.execute(
            "UPDATE user SET deleted_at=?2, updated_at=?2, updated_by=?3, row_version=row_version+1 WHERE id=?1",
            params![target.as_str(), now, actor.user_id.as_str()],
        )?;
        tx.execute(
            "UPDATE session SET revoked_at=?2 WHERE user_id=?1 AND revoked_at IS NULL",
            params![target.as_str(), now],
        )?;
        tx.execute(
            "UPDATE device SET revoked_at=?2 WHERE user_id=?1 AND revoked_at IS NULL",
            params![target.as_str(), now],
        )?;
        insert_audit(&tx, &ctx, AuditResult::Success)?;
        bump_identity(&tx, target, now)?;
        append_identity_change(&tx, "user", target, ChangeOp::Delete, Some(now), actor, now)?;
        tx.commit()?;
    }
    Ok(json!({
        "deleted": true,
        "permissions_epoch": cache_epoch(db.conn(), "permission")?.max(cache_epoch(db.conn(), "identity:global")?),
    }))
}

// ---------------------------------------------------------------------------
// 用户：密码 / 解锁 / 会话 / 设备
// ---------------------------------------------------------------------------

pub fn reset_password(db: &mut Db, actor: &Actor, now: &str, target: &Id) -> Result<Value> {
    let old_hash: String = db
        .conn()
        .query_row(
            "SELECT password_hash FROM user WHERE id=?1 AND deleted_at IS NULL",
            [target.as_str()],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| user_not_found(target))?;
    let temp = temp_password();
    let hash = hash_password(&temp)?;
    let ctx = WriteCtx::new(
        actor,
        "M7",
        AuditAction::PermissionChange,
        "user",
        target.as_str(),
    )
    .at(now)
    .reason(Some("reset password".to_string()))
    .changes(json!([
        {"field": "password", "before": "***", "after": "***"},
        {"field": "must_change_pwd", "before": null, "after": true}
    ]));
    let revoked_sessions;
    {
        let tx = db.conn_mut().transaction()?;
        tx.execute(
            "UPDATE user SET password_hash=?2, must_change_pwd=1, pwd_changed_at=?3, failed_attempts=0,
                             locked_until=NULL, updated_at=?3, updated_by=?4, row_version=row_version+1 WHERE id=?1",
            params![target.as_str(), hash, now, actor.user_id.as_str()],
        )?;
        tx.execute(
            "INSERT INTO password_history (id, user_id, password_hash, changed_at) VALUES (?1,?2,?3,?4)",
            params![Id::new().as_str(), target.as_str(), old_hash, now],
        )?;
        revoked_sessions = tx.execute(
            "UPDATE session SET revoked_at=?2 WHERE user_id=?1 AND revoked_at IS NULL",
            params![target.as_str(), now],
        )? as i64;
        tx.execute(
            "UPDATE device SET revoked_at=?2 WHERE user_id=?1 AND revoked_at IS NULL",
            params![target.as_str(), now],
        )?;
        insert_audit(&tx, &ctx, AuditResult::Success)?;
        bump_identity(&tx, target, now)?;
        append_identity_change(&tx, "user", target, ChangeOp::Upsert, None, actor, now)?;
        tx.commit()?;
    }
    Ok(json!({
        "temp_password": temp,
        "must_change_pwd": true,
        "revoked_sessions": revoked_sessions,
    }))
}

pub fn unlock_user(db: &mut Db, actor: &Actor, now: &str, target: &Id) -> Result<Value> {
    let (status, attempts, until): (String, i64, Option<String>) = db
        .conn()
        .query_row(
            "SELECT status, failed_attempts, locked_until FROM user WHERE id=?1 AND deleted_at IS NULL",
            [target.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| user_not_found(target))?;
    let new_status = if status == "locked" {
        "active"
    } else {
        status.as_str()
    };
    let ctx = WriteCtx::new(
        actor,
        "M7",
        AuditAction::PermissionChange,
        "user",
        target.as_str(),
    )
    .at(now)
    .reason(Some("unlock".to_string()))
    .changes(super::changes_json(vec![
        ("failed_attempts", json!(attempts), json!(0)),
        ("locked_until", json!(until), json!(null)),
        ("status", json!(status), json!(new_status)),
    ]));
    {
        let tx = db.conn_mut().transaction()?;
        tx.execute(
            "UPDATE user SET failed_attempts=0, locked_until=NULL, status=?2, updated_at=?3, updated_by=?4,
                             row_version=row_version+1 WHERE id=?1",
            params![target.as_str(), new_status, now, actor.user_id.as_str()],
        )?;
        insert_audit(&tx, &ctx, AuditResult::Success)?;
        if new_status == "active" && status == "locked" {
            bump_permission(&tx, now)?;
        }
        bump_identity(&tx, target, now)?;
        append_identity_change(&tx, "user", target, ChangeOp::Upsert, None, actor, now)?;
        tx.commit()?;
    }
    let user = user_json(db.conn(), target)?.ok_or_else(|| user_not_found(target))?;
    Ok(json!({
        "user": user,
        "permissions_epoch": cache_epoch(db.conn(), "permission")?.max(cache_epoch(db.conn(), "identity:global")?),
    }))
}

pub fn revoke_sessions(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    target: &Id,
    input: RevokeSessionsInput,
) -> Result<Value> {
    user_json(db.conn(), target)?.ok_or_else(|| user_not_found(target))?;
    let tx = db.conn_mut().transaction()?;
    let (entity_id, revoked) = if input.all {
        let n = tx.execute(
            "UPDATE session SET revoked_at=?2 WHERE user_id=?1 AND revoked_at IS NULL",
            params![target.as_str(), now],
        )?;
        (target.as_str().to_string(), n as i64)
    } else {
        let raw = input.session_id.as_deref().ok_or_else(|| {
            reason_err(
                ErrorCode::Validation,
                "需要 session_id 或 all=true",
                "E_VALIDATION",
            )
        })?;
        Id::from_str_checked(raw)?;
        let n = tx.execute(
            "UPDATE session SET revoked_at=?3 WHERE id=?1 AND user_id=?2 AND revoked_at IS NULL",
            params![raw, target.as_str(), now],
        )?;
        if n == 0 {
            return Err(session_not_found(raw));
        }
        (raw.to_string(), n as i64)
    };
    let ctx = WriteCtx::new(
        actor,
        "M7",
        AuditAction::PermissionChange,
        "session",
        entity_id,
    )
    .at(now)
    .reason(Some("revoke session".to_string()))
    .changes(json!([{"field": "revoked", "before": 0, "after": revoked}]));
    insert_audit(&tx, &ctx, AuditResult::Success)?;
    bump_identity(&tx, target, now)?;
    tx.commit()?;
    Ok(json!({ "revoked": revoked }))
}

pub fn revoke_device(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    target: &Id,
    device_id: &str,
) -> Result<Value> {
    user_json(db.conn(), target)?.ok_or_else(|| user_not_found(target))?;
    Id::from_str_checked(device_id)?;
    let tx = db.conn_mut().transaction()?;
    let n = tx.execute(
        "UPDATE device SET revoked_at=?3 WHERE id=?1 AND user_id=?2 AND revoked_at IS NULL",
        params![device_id, target.as_str(), now],
    )?;
    if n == 0 {
        return Err(device_not_found(device_id));
    }
    let ctx = WriteCtx::new(
        actor,
        "M7",
        AuditAction::PermissionChange,
        "device",
        device_id,
    )
    .at(now)
    .reason(Some("revoke device".to_string()))
    .changes(json!([{"field": "revoked", "before": 0, "after": 1}]));
    insert_audit(&tx, &ctx, AuditResult::Success)?;
    bump_identity(&tx, target, now)?;
    tx.commit()?;
    Ok(json!({ "revoked": 1 }))
}

// ---------------------------------------------------------------------------
// 越权审计
// ---------------------------------------------------------------------------

/// 非 admin 访问管理 API：记录 denied 审计（不查目标，避免泄露存在性）。
pub fn audit_access_denied(db: &mut Db, actor: &Actor, now: &str) -> Result<()> {
    let ctx = WriteCtx::new(
        actor,
        "M7",
        AuditAction::PermissionChange,
        "user",
        actor.user_id.as_str(),
    )
    .at(now)
    .changes(json!([]));
    audit_denied(db.conn_mut(), &ctx, "DENIED");
    Ok(())
}

// ---------------------------------------------------------------------------
// 团队
// ---------------------------------------------------------------------------

fn load_team_before(
    conn: &Connection,
    id: &Id,
) -> Result<(String, Option<String>, Option<String>, String, bool)> {
    conn.query_row(
        "SELECT name, parent_id, leader_id, path, active FROM team WHERE id=?1 AND deleted_at IS NULL",
        [id.as_str()],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get::<_, i64>(4)? != 0,
            ))
        },
    )
    .optional()?
    .ok_or_else(|| team_not_found(id))
}

fn team_name_taken(conn: &Connection, name: &str, exclude: Option<&Id>) -> Result<bool> {
    let n = match exclude {
        Some(id) => get_i64(
            conn,
            "SELECT count(*) FROM team WHERE name=?1 AND id<>?2 AND deleted_at IS NULL",
            params![name, id.as_str()],
        )?,
        None => get_i64(
            conn,
            "SELECT count(*) FROM team WHERE name=?1 AND deleted_at IS NULL",
            [name],
        )?,
    };
    Ok(n > 0)
}

fn validate_leader(conn: &Connection, raw: Option<&str>) -> Result<Option<String>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(id) => {
            Id::from_str_checked(id)?;
            ensure_active_manager(conn, id).map_err(|_| {
                reason_err(
                    ErrorCode::Validation,
                    "leader 必须是 active 用户",
                    "E_LEADER_INVALID",
                )
            })?;
            Ok(Some(id.to_string()))
        }
    }
}

pub fn list_teams(conn: &Connection) -> Result<Value> {
    let mut stmt = conn.prepare(
        "SELECT id, name, parent_id, leader_id, path, active, created_at, updated_at, row_version
         FROM team WHERE deleted_at IS NULL ORDER BY path, id",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(json!({
            "id": row.get::<_, String>(0)?,
            "name": row.get::<_, String>(1)?,
            "parent_id": row.get::<_, Option<String>>(2)?,
            "leader_id": row.get::<_, Option<String>>(3)?,
            "path": row.get::<_, String>(4)?,
            "active": row.get::<_, i64>(5)? != 0,
            "depth": depth_of(&row.get::<_, String>(4)?),
            "created_at": row.get::<_, String>(6)?,
            "updated_at": row.get::<_, String>(7)?,
            "row_version": row.get::<_, i64>(8)?,
        }))
    })?;
    let items = rows.collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(json!({ "items": items }))
}

pub fn create_team(db: &mut Db, actor: &Actor, now: &str, input: CreateTeamInput) -> Result<Value> {
    let name = text_field(&input.name, "name")?;
    if team_name_taken(db.conn(), &name, None)? {
        return Err(reason_err(
            ErrorCode::Conflict,
            "团队名称已存在",
            "E_DUP_TEAM",
        ));
    }
    let parent_path = match input.parent_id.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) => {
            Id::from_str_checked(raw)?;
            let path: Option<String> = db
                .conn()
                .query_row(
                    "SELECT path FROM team WHERE id=?1 AND deleted_at IS NULL",
                    [raw],
                    |r| r.get(0),
                )
                .optional()?;
            path.ok_or_else(|| {
                reason_err(
                    ErrorCode::Validation,
                    "父团队不存在",
                    "E_TEAM_PARENT_INVALID",
                )
            })?
        }
        None => "/".to_string(),
    };
    let parent_id = input
        .parent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let path = child_path(&parent_path, &name);
    if depth_of(&path) > 5 {
        return Err(reason_err(
            ErrorCode::Validation,
            "团队层级不得超过 5 层",
            "E_TEAM_DEPTH",
        ));
    }
    let leader_id = validate_leader(db.conn(), input.leader_id.as_deref())?;
    let active = input.active.unwrap_or(true);
    let id = Id::new();
    let ctx = WriteCtx::new(actor, "M7", AuditAction::Create, "team", id.as_str())
        .at(now)
        .changes(super::changes_json(vec![
            ("name", json!(null), json!(name)),
            ("parent_id", json!(null), json!(parent_id)),
            ("path", json!(null), json!(path)),
            ("active", json!(null), json!(active)),
        ]));
    {
        let tx = db.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO team (id, name, parent_id, leader_id, path, active, created_at, created_by,
                               updated_at, updated_by, row_version, origin_device_id)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?7,?8,1,?9)",
            params![
                id.as_str(),
                name,
                parent_id,
                leader_id,
                path,
                if active { 1 } else { 0 },
                now,
                actor.user_id.as_str(),
                actor.device_id,
            ],
        )?;
        insert_audit(&tx, &ctx, AuditResult::Success)?;
        bump_key(&tx, "identity:global", now)?;
        append_identity_change(&tx, "team", &id, ChangeOp::Upsert, None, actor, now)?;
        tx.commit()?;
    }
    let team = team_json(db.conn(), &id)?;
    let path = team
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or("/")
        .to_string();
    Ok(json!({ "team": team, "path": path }))
}

pub fn update_team(
    db: &mut Db,
    actor: &Actor,
    now: &str,
    target: &Id,
    input: UpdateTeamInput,
) -> Result<Value> {
    let (old_name, old_parent, old_leader, old_path, old_active) =
        load_team_before(db.conn(), target)?;
    let name = match input.name {
        Some(raw) => text_field(&raw, "name")?,
        None => old_name.clone(),
    };
    if name != old_name && team_name_taken(db.conn(), &name, Some(target))? {
        return Err(reason_err(
            ErrorCode::Conflict,
            "团队名称已存在",
            "E_DUP_TEAM",
        ));
    }
    let parent_id: Option<String> = match input.parent_id {
        None => old_parent.clone(),
        Some(None) => None,
        Some(Some(raw)) => {
            let raw = raw.trim();
            if raw.is_empty() {
                None
            } else {
                Id::from_str_checked(raw)?;
                Some(raw.to_string())
            }
        }
    };
    let parent_changed = parent_id != old_parent;
    let parent_path = match parent_id.as_deref() {
        Some(pid) => {
            if pid == target.as_str() {
                return Err(reason_err(
                    ErrorCode::Validation,
                    "团队不能以自身为父",
                    "E_TEAM_CYCLE",
                ));
            }
            let path: Option<String> = db
                .conn()
                .query_row(
                    "SELECT path FROM team WHERE id=?1 AND deleted_at IS NULL",
                    [pid],
                    |r| r.get(0),
                )
                .optional()?;
            let path = path.ok_or_else(|| {
                reason_err(
                    ErrorCode::Validation,
                    "父团队不存在",
                    "E_TEAM_PARENT_INVALID",
                )
            })?;
            if path.starts_with(&old_path) {
                return Err(reason_err(
                    ErrorCode::Validation,
                    "父子关系形成环",
                    "E_TEAM_CYCLE",
                ));
            }
            path
        }
        None => "/".to_string(),
    };
    let new_path = child_path(&parent_path, &name);
    if new_path != old_path || parent_changed {
        let mut max_depth = depth_of(&old_path);
        {
            let mut stmt = db.conn().prepare(
                "SELECT path FROM team WHERE path LIKE ?1 || '%' AND deleted_at IS NULL",
            )?;
            let rows = stmt.query_map([old_path.as_str()], |r| r.get::<_, String>(0))?;
            for row in rows {
                let path = row?;
                max_depth = max_depth.max(depth_of(&path));
            }
        }
        let new_max = max_depth - depth_of(&old_path) + depth_of(&new_path);
        if new_max > 5 {
            return Err(reason_err(
                ErrorCode::Validation,
                "团队层级不得超过 5 层",
                "E_TEAM_DEPTH",
            ));
        }
    }
    let leader_id = match input.leader_id {
        None => old_leader.clone(),
        Some(None) => None,
        Some(Some(raw)) => validate_leader(db.conn(), Some(raw.as_str()))?,
    };
    let active = input.active.unwrap_or(old_active);
    let deactivating = old_active && !active;
    if deactivating {
        let users = get_i64(
            db.conn(),
            "SELECT count(*) FROM user WHERE team_id=?1 AND status='active' AND deleted_at IS NULL",
            [target.as_str()],
        )?;
        let children = get_i64(
            db.conn(),
            "SELECT count(*) FROM team WHERE parent_id=?1 AND deleted_at IS NULL",
            [target.as_str()],
        )?;
        if users > 0 || children > 0 {
            let counts = json!({ "users": users, "children": children });
            deny_team(
                db,
                actor,
                now,
                target,
                "E_TEAM_HAS_USERS",
                json!({ "field": "active", "before": true, "after": false, "counts": counts.clone() }),
            );
            return Err(with_details(
                AppError::conflict("团队仍有 active 用户或子团队，不能停用/删除"),
                json!({ "reason": "E_TEAM_HAS_USERS", "counts": counts }),
            ));
        }
    }

    let path_changed = new_path != old_path;
    let mut changes: Vec<(&str, Value, Value)> = Vec::new();
    if name != old_name {
        changes.push(("name", json!(old_name), json!(name)));
    }
    if parent_changed {
        changes.push(("parent_id", json!(old_parent), json!(parent_id)));
    }
    if leader_id != old_leader {
        changes.push(("leader_id", json!(old_leader), json!(leader_id)));
    }
    if active != old_active {
        changes.push(("active", json!(old_active), json!(active)));
    }
    if path_changed {
        changes.push(("path", json!(old_path), json!(new_path)));
    }
    let fields: Vec<&str> = changes.iter().map(|(f, _, _)| *f).collect();
    let ctx = WriteCtx::new(actor, "M7", AuditAction::Update, "team", target.as_str())
        .at(now)
        .reason(Some(fields.join(",")))
        .changes(super::changes_json(changes));
    {
        let tx = db.conn_mut().transaction()?;
        if path_changed {
            let mut descendants: Vec<(String, String)> = Vec::new();
            {
                let mut stmt = tx.prepare(
                    "SELECT id, path FROM team WHERE path LIKE ?1 || '%' AND id<>?2 AND deleted_at IS NULL",
                )?;
                let rows = stmt.query_map(params![old_path.as_str(), target.as_str()], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?;
                for row in rows {
                    descendants.push(row?);
                }
            }
            for (child_id, child_old_path) in descendants {
                let rest = child_old_path
                    .strip_prefix(&old_path)
                    .unwrap_or(child_old_path.as_str());
                let updated = format!("{new_path}{rest}");
                tx.execute(
                    "UPDATE team SET path=?2, updated_at=?3, updated_by=?4, row_version=row_version+1 WHERE id=?1",
                    params![child_id, updated, now, actor.user_id.as_str()],
                )?;
                // S9.A3 F1：子树 path 实际变化时同事务补 change_log，否则下行永远修不回来。
                if updated != child_old_path {
                    append_identity_change(
                        &tx,
                        "team",
                        &Id::from_str_checked(&child_id)?,
                        ChangeOp::Upsert,
                        None,
                        actor,
                        now,
                    )?;
                }
            }
        }
        tx.execute(
            "UPDATE team SET name=?2, parent_id=?3, leader_id=?4, path=?5, active=?6, updated_at=?7,
                             updated_by=?8, row_version=row_version+1 WHERE id=?1",
            params![
                target.as_str(),
                name,
                parent_id,
                leader_id,
                new_path,
                if active { 1 } else { 0 },
                now,
                actor.user_id.as_str(),
            ],
        )?;
        insert_audit(&tx, &ctx, AuditResult::Success)?;
        bump_key(&tx, "identity:global", now)?;
        append_identity_change(&tx, "team", target, ChangeOp::Upsert, None, actor, now)?;
        // team 树移动：子树内用户的权限快照（identity:user:<id>）同步失效。
        let mut stmt = tx.prepare(
            "SELECT u.id FROM user u JOIN team t ON t.id=u.team_id
             WHERE t.path LIKE ?1 || '%' AND u.deleted_at IS NULL",
        )?;
        let subtree_users = stmt
            .query_map([new_path.as_str()], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(stmt);
        for uid in subtree_users {
            bump_key(&tx, &format!("identity:user:{uid}"), now)?;
        }
        tx.commit()?;
    }
    let team = team_json(db.conn(), target)?;
    Ok(json!({ "team": team, "path": new_path }))
}

// ---------------------------------------------------------------------------
// 角色（只读）
// ---------------------------------------------------------------------------

pub fn list_roles(conn: &Connection) -> Result<Value> {
    let mut stmt = conn.prepare(
        "SELECT id, code, name, scope, is_system FROM role WHERE deleted_at IS NULL ORDER BY code",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(json!({
            "id": row.get::<_, String>(0)?,
            "code": row.get::<_, String>(1)?,
            "name": row.get::<_, String>(2)?,
            "scope": row.get::<_, String>(3)?,
            "is_system": row.get::<_, i64>(4)? != 0,
        }))
    })?;
    let items = rows.collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(json!({ "items": items }))
}

// ---------------------------------------------------------------------------
// 审计查询（只追加表）
// ---------------------------------------------------------------------------

fn parse_field_changes(raw: Option<String>) -> Value {
    match raw {
        None => Value::Null,
        Some(text) => serde_json::from_str::<Value>(&text).unwrap_or(Value::String(text)),
    }
}

pub fn list_audit(conn: &Connection, query: &AuditQuery) -> Result<Value> {
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let mut sql = "SELECT id, at, actor_id, actor_device, action, entity_type, entity_id,
                          field_changes, result, reason
                   FROM audit_log WHERE 1=1"
        .to_string();
    let mut args: Vec<SqlValue> = Vec::new();
    if let Some(actor_id) = query.actor_id.as_deref().filter(|s| !s.is_empty()) {
        Id::from_str_checked(actor_id)?;
        sql.push_str(" AND actor_id=?");
        args.push(SqlValue::Text(actor_id.to_string()));
    }
    if let Some(action) = query.action.as_deref().filter(|s| !s.is_empty()) {
        sql.push_str(" AND action=?");
        args.push(SqlValue::Text(action.to_string()));
    }
    if let Some(entity_type) = query.entity_type.as_deref().filter(|s| !s.is_empty()) {
        sql.push_str(" AND entity_type=?");
        args.push(SqlValue::Text(entity_type.to_string()));
    }
    if let Some(from) = query.from.as_deref().filter(|s| !s.is_empty()) {
        parse_iso(from)?;
        sql.push_str(" AND at >= ?");
        args.push(SqlValue::Text(from.to_string()));
    }
    if let Some(to) = query.to.as_deref().filter(|s| !s.is_empty()) {
        parse_iso(to)?;
        sql.push_str(" AND at <= ?");
        args.push(SqlValue::Text(to.to_string()));
    }
    if let Some((at, id)) = query.cursor.as_deref().and_then(|c| c.split_once('|')) {
        sql.push_str(" AND (at < ? OR (at = ? AND id < ?))");
        args.push(SqlValue::Text(at.to_string()));
        args.push(SqlValue::Text(at.to_string()));
        args.push(SqlValue::Text(id.to_string()));
    }
    sql.push_str(" ORDER BY at DESC, id DESC LIMIT ?");
    args.push(SqlValue::Integer(limit + 1));

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |row| {
        Ok(json!({
            "id": row.get::<_, String>(0)?,
            "at": row.get::<_, String>(1)?,
            "actor_id": row.get::<_, String>(2)?,
            "actor_device": row.get::<_, String>(3)?,
            "action": row.get::<_, String>(4)?,
            "entity_type": row.get::<_, Option<String>>(5)?,
            "entity_id": row.get::<_, Option<String>>(6)?,
            "field_changes": parse_field_changes(row.get::<_, Option<String>>(7)?),
            "result": row.get::<_, String>(8)?,
            "reason": row.get::<_, Option<String>>(9)?,
        }))
    })?;
    let mut items = rows.collect::<std::result::Result<Vec<_>, _>>()?;
    let mut next_cursor = Value::Null;
    if items.len() as i64 > limit {
        items.pop();
        if let Some(last) = items.last() {
            let at = last.get("at").and_then(Value::as_str).unwrap_or("");
            let id = last.get("id").and_then(Value::as_str).unwrap_or("");
            next_cursor = json!(format!("{at}|{id}"));
        }
    }
    Ok(json!({ "items": items, "next_cursor": next_cursor }))
}

// ---------------------------------------------------------------------------
// 管理写操作幂等（sync_applied，key=admin:<Idempotency-Key>，24h）
// ---------------------------------------------------------------------------

pub fn idempotent_lookup(conn: &Connection, key: &str, now: &str) -> Result<Option<(u16, Value)>> {
    let stored: Option<(String, String)> = conn
        .query_row(
            "SELECT result_json, at FROM sync_applied WHERE change_id=?1",
            [format!("admin:{key}")],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((raw, at)) = stored else {
        return Ok(None);
    };
    let fresh = match (parse_iso(now), parse_iso(&at)) {
        (Ok(now_at), Ok(stored_at)) => now_at - stored_at <= chrono::Duration::hours(24),
        _ => false,
    };
    if !fresh {
        return Ok(None);
    }
    let parsed: Value = serde_json::from_str(&raw).map_err(AppError::from)?;
    let status = parsed.get("status").and_then(Value::as_u64).unwrap_or(200) as u16;
    let body = parsed.get("body").cloned().unwrap_or(Value::Null);
    Ok(Some((status, body)))
}

pub fn idempotent_save(
    conn: &Connection,
    key: &str,
    now: &str,
    status: u16,
    body: &Value,
) -> Result<()> {
    let payload = canonical_json(&json!({ "status": status, "body": body }));
    conn.execute(
        "INSERT INTO sync_applied (change_id, result_json, at) VALUES (?1,?2,?3)
         ON CONFLICT(change_id) DO UPDATE SET result_json=excluded.result_json, at=excluded.at",
        params![format!("admin:{key}"), payload, now],
    )?;
    Ok(())
}
