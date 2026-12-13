//! S9.A1 `/admin/*` HTTP 层：Bearer 认证 → admin 守卫 → 调用 store。
//!
//! 本模块只做 HTTP 解析/投影/守卫与幂等外壳，不直接写业务表（管理域 SQL 全部在
//! `crm_core::store::admin`，保证写入链与 static_check 边界）。

use crate::auth::{self, AuthContext};
use crate::error::{ApiError, ApiResult};
use crate::state::ServerState;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use crm_core::foundation::{AppError, ErrorCode, Id};
use crm_core::store;
use crm_core::store::Db;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::MutexGuard;

fn lock(state: &ServerState) -> MutexGuard<'_, Db> {
    state.db.lock().expect("db mutex")
}

fn reason_error(code: ErrorCode, message: impl Into<String>, reason: &str) -> ApiError {
    let mut err = AppError::new(code, message);
    err.details = Some(json!({ "reason": reason }));
    ApiError(err)
}

/// 手动解析 JSON：语法错误也归为 422 VALIDATION，避免框架 400 破坏错误契约。
fn parse_body_bytes(bytes: &Bytes) -> ApiResult<Value> {
    if bytes.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(bytes).map_err(|e| {
        reason_error(
            ErrorCode::Validation,
            format!("请求体不是合法 JSON：{e}"),
            "E_VALIDATION",
        )
    })
}

fn parse_json<T: DeserializeOwned>(body: Value) -> ApiResult<T> {
    serde_json::from_value(body).map_err(|e| {
        reason_error(
            ErrorCode::Validation,
            format!("请求体不合法：{e}"),
            "E_VALIDATION",
        )
    })
}

/// 认证 + admin 守卫。403 在任何目标查询之前返回，且写 denied 审计（不泄露目标存在性）。
fn guard(state: &ServerState, headers: &HeaderMap) -> ApiResult<AuthContext> {
    let ctx = auth::authenticate(state, headers)?;
    if !ctx.actor.is_admin() {
        {
            let mut db = lock(state);
            store::admin::audit_access_denied(&mut db, &ctx.actor, &state.now())?;
        }
        return Err(reason_error(
            ErrorCode::Denied,
            "仅 admin 可访问用户管理 API",
            "DENIED",
        ));
    }
    ctx.require_ready()?;
    Ok(ctx)
}

// ---------------------------------------------------------------------------
// 幂等外壳（Idempotency-Key → sync_applied，key=admin:<key>，24h）
// ---------------------------------------------------------------------------

fn idem_key(headers: &HeaderMap) -> Option<String> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn idem_lookup(state: &ServerState, headers: &HeaderMap) -> ApiResult<Option<(StatusCode, Value)>> {
    let Some(key) = idem_key(headers) else {
        return Ok(None);
    };
    let now = state.now();
    let db = lock(state);
    let hit = store::admin::idempotent_lookup(db.conn(), &key, &now)?;
    Ok(hit.map(|(status, body)| (StatusCode::from_u16(status).unwrap_or(StatusCode::OK), body)))
}

