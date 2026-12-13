use crate::error::{ApiError, ApiResult};
use crate::state::ServerState;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::http::HeaderMap;
use crm_core::foundation::sha256_hex;
use crm_core::models::*;
use crm_core::store;
use rand::RngCore;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Argon2id(m=64MB,t=3,p=4)：R-015 口令策略。
pub fn argon2id() -> Argon2<'static> {
    let params = Params::new(64 * 1024, 3, 4, Some(32)).expect("argon2 params");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

pub fn hash_password(password: &str) -> ApiResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    argon2id()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| ApiError::new(crm_core::ErrorCode::Internal, format!("口令哈希失败：{e}")))
}

pub fn verify_password(hash: &str, password: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => argon2id()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

pub fn validate_password_policy(password: &str) -> ApiResult<()> {
    if password.chars().count() < 12 {
        return Err(ApiError::new(
            crm_core::ErrorCode::Validation,
            "密码长度必须 ≥12",
        ));
    }
    Ok(())
}

#[derive(Debug)]
pub struct AuthContext {
    pub actor: Actor,
    pub must_change_pwd: bool,
    pub session_id: String,
    pub kind: &'static str,
}

impl AuthContext {
    pub fn require_ready(&self) -> ApiResult<()> {
        if self.must_change_pwd {
            let mut err = ApiError::new(
                crm_core::ErrorCode::Requirement,
                "首次登录/重置后必须先修改密码",
            );
            err.0.details = Some(json!({"reason": "E_PASSWORD_CHANGE_REQUIRED"}));
            return Err(err);
        }
        Ok(())
    }
}

fn random_token() -> String {
    let mut raw = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw);
    hex::encode(raw)
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let raw = headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    raw.strip_prefix("Bearer ").map(|s| s.trim().to_string())
}

fn now_plus(state: &ServerState, secs: i64) -> String {
    crm_core::foundation::iso(state.clock.now() + chrono::Duration::seconds(secs))
}