fn idem_save(
    state: &ServerState,
    headers: &HeaderMap,
    status: StatusCode,
    body: &Value,
) -> ApiResult<()> {
    if let Some(key) = idem_key(headers) {
        let now = state.now();
        let db = lock(state);
        store::admin::idempotent_save(db.conn(), &key, &now, status.as_u16(), body)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// users
// ---------------------------------------------------------------------------

fn list_users_query(q: &HashMap<String, String>) -> ApiResult<store::admin::ListUsersQuery> {
    let limit = match q.get("limit") {
        Some(raw) => Some(raw.trim().parse::<i64>().map_err(|_| {
            reason_error(ErrorCode::Validation, "limit 必须是整数", "E_VALIDATION")
        })?),
        None => None,
    };
    Ok(store::admin::ListUsersQuery {
        q: q.get("q").cloned(),
        status: q.get("status").cloned(),
        team_id: q.get("team_id").cloned(),
        limit,
        cursor: q.get("cursor").cloned(),
    })
}

pub async fn list_users(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    guard(&state, &headers)?;
    let query = list_users_query(&q)?;
    let db = lock(&state);
    Ok(Json(store::admin::list_users(db.conn(), &query)?))
}

pub async fn create_user(
    State(state): State<ServerState>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let ctx = guard(&state, &headers)?;
    if let Some((status, body)) = idem_lookup(&state, &headers)? {
        return Ok((status, Json(body)));
    }
    let input: store::admin::CreateUserInput = parse_json(parse_body_bytes(&body)?)?;
    let now = state.now();
    let (user, temp_password) = {
        let mut db = lock(&state);
        store::admin::create_user(&mut db, &ctx.actor, &now, input)?
    };
    let response = json!({
        "user": user,
        "temp_password": temp_password,
        "must_change_pwd": true,
    });
    idem_save(&state, &headers, StatusCode::CREATED, &response)?;
    Ok((StatusCode::CREATED, Json(response)))
}

pub async fn get_user(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    guard(&state, &headers)?;
    let id = Id::from_str_checked(&id)?;
    let db = lock(&state);
    Ok(Json(store::admin::get_user_detail(db.conn(), &id)?))
}

pub async fn patch_user(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let ctx = guard(&state, &headers)?;
    if let Some((status, body)) = idem_lookup(&state, &headers)? {
        return Ok((status, Json(body)));
    }
    let id = Id::from_str_checked(&id)?;
    let input: store::admin::UpdateUserInput = parse_json(parse_body_bytes(&body)?)?;
    let now = state.now();
    let out = {
        let mut db = lock(&state);
        store::admin::update_user(&mut db, &ctx.actor, &now, &id, input)?
    };
    idem_save(&state, &headers, StatusCode::OK, &out)?;
    Ok((StatusCode::OK, Json(out)))
}

pub async fn delete_user(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let ctx = guard(&state, &headers)?;
    if let Some((status, body)) = idem_lookup(&state, &headers)? {
        return Ok((status, Json(body)));
    }
    let id = Id::from_str_checked(&id)?;
    let now = state.now();
    let out = {
        let mut db = lock(&state);
        store::admin::delete_user(&mut db, &ctx.actor, &now, &id)?
    };
    idem_save(&state, &headers, StatusCode::OK, &out)?;
    Ok((StatusCode::OK, Json(out)))
}

#[derive(Debug, Deserialize)]
struct StatusBody {
    status: String,
}

pub async fn set_status(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let ctx = guard(&state, &headers)?;
    if let Some((status, body)) = idem_lookup(&state, &headers)? {
        return Ok((status, Json(body)));
    }
    let req: StatusBody = parse_json(parse_body_bytes(&body)?)?;
    let id = Id::from_str_checked(&id)?;
    let now = state.now();
    let out = {
        let mut db = lock(&state);
        store::admin::set_user_status(&mut db, &ctx.actor, &now, &id, &req.status)?
    };
    idem_save(&state, &headers, StatusCode::OK, &out)?;
    Ok((StatusCode::OK, Json(out)))
}

pub async fn reset_password(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    _body: Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let ctx = guard(&state, &headers)?;
    if let Some((status, body)) = idem_lookup(&state, &headers)? {
        return Ok((status, Json(body)));
    }
    let id = Id::from_str_checked(&id)?;
    let now = state.now();
    let out = {
        let mut db = lock(&state);
        store::admin::reset_password(&mut db, &ctx.actor, &now, &id)?
    };
    idem_save(&state, &headers, StatusCode::OK, &out)?;
    Ok((StatusCode::OK, Json(out)))
}

pub async fn unlock_user(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    _body: Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let ctx = guard(&state, &headers)?;
    if let Some((status, body)) = idem_lookup(&state, &headers)? {
        return Ok((status, Json(body)));
    }
    let id = Id::from_str_checked(&id)?;
    let now = state.now();
    let out = {
        let mut db = lock(&state);
        store::admin::unlock_user(&mut db, &ctx.actor, &now, &id)?
    };
    idem_save(&state, &headers, StatusCode::OK, &out)?;
    Ok((StatusCode::OK, Json(out)))
}

pub async fn revoke_sessions(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let ctx = guard(&state, &headers)?;
    if let Some((status, body)) = idem_lookup(&state, &headers)? {
        return Ok((status, Json(body)));
    }
    let input: store::admin::RevokeSessionsInput = parse_json(parse_body_bytes(&body)?)?;
    let id = Id::from_str_checked(&id)?;
    let now = state.now();
    let out = {
        let mut db = lock(&state);
        store::admin::revoke_sessions(&mut db, &ctx.actor, &now, &id, input)?
    };
    idem_save(&state, &headers, StatusCode::OK, &out)?;
    Ok((StatusCode::OK, Json(out)))
}

pub async fn revoke_device(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path((id, device_id)): Path<(String, String)>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let ctx = guard(&state, &headers)?;
    if let Some((status, body)) = idem_lookup(&state, &headers)? {
        return Ok((status, Json(body)));
    }
    let id = Id::from_str_checked(&id)?;
    let now = state.now();
    let out = {
        let mut db = lock(&state);
        store::admin::revoke_device(&mut db, &ctx.actor, &now, &id, &device_id)?
    };
    idem_save(&state, &headers, StatusCode::OK, &out)?;
    Ok((StatusCode::OK, Json(out)))
}

// ---------------------------------------------------------------------------
// teams
// ---------------------------------------------------------------------------

pub async fn list_teams(
    State(state): State<ServerState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    guard(&state, &headers)?;
    let db = lock(&state);
    Ok(Json(store::admin::list_teams(db.conn())?))
}

pub async fn create_team(
    State(state): State<ServerState>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let ctx = guard(&state, &headers)?;
    if let Some((status, body)) = idem_lookup(&state, &headers)? {
        return Ok((status, Json(body)));
    }
    let input: store::admin::CreateTeamInput = parse_json(parse_body_bytes(&body)?)?;
    let now = state.now();
    let out = {
        let mut db = lock(&state);
        store::admin::create_team(&mut db, &ctx.actor, &now, input)?
    };
    idem_save(&state, &headers, StatusCode::CREATED, &out)?;
    Ok((StatusCode::CREATED, Json(out)))
}

pub async fn update_team(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let ctx = guard(&state, &headers)?;
    if let Some((status, body)) = idem_lookup(&state, &headers)? {
        return Ok((status, Json(body)));
    }
    let id = Id::from_str_checked(&id)?;
    let input: store::admin::UpdateTeamInput = parse_json(parse_body_bytes(&body)?)?;
    let now = state.now();
    let out = {
        let mut db = lock(&state);
        store::admin::update_team(&mut db, &ctx.actor, &now, &id, input)?
    };
    idem_save(&state, &headers, StatusCode::OK, &out)?;
    Ok((StatusCode::OK, Json(out)))
}

// ---------------------------------------------------------------------------
// roles（只读）
// ---------------------------------------------------------------------------

pub async fn list_roles(
    State(state): State<ServerState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    guard(&state, &headers)?;
    let db = lock(&state);
    Ok(Json(store::admin::list_roles(db.conn())?))
}

// ---------------------------------------------------------------------------
// audit
// ---------------------------------------------------------------------------

fn audit_query(q: &HashMap<String, String>) -> ApiResult<store::admin::AuditQuery> {
    let limit = match q.get("limit") {
        Some(raw) => Some(raw.trim().parse::<i64>().map_err(|_| {
            reason_error(ErrorCode::Validation, "limit 必须是整数", "E_VALIDATION")
        })?),
        None => None,
    };
    Ok(store::admin::AuditQuery {
        actor_id: q.get("actor_id").cloned(),
        action: q.get("action").cloned(),
        entity_type: q.get("entity_type").cloned(),
        from: q.get("from").cloned(),
        to: q.get("to").cloned(),
        limit,
        cursor: q.get("cursor").cloned(),
    })
}

pub async fn list_audit(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    guard(&state, &headers)?;
    let query = audit_query(&q)?;
    let db = lock(&state);
    Ok(Json(store::admin::list_audit(db.conn(), &query)?))
}