/// 认证：先查 access token 会话，再查设备令牌。actor_id 一律取 token，不接受客户端自报。
pub fn authenticate(state: &ServerState, headers: &HeaderMap) -> ApiResult<AuthContext> {
    let token = bearer(headers)
        .ok_or_else(|| ApiError::new(crm_core::ErrorCode::Unauthorized, "缺少 Bearer token"))?;
    let hash = sha256_hex(token.as_bytes());
    let now = state.now();
    let db = state.db.lock().expect("db lock");
    let session: Option<(String, String, String, Option<String>)> = db
        .conn()
        .query_row(
            "SELECT id, user_id, access_expires_at, revoked_at FROM session WHERE access_hash=?1",
            [hash.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    if let Some((session_id, user_id, expires, revoked)) = session {
        if revoked.is_some() {
            let mut err = ApiError::new(crm_core::ErrorCode::Unauthorized, "会话已撤销");
            err.0.details = Some(json!({"reason": "E_SESSION_REVOKED"}));
            return Err(err);
        }
        if expires < now {
            return Err(ApiError::new(
                crm_core::ErrorCode::Unauthorized,
                "access token 已过期，请刷新",
            ));
        }
        let user_id = crm_core::Id::from_str_checked(&user_id)?;
        let user = store::load_user(db.conn(), &user_id)?;
        if user.status != UserStatus::Active {
            return Err(ApiError::new(
                crm_core::ErrorCode::Denied,
                "用户不是 active 状态",
            ));
        }
        let mut actor = store::actor_from_user(&user, "web-session");
        let device: Option<String> = db
            .conn()
            .query_row(
                "SELECT device_id FROM session WHERE id=?1",
                [session_id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(d) = device {
            actor.device_id = d;
        }
        return Ok(AuthContext {
            must_change_pwd: user.must_change_pwd,
            actor,
            session_id,
            kind: "session",
        });
    }

    let device: Option<(String, String, Option<String>)> = db
        .conn()
        .query_row(
            "SELECT id, user_id, revoked_at FROM device WHERE token_hash=?1",
            [hash.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if let Some((device_id, user_id, revoked)) = device {
        if revoked.is_some() {
            let mut err = ApiError::new(crm_core::ErrorCode::Unauthorized, "设备令牌已撤销");
            err.0.details = Some(json!({"reason": "E_SESSION_REVOKED"}));
            return Err(err);
        }
        let user_id = crm_core::Id::from_str_checked(&user_id)?;
        let user = store::load_user(db.conn(), &user_id)?;
        if user.status != UserStatus::Active {
            return Err(ApiError::new(
                crm_core::ErrorCode::Denied,
                "用户不是 active 状态",
            ));
        }
        let actor = store::actor_from_user(&user, &device_id);
        return Ok(AuthContext {
            must_change_pwd: user.must_change_pwd,
            actor,
            session_id: device_id,
            kind: "device",
        });
    }

    Err(ApiError::new(
        crm_core::ErrorCode::Unauthorized,
        "token 无效",
    ))
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub login: String,
    pub password: String,
    #[serde(default)]
    pub device_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
    pub must_change_pwd: bool,
    pub user: Value,
}

pub fn login(state: &ServerState, req: LoginRequest) -> ApiResult<LoginResponse> {
    let now = state.now();
    let mut db = state.db.lock().expect("db lock");
    let found: Option<(String, String, String, Option<String>, String)> = db
        .conn()
        .query_row(
            "SELECT id, password_hash, status, locked_until, display_name FROM user WHERE login=?1 AND deleted_at IS NULL",
            [req.login.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((user_id_raw, password_hash, status, locked_until, display_name)) = found else {
        return Err(ApiError::new(
            crm_core::ErrorCode::Unauthorized,
            "登录名或密码错误",
        ));
    };
    let user_id = crm_core::Id::from_str_checked(&user_id_raw)?;
    let user = store::load_user(db.conn(), &user_id)?;
    if user.status == UserStatus::Disabled {
        return Err(ApiError::new(crm_core::ErrorCode::Denied, "用户已停用"));
    }
    if status == "locked" {
        if let Some(until) = &locked_until {
            if until > &now {
                return Err(ApiError::new(
                    crm_core::ErrorCode::Locked,
                    format!("失败次数过多，锁定至 {until}"),
                ));
            }
        }
    }
    if !verify_password(&password_hash, &req.password) {
        let attempts: i64 = db
            .conn()
            .query_row(
                "SELECT failed_attempts FROM user WHERE id=?1",
                [user_id.as_str()],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let attempts = attempts + 1;
        if attempts >= 5 {
            let until = now_plus(state, 15 * 60);
            db.conn().execute(
                "UPDATE user SET failed_attempts=?2, status='locked', locked_until=?3 WHERE id=?1",
                params![user_id.as_str(), attempts, until],
            )?;
            let actor = store::actor_from_user(&user, "web-session");
            store::audit_event(
                db.conn_mut(),
                &actor,
                AuditAction::LoginFail,
                Some("user"),
                Some(user_id.as_str()),
                json!({"attempts": attempts, "locked_until": until}),
                AuditResult::Error,
                Some("密码错误，触发锁定"),
            )?;
            return Err(ApiError::new(
                crm_core::ErrorCode::Locked,
                "密码错误 5 次，账户锁定 15 分钟",
            ));
        }
        db.conn().execute(
            "UPDATE user SET failed_attempts=?2 WHERE id=?1",
            params![user_id.as_str(), attempts],
        )?;
        let actor = store::actor_from_user(&user, "web-session");
        store::audit_event(
            db.conn_mut(),
            &actor,
            AuditAction::LoginFail,
            Some("user"),
            Some(user_id.as_str()),
            json!({"attempts": attempts}),
            AuditResult::Error,
            Some("密码错误"),
        )?;
        return Err(ApiError::new(
            crm_core::ErrorCode::Unauthorized,
            "登录名或密码错误",
        ));
    }

    let device_id = req
        .device_id
        .clone()
        .unwrap_or_else(|| format!("web-{}", &crm_core::Id::new().as_str()[18..]));
    let access = random_token();
    let refresh = random_token();
    let access_hash = sha256_hex(access.as_bytes());
    let refresh_hash = sha256_hex(refresh.as_bytes());
    let session_id = crm_core::Id::new();
    db.conn().execute(
        "INSERT INTO session (id, user_id, device_id, access_hash, refresh_hash, access_expires_at, refresh_expires_at, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![session_id.as_str(), user_id.as_str(), device_id, access_hash, refresh_hash, now_plus(state, 15 * 60), now_plus(state, 7 * 24 * 3600), now],
    )?;
    db.conn().execute("UPDATE user SET failed_attempts=0, status='active', locked_until=NULL, last_login_at=?2 WHERE id=?1", params![user_id.as_str(), now])?;
    let actor = store::actor_from_user(&user, &device_id);
    store::audit_event(
        db.conn_mut(),
        &actor,
        AuditAction::Login,
        Some("user"),
        Some(user_id.as_str()),
        json!({"device_id": device_id}),
        AuditResult::Success,
        None,
    )?;
    Ok(LoginResponse {
        access_token: access,
        refresh_token: refresh,
        expires_in: 900,
        must_change_pwd: user.must_change_pwd,
        user: json!({
            "id": user.id.as_str(),
            "login": user.login,
            "display_name": display_name,
            "role": user.role_code.as_str(),
            "scope": user.scope.as_str(),
            "team_id": user.team_id.as_str(),
            "locale": user.locale.as_str(),
        }),
    })
}

#[derive(Debug, Deserialize)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

pub fn refresh(state: &ServerState, req: RefreshRequest) -> ApiResult<LoginResponse> {
    let hash = sha256_hex(req.refresh_token.as_bytes());
    let now = state.now();
    let mut db = state.db.lock().expect("db lock");
    let found: Option<(String, String, String, String, Option<String>)> = db
        .conn()
        .query_row(
            "SELECT id, user_id, device_id, refresh_expires_at, revoked_at FROM session WHERE refresh_hash=?1",
            [hash.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((session_id, user_id, device_id, expires, revoked)) = found else {
        return Err(ApiError::new(
            crm_core::ErrorCode::Unauthorized,
            "refresh token 无效",
        ));
    };
    if revoked.is_some() || expires < now {
        return Err(ApiError::new(
            crm_core::ErrorCode::Unauthorized,
            "refresh token 已撤销或过期",
        ));
    }
    let user_id = crm_core::Id::from_str_checked(&user_id)?;
    let user = store::load_user(db.conn(), &user_id)?;
    let access = random_token();
    let refresh_new = random_token();
    let access_hash = sha256_hex(access.as_bytes());
    let refresh_hash = sha256_hex(refresh_new.as_bytes());
    db.conn().execute(
        "UPDATE session SET access_hash=?2, refresh_hash=?3, access_expires_at=?4, refresh_expires_at=?5, last_seen_at=?6 WHERE id=?1",
        params![session_id, access_hash, refresh_hash, now_plus(state, 900), now_plus(state, 7 * 24 * 3600), now],
    )?;
    Ok(LoginResponse {
        access_token: access,
        refresh_token: refresh_new,
        expires_in: 900,
        must_change_pwd: user.must_change_pwd,
        user: json!({"id": user.id.as_str(), "role": user.role_code.as_str(), "scope": user.scope.as_str()}),
    })
}

pub fn logout(state: &ServerState, auth: &AuthContext) -> ApiResult<()> {
    let db = state.db.lock().expect("db lock");
    if auth.kind == "session" {
        db.conn().execute(
            "UPDATE session SET revoked_at=?2 WHERE id=?1",
            params![auth.session_id, state.now()],
        )?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    pub old_password: String,
    pub new_password: String,
}

pub fn change_password(
    state: &ServerState,
    auth: &AuthContext,
    req: ChangePasswordRequest,
) -> ApiResult<()> {
    validate_password_policy(&req.new_password)?;
    let mut db = state.db.lock().expect("db lock");
    let current: String = db
        .conn()
        .query_row(
            "SELECT password_hash FROM user WHERE id=?1",
            [auth.actor.user_id.as_str()],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| ApiError::new(crm_core::ErrorCode::NotFound, "用户不存在"))?;
    if !verify_password(&current, &req.old_password) {
        return Err(ApiError::new(
            crm_core::ErrorCode::Unauthorized,
            "原密码错误",
        ));
    }
    let recent: Vec<String> = {
        let mut stmt = db.conn().prepare("SELECT password_hash FROM password_history WHERE user_id=?1 ORDER BY changed_at DESC LIMIT 3")?;
        let rows = stmt.query_map([auth.actor.user_id.as_str()], |r| r.get(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    if recent.iter().any(|h| verify_password(h, &req.new_password)) {
        return Err(ApiError::new(
            crm_core::ErrorCode::Validation,
            "不可复用最近 3 次密码",
        ));
    }
    let new_hash = hash_password(&req.new_password)?;
    let now = state.now();
    db.conn().execute("UPDATE user SET password_hash=?2, must_change_pwd=0, pwd_changed_at=?3, failed_attempts=0, status='active' WHERE id=?1", params![auth.actor.user_id.as_str(), new_hash, now])?;
    db.conn().execute("INSERT INTO password_history (id, user_id, password_hash, changed_at) VALUES (?1,?2,?3,?4)", params![crm_core::Id::new().as_str(), auth.actor.user_id.as_str(), current, now])?;
    store::audit_event(
        db.conn_mut(),
        &auth.actor,
        AuditAction::PermissionChange,
        Some("user"),
        Some(auth.actor.user_id.as_str()),
        json!({"field": "password"}),
        AuditResult::Success,
        Some("change password"),
    )?;
    Ok(())
}

pub fn register_device(
    state: &ServerState,
    auth: &AuthContext,
    name: &str,
    platform: &str,
    device_id: Option<String>,
) -> ApiResult<Value> {
    let id = match device_id {
        Some(raw) => crm_core::Id::from_str_checked(&raw)?,
        None => crm_core::Id::new(),
    };
    let token = random_token();
    let hash = sha256_hex(token.as_bytes());
    let now = state.now();
    let db = state.db.lock().expect("db lock");
    db.conn().execute(
        "INSERT INTO device (id, user_id, name, platform, token_hash, registered_at) VALUES (?1,?2,?3,?4,?5,?6)",
        params![id.as_str(), auth.actor.user_id.as_str(), name, platform, hash, now],
    )?;
    Ok(json!({"device_id": id.as_str(), "token": token, "platform": platform}))
}

pub fn me(state: &ServerState, auth: &AuthContext) -> ApiResult<Value> {
    let db = state.db.lock().expect("db lock");
    let user = store::load_user(db.conn(), &auth.actor.user_id)?;
    Ok(json!({
        "id": user.id.as_str(),
        "login": user.login,
        "display_name": user.display_name,
        "role": user.role_code.as_str(),
        "scope": user.scope.as_str(),
        "team_id": user.team_id.as_str(),
        "locale": user.locale.as_str(),
        "must_change_pwd": user.must_change_pwd,
        "permissions_epoch": store::cache_epoch(db.conn(), "permission")?,
    }))
}
