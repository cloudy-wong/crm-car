use crate::admin;
use crate::auth::{self, AuthContext};
use crate::error::{ApiError, ApiResult};
use crate::state::{ReadGuard, ServerState};
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use crm_core::foundation::{Currency, Id, Result as CoreResult};
use crm_core::models::*;
use crm_core::rules;
use crm_core::store::{self, Db};
use crm_core::sync;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, MutexGuard};

fn lock(state: &ServerState) -> ApiResult<MutexGuard<'_, Db>> {
    state.write()
}

async fn read(state: &ServerState) -> ApiResult<ReadGuard<'_>> {
    state.read().await
}

fn auth(state: &ServerState, headers: &HeaderMap) -> ApiResult<AuthContext> {
    auth::authenticate(state, headers)
}

fn team_path_of(db: &Db, team_id: &Id) -> CoreResult<String> {
    store::team_path(db.conn(), team_id)
}

fn masked_account(db: &Db, actor: &Actor, account: &Account) -> Value {
    let path = team_path_of(db, &account.team_id).unwrap_or_else(|_| "/".into());
    let mut value = serde_json::to_value(account).unwrap_or_else(|_| json!({}));
    value = rules::mask_entity_json("account", value, actor, &account.owner_id, &path);
    attach_custom_values(db, actor, "account", &account.id, &mut value);
    value
}

fn masked_opportunity(db: &Db, actor: &Actor, opp: &Opportunity) -> Value {
    let path = team_path_of(db, &opp.team_id).unwrap_or_else(|_| "/".into());
    let mut value = serde_json::to_value(opp).unwrap_or_else(|_| json!({}));
    value = rules::mask_entity_json("opportunity", value, actor, &opp.owner_id, &path);
    attach_custom_values(db, actor, "opportunity", &opp.id, &mut value);
    value
}

/// 列表/详情附上当前角色可见的自定义字段值（扁平列 + custom_values 映射）。
fn attach_custom_values(db: &Db, actor: &Actor, entity: &str, id: &Id, value: &mut Value) {
    if let Ok(map) = store::custom_values_for(db.conn(), actor, entity, id) {
        if let Some(obj) = value.as_object_mut() {
            for (k, v) in &map {
                obj.entry(k.clone()).or_insert_with(|| v.clone());
            }
            obj.insert("custom_values".into(), Value::Object(map));
        }
    }
}

fn masked_contract(
    account_owner: &Id,
    actor: &Actor,
    team_path: &str,
    contract: &Contract,
) -> Value {
    let value = serde_json::to_value(contract).unwrap_or_else(|_| json!({}));
    rules::mask_entity_json("contract", value, actor, account_owner, team_path)
}

pub fn router(state: ServerState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/auth/login", post(login))
        .route("/auth/refresh", post(refresh))
        .route("/auth/logout", post(logout))
        .route("/auth/change-password", post(change_password))
        .route("/auth/me", get(me))
        .route("/accounts", get(list_accounts).post(create_account))
        .route("/search", get(search))
        .route(
            "/accounts/:id",
            get(get_account)
                .patch(update_account)
                .delete(delete_account),
        )
        .route("/accounts/:id/transfer", post(transfer_account))
        .route("/accounts/:id/owner", patch(transfer_account_owner))
        .route("/accounts/merge", post(merge_accounts))
        .route("/accounts/merge/:id/undo", post(undo_merge))
        .route(
            "/opportunities",
            get(list_opportunities).post(create_opportunity),
        )
        .route("/opportunities/:id", get(get_opportunity))
        .route(
            "/opportunities/:id/transition",
            post(transition_opportunity),
        )
        .route(
            "/opportunities/:id/owner",
            patch(transfer_opportunity_owner),
        )
        .route("/opportunities/:id/undo-win", post(undo_win))
        .route("/contracts", get(list_contracts).post(create_contract))
        .route("/contracts/:id", get(get_contract))
        .route("/contracts/:id/lines", patch(replace_contract_lines))
        .route("/contracts/:id/transition", post(transition_contract))
        .route("/contracts/:id/owner", patch(transfer_contract_owner))
        .route(
            "/contracts/:id/opportunity",
            post(link_contract_opportunity),
        )
        .route("/tasks", get(list_tasks).post(create_task))
        .route("/tasks/:id/transition", post(transition_task))
        .route("/tasks/:id/owner", patch(transfer_task_owner))
        .route(
            "/custom-fields",
            get(list_custom_fields).post(define_custom_field),
        )
        .route(
            "/custom-fields/:id",
            axum::routing::delete(delete_custom_field),
        )
        .route("/custom-fields/:id/values", post(set_custom_value))
        .route("/views", get(list_views).post(create_view))
        .route("/views/:id", patch(update_view))
        .route("/batch", post(run_batch))
        .route("/import/preview", post(import_preview))
        .route("/import/:id/commit", post(import_commit))
        .route("/import/:id/errors.csv", get(import_errors))
        .route("/export/accounts.csv", get(export_accounts))
        .route("/export/accounts.xlsx", get(export_accounts_xlsx))
        .route("/metrics", get(metrics))
        .route("/charts/:code", get(chart))
        .route("/sync/devices", post(register_device))
        .route("/sync/changes", get(pull_changes).post(push_changes))
        .route("/sync/status", get(sync_status))
        .route("/sync/rejected", get(list_rejected))
        .route(
            "/sync/rejected/:entity/:entity_id/retry",
            post(retry_rejected),
        )
        .route(
            "/sync/rejected/:entity/:entity_id/discard",
            post(discard_rejected),
        )
        .route("/sync/identity", get(sync_identity))
        .route("/conflicts", get(list_conflicts))
        .route("/conflicts/:id/resolve", post(resolve_conflict))
        .route("/blob", post(upload_blob))
        .route("/blob/:id", get(download_blob))
        // S9.B2 附件协议（服务端权限/审计/GC/元数据下行）
        .route("/blobs/init", post(crate::attachments::init))
        .route(
            "/blobs/uploads/:id",
            get(crate::attachments::upload_status).delete(crate::attachments::cancel_upload),
        )
        .route(
            "/blobs/uploads/:id/chunks/:idx",
            axum::routing::put(crate::attachments::put_chunk).layer(
                axum::extract::DefaultBodyLimit::max(
                    crm_core::crypto::BLOB_CHUNK_SIZE as usize + 64,
                ),
            ),
        )
        .route(
            "/blobs/uploads/:id/complete",
            post(crate::attachments::complete),
        )
        .route("/attachments", get(crate::attachments::list))
        .route("/attachments/:id", delete(crate::attachments::delete_ref))
        .route("/attachments/:id/content", get(crate::attachments::content))
        .route("/admin/blobs/gc", post(crate::attachments::gc))
        .route("/sync/attachments", get(crate::attachments::sync))
        .route("/tags", get(list_tags))
        .route(
            "/admin/users/:id/permissions",
            patch(update_user_permissions),
        )
        .route(
            "/admin/users",
            get(admin::list_users).post(admin::create_user),
        )
        .route(
            "/admin/users/:id",
            get(admin::get_user)
                .patch(admin::patch_user)
                .delete(admin::delete_user),
        )
        .route("/admin/users/:id/status", post(admin::set_status))
        .route(
            "/admin/users/:id/reset-password",
            post(admin::reset_password),
        )
        .route("/admin/users/:id/unlock", post(admin::unlock_user))
        .route(
            "/admin/users/:id/sessions/revoke",
            post(admin::revoke_sessions),
        )
        .route(
            "/admin/users/:id/devices/:device_id",
            delete(admin::revoke_device),
        )
        .route(
            "/admin/teams",
            get(admin::list_teams).post(admin::create_team),
        )
        .route("/admin/teams/:id", patch(admin::update_team))
        .route("/admin/roles", get(admin::list_roles))
        .route("/admin/audit", get(admin::list_audit))
        .route("/admin/dr/status", get(admin_dr_status))
        .route("/admin/dr/run", post(admin_dr_run))
        .with_state(state)
}

async fn health() -> Json<Value> {
    Json(json!({"ok": true, "service": "crm-server", "protocol": "sync-v1"}))
}

// ---------------------------------------------------------------------------
// auth handlers
// ---------------------------------------------------------------------------

async fn login(
    State(state): State<ServerState>,
    Json(req): Json<auth::LoginRequest>,
) -> ApiResult<Json<Value>> {
    let out = auth::login(&state, req)?;
    Ok(Json(serde_json::to_value(out).unwrap_or(json!({}))))
}

async fn refresh(
    State(state): State<ServerState>,
    Json(req): Json<auth::RefreshRequest>,
) -> ApiResult<Json<Value>> {
    let out = auth::refresh(&state, req)?;
    Ok(Json(serde_json::to_value(out).unwrap_or(json!({}))))
}

async fn logout(State(state): State<ServerState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    auth::logout(&state, &ctx)?;
    Ok(Json(json!({"ok": true})))
}

async fn change_password(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(req): Json<auth::ChangePasswordRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    auth::change_password(&state, &ctx, req)?;
    Ok(Json(json!({"ok": true})))
}

async fn me(State(state): State<ServerState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    let mut body = auth::me(&state, &ctx)?;
    // S9.A3：权限 epoch 同时以 permissions_epoch（既有字段）与 identity_epoch（同值别名）返回；
    // 取 `identity:user:<actor>` ?? `identity:global`，并与既有 permission epoch 取较新值，
    // 保证任一维度变更（角色/团队/状态/manager/字段可见性）后客户端都刷新。
    let epoch = {
        let db = read(&state).await?;
        crate::identity::identity_epoch_for(db.conn(), &ctx.actor.user_id)?
            .max(crm_core::store::cache_epoch(db.conn(), "permission")?)
    };
    if let Some(obj) = body.as_object_mut() {
        obj.insert("permissions_epoch".into(), json!(epoch));
        obj.insert("identity_epoch".into(), json!(epoch));
        // S9.A5：统一权限快照。Web/桌面读同一份，不各自硬编码角色掩码口径。
        obj.insert("permissions".into(), rules::permissions_block(&ctx.actor));
    }
    Ok(Json(body))
}

// ---------------------------------------------------------------------------
// accounts
// ---------------------------------------------------------------------------

async fn list_accounts(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let db = read(&state).await?;
    // 列表页需要一次拿到足够多的行才能做“全选 201 条转后台作业”（R-011）；
    // 默认仍为 200，但允许显式上限，避免无界查询。
    let limit = q
        .get("limit")
        .and_then(|raw| raw.trim().parse::<i64>().ok())
        .unwrap_or(200)
        .clamp(1, 1000);
    let accounts = store::list_accounts(db.conn(), &ctx.actor, limit, 0)?;
    let items: Vec<Value> = accounts
        .iter()
        .map(|a| masked_account(&db, &ctx.actor, a))
        .collect();
    Ok(Json(
        json!({"items": items, "total": items.len(), "limit": limit}),
    ))
}

/// BR-11：服务端关键词搜索（前缀+包含、权重排序、前 50、500ms 降级）。
async fn search(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let query = q.get("q").cloned().unwrap_or_default();
    let limit = q
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(crm_core::search::SEARCH_LIMIT);
    let db = read(&state).await?;
    let out = crm_core::search::search_accounts(
        db.conn(),
        &ctx.actor,
        &query,
        limit,
        crm_core::search::DEGRADE_BUDGET_MS,
    )?;
    let items: Vec<Value> = out
        .items
        .iter()
        .map(|a| masked_account(&db, &ctx.actor, a))
        .collect();
    Ok(Json(json!({
        "query": query,
        "items": items,
        "total": items.len(),
        "degraded": out.degraded,
        "took_ms": out.took_ms,
        "hint": out.hint,
    })))
}

async fn get_account(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let db = read(&state).await?;
    let account = store::get_account(db.conn(), &Id::from_str_checked(&id)?)?;
    let path = team_path_of(&db, &account.team_id)?;
    if !rules::scope_allows(&ctx.actor, &account.owner_id, &path) {
        return Err(ApiError::new(
            crm_core::ErrorCode::Denied,
            "记录不在数据范围内",
        ));
    }
    Ok(Json(masked_account(&db, &ctx.actor, &account)))
}

async fn create_account(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(input): Json<NewAccount>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    match store::create_account(&mut db, &ctx.actor, &now, input)? {
        store::CreateAccountOutcome::Created(account) => Ok(Json(
            json!({"status": "created", "account": masked_account(&db, &ctx.actor, &account)}),
        )),
        store::CreateAccountOutcome::Duplicates(candidates) => Ok(Json(
            json!({"status": "duplicates", "candidates": candidates}),
        )),
    }
}

#[derive(Debug, Deserialize)]
struct UpdateEnvelope {
    patch: AccountPatch,
    #[serde(default)]
    expected_row_version: Option<i64>,
}

async fn update_account(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(raw): Json<Value>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let account_id = Id::from_str_checked(&id)?;
    let mut db = lock(&state)?;
    let now = state.now();
    // S9.A6：普通 upsert 不得自报归属；忽略并写 denied 审计（归属只走 /owner 端点）。
    let forged = owner_forged_keys(&raw);
    let req: UpdateEnvelope = serde_json::from_value(raw)
        .map_err(|e| ApiError::new(crm_core::ErrorCode::Validation, format!("请求体无效：{e}")))?;
    if !forged.is_empty() {
        sync::audit_owner_forge(
            db.conn_mut(),
            &ctx.actor,
            &now,
            "account",
            account_id.as_str(),
            &forged,
        )?;
    }
    let account = store::update_account(
        &mut db,
        &ctx.actor,
        &now,
        &account_id,
        req.patch,
        req.expected_row_version,
    )?;
    Ok(Json(masked_account(&db, &ctx.actor, &account)))
}

fn owner_forged_keys(raw: &Value) -> Vec<String> {
    let mut keys = Vec::new();
    if raw.get("owner_id").is_some() {
        keys.push("owner_id".to_string());
    }
    if raw.get("team_id").is_some() {
        keys.push("team_id".to_string());
    }
    if let Some(patch) = raw.get("patch").and_then(|v| v.as_object()) {
        for key in ["owner_id", "team_id"] {
            if patch.contains_key(key) {
                keys.push(key.to_string());
            }
        }
    }
    keys.sort();
    keys.dedup();
    keys
}

async fn delete_account(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    store::delete_account(&mut db, &ctx.actor, &now, &Id::from_str_checked(&id)?)?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Debug, Deserialize)]
struct TransferRequest {
    target_user_id: Id,
    #[serde(default)]
    transfer_opportunities: bool,
}

async fn transfer_account(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<TransferRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let account = store::transfer_account(
        &mut db,
        &ctx.actor,
        &now,
        &Id::from_str_checked(&id)?,
        &req.target_user_id,
        req.transfer_opportunities,
    )?;
    Ok(Json(masked_account(&db, &ctx.actor, &account)))
}

#[derive(Debug, Deserialize)]
struct OwnerTransferRequest {
    owner_id: Id,
    #[serde(default)]
    team_id: Option<Id>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    base_row_version: Option<i64>,
}

fn transfer_response(db: &Db, actor: &Actor, entity: &str, row: Value) -> CoreResult<Value> {
    match entity {
        "account" => {
            let account: Account = serde_json::from_value(row)
                .map_err(|e| crm_core::AppError::internal(format!("客户序列化失败：{e}")))?;
            Ok(masked_account(db, actor, &account))
        }
        "opportunity" => {
            let id =
                Id::from_str_checked(row.get("id").and_then(|v| v.as_str()).unwrap_or_default())?;
            let opp = store::get_opportunity(db.conn(), &id)?;
            Ok(masked_opportunity(db, actor, &opp))
        }
        "contract" => {
            let id =
                Id::from_str_checked(row.get("id").and_then(|v| v.as_str()).unwrap_or_default())?;
            let contract = store::get_contract(db.conn(), &id)?;
            let (owner, team): (String, String) = db.conn().query_row(
                "SELECT owner_id, team_id FROM account WHERE id=?1",
                [contract.account_id.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let owner = Id::from_str_checked(&owner)?;
            let path = team_path_of(db, &Id::from_str_checked(&team)?)?;
            let mut value = masked_contract(&owner, actor, &path, &contract);
            // 合同表本身没有 owner_id/team_id：返回继承自客户的归属，供 UI 展示。
            if let Some(obj) = value.as_object_mut() {
                obj.insert("owner_id".into(), json!(owner.as_str()));
                obj.insert("team_id".into(), json!(team));
            }
            Ok(value)
        }
        "task" => Ok(row),
        other => Err(crm_core::AppError::validation(format!(
            "不支持转交的实体：{other}"
        ))),
    }
}

fn run_owner_transfer(
    state: &ServerState,
    headers: &HeaderMap,
    entity: &str,
    id: &str,
    req: OwnerTransferRequest,
) -> ApiResult<Json<Value>> {
    let ctx = auth(state, headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let entity_id = Id::from_str_checked(id)?;
    let base_version = req.base_row_version;
    let row = store::transfer_owner(
        &mut db,
        &ctx.actor,
        &now,
        entity,
        &entity_id,
        store::OwnerTransfer {
            owner_id: req.owner_id,
            team_id: req.team_id,
            reason: req.reason,
            base_row_version: base_version,
        },
    )?;
    Ok(Json(transfer_response(&db, &ctx.actor, entity, row)?))
}

async fn transfer_account_owner(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<OwnerTransferRequest>,
) -> ApiResult<Json<Value>> {
    run_owner_transfer(&state, &headers, "account", &id, req)
}

async fn transfer_opportunity_owner(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<OwnerTransferRequest>,
) -> ApiResult<Json<Value>> {
    run_owner_transfer(&state, &headers, "opportunity", &id, req)
}

async fn transfer_contract_owner(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<OwnerTransferRequest>,
) -> ApiResult<Json<Value>> {
    run_owner_transfer(&state, &headers, "contract", &id, req)
}

async fn transfer_task_owner(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<OwnerTransferRequest>,
) -> ApiResult<Json<Value>> {
    run_owner_transfer(&state, &headers, "task", &id, req)
}

#[derive(Debug, Deserialize)]
struct MergeRequest {
    target_id: Id,
    source_ids: Vec<Id>,
    #[serde(default)]
    field_decision: Option<Value>,
}

async fn merge_accounts(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(req): Json<MergeRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let out = store::merge_accounts(
        &mut db,
        &ctx.actor,
        &now,
        &req.target_id,
        &req.source_ids,
        req.field_decision,
    )?;
    Ok(Json(
        json!({"merge_id": out.merge_id.as_str(), "undo_deadline": out.undo_deadline}),
    ))
}

async fn undo_merge(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    store::undo_merge(&mut db, &ctx.actor, &now, &Id::from_str_checked(&id)?)?;
    Ok(Json(json!({"ok": true})))
}

// ---------------------------------------------------------------------------
// opportunities
// ---------------------------------------------------------------------------

async fn list_opportunities(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let db = read(&state).await?;
    let account_id = q
        .get("account_id")
        .map(|s| Id::from_str_checked(s))
        .transpose()?;
    let mut items: Vec<Value> = Vec::new();
    for opp in store::list_opportunities(db.conn(), account_id.as_ref())? {
        let path = team_path_of(&db, &opp.team_id)?;
        if rules::scope_allows(&ctx.actor, &opp.owner_id, &path) {
            items.push(masked_opportunity(&db, &ctx.actor, &opp));
        }
    }
    Ok(Json(json!({"items": items, "total": items.len()})))
}

async fn get_opportunity(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let db = read(&state).await?;
    let opp = store::get_opportunity(db.conn(), &Id::from_str_checked(&id)?)?;
    let path = team_path_of(&db, &opp.team_id)?;
    if !rules::scope_allows(&ctx.actor, &opp.owner_id, &path) {
        return Err(ApiError::new(
            crm_core::ErrorCode::Denied,
            "记录不在数据范围内",
        ));
    }
    Ok(Json(masked_opportunity(&db, &ctx.actor, &opp)))
}

async fn create_opportunity(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(input): Json<NewOpportunity>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let opp = store::create_opportunity(&mut db, &ctx.actor, &now, input)?;
    Ok(Json(masked_opportunity(&db, &ctx.actor, &opp)))
}

#[derive(Debug, Deserialize)]
struct OppTransitionRequest {
    to: OppStage,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    win_loss_reason: Option<String>,
    #[serde(default)]
    waiver_amount: bool,
}

async fn transition_opportunity(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<OppTransitionRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let opp = store::transition_opportunity(
        &mut db,
        &ctx.actor,
        &now,
        &Id::from_str_checked(&id)?,
        store::OpportunityTransition {
            to: req.to,
            reason: req.reason,
            win_loss_reason: req.win_loss_reason,
            waiver_amount: req.waiver_amount,
        },
    )?;
    Ok(Json(masked_opportunity(&db, &ctx.actor, &opp)))
}

async fn undo_win(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<Value>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let reason = req
        .get("reason")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let opp = store::undo_win(
        &mut db,
        &ctx.actor,
        &now,
        &Id::from_str_checked(&id)?,
        reason,
    )?;
    Ok(Json(masked_opportunity(&db, &ctx.actor, &opp)))
}

// ---------------------------------------------------------------------------
// contracts / tasks
// ---------------------------------------------------------------------------

async fn list_contracts(
    State(state): State<ServerState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let db = read(&state).await?;
    let mut stmt = db.conn().prepare(&format!(
        "SELECT {} FROM contract WHERE deleted_at IS NULL ORDER BY updated_at DESC LIMIT 200",
        store::CONTRACT_COLS
    ))?;
    let rows = stmt.query_map([], store::map_contract)?;
    let mut items = Vec::new();
    for row in rows {
        let contract = row?;
        let account = store::get_account(db.conn(), &contract.account_id)?;
        let path = team_path_of(&db, &account.team_id)?;
        if rules::scope_allows(&ctx.actor, &account.owner_id, &path) {
            items.push(masked_contract(
                &account.owner_id,
                &ctx.actor,
                &path,
                &contract,
            ));
        }
    }
    Ok(Json(json!({"items": items, "total": items.len()})))
}

async fn get_contract(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let db = read(&state).await?;
    let contract = store::get_contract(db.conn(), &Id::from_str_checked(&id)?)?;
    let account = store::get_account(db.conn(), &contract.account_id)?;
    let path = team_path_of(&db, &account.team_id)?;
    if !rules::scope_allows(&ctx.actor, &account.owner_id, &path) {
        return Err(ApiError::new(
            crm_core::ErrorCode::Denied,
            "记录不在数据范围内",
        ));
    }
    Ok(Json(masked_contract(
        &account.owner_id,
        &ctx.actor,
        &path,
        &contract,
    )))
}

#[derive(Debug, Deserialize)]
struct NewContractRequest {
    #[serde(default)]
    contract_no: Option<String>,
    title: String,
    account_id: Id,
    #[serde(default)]
    opportunity_id: Option<Id>,
    #[serde(default)]
    amount_cents: i64,
    #[serde(default)]
    currency: Currency,
    sign_date: String,
    #[serde(default)]
    start_date: Option<String>,
    #[serde(default)]
    end_date: Option<String>,
    #[serde(default)]
    payment_terms: Option<String>,
    #[serde(default)]
    lines: Vec<ContractLineInput>,
}

async fn create_contract(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(req): Json<NewContractRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let contract = store::create_contract(
        &mut db,
        &ctx.actor,
        &now,
        store::NewContract {
            contract_no: req.contract_no,
            title: req.title,
            account_id: req.account_id,
            opportunity_id: req.opportunity_id,
            amount_cents: req.amount_cents,
            currency: req.currency,
            sign_date: req.sign_date,
            start_date: req.start_date,
            end_date: req.end_date,
            payment_terms: req.payment_terms,
            lines: req.lines,
        },
    )?;
    Ok(Json(serde_json::to_value(contract).unwrap_or(json!({}))))
}

async fn replace_contract_lines(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<Value>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let lines: Vec<ContractLineInput> =
        serde_json::from_value(req.get("lines").cloned().unwrap_or(json!([])))?;
    let contract = store::replace_contract_lines(
        &mut db,
        &ctx.actor,
        &now,
        &Id::from_str_checked(&id)?,
        lines,
    )?;
    Ok(Json(serde_json::to_value(contract).unwrap_or(json!({}))))
}

#[derive(Debug, Deserialize)]
struct ContractTransitionRequest {
    to: ContractStatus,
    #[serde(default)]
    terminate_reason: Option<String>,
}

async fn transition_contract(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<ContractTransitionRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let contract = store::transition_contract(
        &mut db,
        &ctx.actor,
        &now,
        &Id::from_str_checked(&id)?,
        req.to,
        req.terminate_reason,
    )?;
    Ok(Json(serde_json::to_value(contract).unwrap_or(json!({}))))
}

async fn link_contract_opportunity(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<Value>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let opp = req
        .get("opportunity_id")
        .and_then(|v| v.as_str())
        .map(|s| Id::from_str_checked(s))
        .transpose()?;
    let contract = store::link_contract_opportunity(
        &mut db,
        &ctx.actor,
        &now,
        &Id::from_str_checked(&id)?,
        opp.as_ref(),
    )?;
    Ok(Json(serde_json::to_value(contract).unwrap_or(json!({}))))
}

async fn list_tasks(
    State(state): State<ServerState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let db = read(&state).await?;
    let tasks = store::list_tasks(db.conn(), Some(&ctx.actor.user_id), None)?;
    Ok(Json(json!({"items": tasks})))
}

#[derive(Debug, Deserialize)]
struct NewTaskRequest {
    title: String,
    due_at: String,
    #[serde(default)]
    remind_at: Option<String>,
    #[serde(default)]
    owner_id: Option<Id>,
    #[serde(default)]
    related_type: Option<RelatedType>,
    #[serde(default)]
    related_id: Option<Id>,
    #[serde(default)]
    rule_key: Option<String>,
}

async fn create_task(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(req): Json<NewTaskRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let owner = req.owner_id.unwrap_or_else(|| ctx.actor.user_id.clone());
    let related_type = req.related_type.unwrap_or(RelatedType::Account);
    let related_id = req
        .related_id
        .ok_or_else(|| ApiError::new(crm_core::ErrorCode::Validation, "related_id 必填"))?;
    let task = store::create_task(
        &mut db,
        &ctx.actor,
        &now,
        &req.title,
        &req.due_at,
        req.remind_at.as_deref(),
        &owner,
        related_type,
        &related_id,
        req.rule_key.as_deref(),
    )?;
    Ok(Json(serde_json::to_value(task).unwrap_or(json!({}))))
}

#[derive(Debug, Deserialize)]
struct TaskTransitionRequest {
    to: TaskStatus,
}

async fn transition_task(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<TaskTransitionRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let task = store::transition_task(
        &mut db,
        &ctx.actor,
        &now,
        &Id::from_str_checked(&id)?,
        req.to,
    )?;
    Ok(Json(serde_json::to_value(task).unwrap_or(json!({}))))
}

// ---------------------------------------------------------------------------
// custom fields / views / batch
// ---------------------------------------------------------------------------

async fn list_custom_fields(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    let db = read(&state).await?;
    let entity = q
        .get("entity_type")
        .map(|s| s.as_str())
        .unwrap_or("account");
    let mut items = store::list_custom_fields(db.conn(), entity)?;
    items.retain(|f| {
        f.visible_roles.iter().any(|r| r == ctx.actor.role.as_str()) || ctx.actor.is_admin()
    });
    Ok(Json(json!({"items": items})))
}

#[derive(Debug, Deserialize)]
struct NewCustomFieldRequest {
    entity_type: String,
    field_key: String,
    label: String,
    data_type: CustomDataType,
    #[serde(default)]
    enum_options: Option<Vec<String>>,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    max_len: Option<i32>,
    #[serde(default)]
    visible_roles: Option<Vec<String>>,
    #[serde(default)]
    editable_roles: Option<Vec<String>>,
    #[serde(default)]
    indexed: bool,
}

async fn define_custom_field(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(req): Json<NewCustomFieldRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let def = store::define_custom_field(
        &mut db,
        &ctx.actor,
        &now,
        store::NewCustomField {
            entity_type: req.entity_type,
            field_key: req.field_key,
            label: req.label,
            data_type: req.data_type,
            enum_options: req.enum_options,
            required: req.required,
            max_len: req.max_len,
            visible_roles: req.visible_roles,
            editable_roles: req.editable_roles,
            indexed: req.indexed,
        },
    )?;
    Ok(Json(serde_json::to_value(def).unwrap_or(json!({}))))
}

async fn delete_custom_field(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    store::delete_custom_field(&mut db, &ctx.actor, &now, &Id::from_str_checked(&id)?)?;
    Ok(Json(json!({"ok": true, "invalidated_views": true})))
}

async fn set_custom_value(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<Value>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let entity_id = req
        .get("entity_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError::new(crm_core::ErrorCode::Validation, "entity_id 必填"))?;
    let value = req.get("value").cloned().unwrap_or(Value::Null);
    let out = store::set_custom_value(
        &mut db,
        &ctx.actor,
        &now,
        &Id::from_str_checked(&id)?,
        &Id::from_str_checked(entity_id)?,
        value,
    )?;
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
struct NewViewRequest {
    name: String,
    entity_type: String,
    scope: ViewScope,
    filter: Value,
    #[serde(default)]
    sort: Value,
    columns: Value,
}

async fn list_views(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let db = read(&state).await?;
    let mut items = store::list_saved_views(db.conn(), &ctx.actor)?;
    if let Some(entity) = q.get("entity_type") {
        items.retain(|v| &v.entity_type == entity);
    }
    Ok(Json(json!({"items": items})))
}

async fn create_view(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(req): Json<NewViewRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let view = store::create_saved_view(
        &mut db,
        &ctx.actor,
        &now,
        &req.name,
        &req.entity_type,
        req.scope,
        req.filter,
        req.sort,
        req.columns,
    )?;
    Ok(Json(serde_json::to_value(view).unwrap_or(json!({}))))
}

async fn update_view(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<Value>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let view = store::update_saved_view(
        &mut db,
        &ctx.actor,
        &now,
        &Id::from_str_checked(&id)?,
        req.get("filter").cloned(),
        req.get("sort").cloned(),
        req.get("columns").cloned(),
    )?;
    Ok(Json(serde_json::to_value(view).unwrap_or(json!({}))))
}

#[derive(Debug, Deserialize)]
struct BatchRequest {
    ids: Vec<Id>,
    action: store::BatchAction,
}

async fn run_batch(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(req): Json<BatchRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let out = store::run_batch(&mut db, &ctx.actor, &now, &req.ids, req.action)?;
    Ok(Json(serde_json::to_value(out).unwrap_or(json!({}))))
}

// ---------------------------------------------------------------------------
// import / export / metrics
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct ImportPreviewRequest {
    file_name: String,
    file_hash: String,
    entity_type: String,
    csv_base64: String,
    mapping: Value,
    #[serde(default = "default_strategy")]
    dup_strategy: DupStrategy,
}

fn default_strategy() -> DupStrategy {
    DupStrategy::Skip
}

fn decode_base64(raw: &str) -> ApiResult<Vec<u8>> {
    // 服务端只接受 base64（避免 multipart 中的路径/文件名进入业务记录）
    base64_decode(raw)
        .map_err(|_| ApiError::new(crm_core::ErrorCode::Validation, "csv_base64 无效"))
}

fn base64_decode(raw: &str) -> std::result::Result<Vec<u8>, ()> {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let mut buf: u32 = 0;
    let mut bits = 0;
    for c in raw
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
    {
        let v = TABLE.iter().position(|t| *t == c).ok_or(())? as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

async fn import_preview(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(req): Json<ImportPreviewRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let bytes = decode_base64(&req.csv_base64)?;
    let mut db = lock(&state)?;
    let now = state.now();
    let out = crm_core::import::preview_import(
        &mut db,
        &ctx.actor,
        &now,
        &req.file_name,
        &req.file_hash,
        &req.entity_type,
        &bytes,
        &req.mapping,
        req.dup_strategy,
    )?;
    Ok(Json(json!({
        "batch_id": out.batch_id.as_str(),
        "total_rows": out.total_rows,
        "ok_rows": out.ok_rows,
        "error_rows": out.error_rows,
        "errors": out.errors,
        "reused_mapping": out.reused_mapping,
        "aborted": out.aborted,
        "message": out.message,
    })))
}

async fn import_commit(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<Value>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let bytes = decode_base64(req.get("csv_base64").and_then(|v| v.as_str()).unwrap_or(""))?;
    let mut db = lock(&state)?;
    let now = state.now();
    let out = crm_core::import::commit_import(
        &mut db,
        &ctx.actor,
        &now,
        &Id::from_str_checked(&id)?,
        &bytes,
    )?;
    Ok(Json(out))
}

/// BR-09 错误回流：errors.csv（原始行 + error_code + 建议值），带 UTF-8 BOM 便于 Excel。
async fn import_errors(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let db = read(&state).await?;
    let csv = crm_core::import::errors_csv(&db, &Id::from_str_checked(&id)?)?;
    let mut body = vec![0xEF, 0xBB, 0xBF];
    body.extend_from_slice(&csv);
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"import-errors.csv\"",
            ),
        ],
        body,
    )
        .into_response())
}

async fn export_accounts(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Response> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let view_id = q
        .get("view_id")
        .ok_or_else(|| ApiError::new(crm_core::ErrorCode::Validation, "view_id 必填"))?;
    let confirmed = q
        .get("confirm")
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false);
    let include_attachments = q
        .get("include_attachments")
        .map(|v| v == "1")
        .unwrap_or(false);
    let csv = crate::export::export_accounts_csv(
        &mut db,
        &ctx.actor,
        &Id::from_str_checked(view_id)?,
        confirmed,
        include_attachments,
    )?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"accounts.csv\"",
            ),
        ],
        csv,
    )
        .into_response())
}

async fn export_accounts_xlsx(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Response> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let view_id = q
        .get("view_id")
        .ok_or_else(|| ApiError::new(crm_core::ErrorCode::Validation, "view_id 必填"))?;
    let confirmed = q
        .get("confirm")
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false);
    let include_attachments = q
        .get("include_attachments")
        .map(|v| v == "1")
        .unwrap_or(false);
    let xlsx = crate::export::export_accounts_xlsx(
        &mut db,
        &ctx.actor,
        &Id::from_str_checked(view_id)?,
        confirmed,
        include_attachments,
    )?;
    let content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"accounts.xlsx\"",
            ),
        ],
        xlsx,
    )
        .into_response())
}

async fn metrics(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    let db = read(&state).await?;
    let start = q
        .get("start")
        .cloned()
        .unwrap_or_else(|| "2026-01-01T00:00:00Z".into());
    let end = q
        .get("end")
        .cloned()
        .unwrap_or_else(|| "2026-12-31T23:59:59Z".into());
    let now_secs = state.clock.now().timestamp();
    let value = {
        let mut cache = state.metrics_cache.lock().expect("metrics cache mutex");
        cache.get_or_compute(db.conn(), &start, &end, now_secs)?
    };
    let _ = ctx;
    Ok(Json(json!({"metrics": value})))
}

async fn chart(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(code): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let _ctx = auth(&state, &headers)?;
    let db = read(&state).await?;
    let start = q
        .get("start")
        .cloned()
        .unwrap_or_else(|| "2026-01-01T00:00:00Z".into());
    let end = q
        .get("end")
        .cloned()
        .unwrap_or_else(|| "2026-12-31T23:59:59Z".into());
    Ok(Json(crm_core::metrics::chart_data(
        db.conn(),
        &code,
        &start,
        &end,
    )?))
}

// ---------------------------------------------------------------------------
// sync / conflicts
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct DeviceRequest {
    name: String,
    platform: String,
    #[serde(default)]
    device_id: Option<String>,
}

async fn register_device(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(req): Json<DeviceRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    let out = auth::register_device(&state, &ctx, &req.name, &req.platform, req.device_id)?;
    Ok(Json(out))
}

async fn pull_changes(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let since: i64 = q.get("since").and_then(|s| s.parse().ok()).unwrap_or(0);
    let limit: i64 = q.get("limit").and_then(|s| s.parse().ok()).unwrap_or(500);
    let include_own = matches!(
        q.get("include_own").map(String::as_str),
        Some("1") | Some("true")
    );
    let db = read(&state).await?;
    let page = sync::pull_with_own(&db, &ctx.actor, since, limit, include_own)?;
    Ok(Json(
        json!({"changes": page.changes, "next_since": page.next_since, "has_more": page.has_more}),
    ))
}

#[derive(Debug, Deserialize)]
struct PushRequest {
    #[serde(default)]
    base_seq: i64,
    changes: Vec<PushChange>,
}

async fn push_changes(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(req): Json<PushRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    let results = sync::push(&mut db, &ctx.actor, &now, &req.changes)?;
    let _ = req.base_seq;
    Ok(Json(json!({"results": results})))
}

async fn sync_status(
    State(state): State<ServerState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    let db = read(&state).await?;
    let now = state.now();
    Ok(Json(sync::sync_status(&db, &ctx.actor, &now)?))
}

fn ensure_sync_entity(entity: &str) -> ApiResult<()> {
    match entity {
        "account" | "contact" | "opportunity" | "contract" | "task" | "activity" => Ok(()),
        other => Err(ApiError::new(
            crm_core::ErrorCode::Validation,
            format!("不支持的同步实体：{other}"),
        )),
    }
}

async fn list_rejected(
    State(state): State<ServerState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let _ctx = auth(&state, &headers)?;
    let db = read(&state).await?;
    Ok(Json(json!({"items": sync::rejected_items(&db)?})))
}

async fn retry_rejected(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path((entity, entity_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    ensure_sync_entity(&entity)?;
    let db = lock(&state)?;
    let now = state.now();
    sync::retry_rejected(&db, &now, &entity, &entity_id)?;
    Ok(Json(json!({"ok": true})))
}

async fn discard_rejected(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path((entity, entity_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    ensure_sync_entity(&entity)?;
    let mut db = lock(&state)?;
    let now = state.now();
    sync::discard_rejected(&mut db, &ctx.actor, &now, &entity, &entity_id)?;
    Ok(Json(json!({"ok": true})))
}

/// S9.A3：身份下行拉取（任何已登录用户可拉，只读）。
async fn sync_identity(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let _ctx = auth(&state, &headers)?;
    let since: i64 = q.get("since").and_then(|s| s.parse().ok()).unwrap_or(0);
    let db = read(&state).await?;
    Ok(Json(crate::identity::identity_page(&db, since)?))
}

async fn list_conflicts(
    State(state): State<ServerState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    let db = read(&state).await?;
    Ok(Json(
        json!({"items": sync::open_conflicts(&db, &ctx.actor)?}),
    ))
}

#[derive(Debug, Deserialize)]
struct ResolveConflictRequest {
    resolution: String,
    #[serde(default)]
    fields: Option<Map<String, Value>>,
}

async fn resolve_conflict(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<ResolveConflictRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut db = lock(&state)?;
    let now = state.now();
    sync::resolve_conflict(
        &mut db,
        &ctx.actor,
        &now,
        &Id::from_str_checked(&id)?,
        &req.resolution,
        req.fields,
    )?;
    Ok(Json(json!({"ok": true})))
}

// ---------------------------------------------------------------------------
// blobs
// ---------------------------------------------------------------------------

async fn upload_blob(
    State(state): State<ServerState>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let mut entity_type = "account".to_string();
    let mut entity_id: Option<Id> = None;
    let mut is_internal = false;
    let mut file_name = "upload.bin".to_string();
    let mut mime = "application/octet-stream".to_string();
    let mut bytes: Option<Vec<u8>> = None;
    while let Some(field) = multipart.next_field().await.map_err(|e| {
        ApiError::new(
            crm_core::ErrorCode::Validation,
            format!("multipart 解析失败：{e}"),
        )
    })? {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "entity_type" => {
                entity_type = field
                    .text()
                    .await
                    .map_err(|e| ApiError::new(crm_core::ErrorCode::Validation, e.to_string()))?
            }
            "entity_id" => {
                entity_id = Some(Id::from_str_checked(&field.text().await.map_err(|e| {
                    ApiError::new(crm_core::ErrorCode::Validation, e.to_string())
                })?)?)
            }
            "is_internal" => is_internal = field.text().await.unwrap_or_default() == "1",
            "file_name" => file_name = field.text().await.unwrap_or_default(),
            "mime" => mime = field.text().await.unwrap_or_default(),
            "file" => {
                bytes = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|e| ApiError::new(crm_core::ErrorCode::Validation, e.to_string()))?
                        .to_vec(),
                )
            }
            _ => {}
        }
    }
    let bytes =
        bytes.ok_or_else(|| ApiError::new(crm_core::ErrorCode::Validation, "缺少 file 字段"))?;
    let entity_id = entity_id
        .ok_or_else(|| ApiError::new(crm_core::ErrorCode::Validation, "缺少 entity_id"))?;
    // F1：旧 `/blob` 与 `/attachments` 同判（父实体 scope + M6 C + internal admin-only）。
    // 门禁在写库/落盘之前，被拒时不会产生 E15 或 blob 文件，并写 E19 denied。
    let ip = crate::attachments::audit_ip(&headers);
    crate::attachments::legacy_gate_upload(
        &state,
        &ctx.actor,
        &entity_type,
        &entity_id,
        is_internal,
        &ip,
    )
    .await?;
    let now = state.now();
    // 旧 store 行为保持不变（同 hash 去重 / ref_count），s7 用例依赖。
    let meta = {
        let mut db = lock(&state)?;
        store::upload_attachment(
            &mut db,
            state.files.as_ref(),
            &state.key,
            &ctx.actor,
            &now,
            &entity_type,
            &entity_id,
            &file_name,
            &mime,
            &bytes,
            is_internal,
        )?
    };
    // 成功后写 E19 create（entity_id=E15 id）；审计失败 fail-closed 返回 500。
    crate::attachments::legacy_audit_created(
        &state,
        &ctx.actor,
        &meta.id,
        &meta.content_hash,
        &meta.storage_key,
        meta.size_bytes,
        meta.is_internal,
        &ip,
    )?;
    Ok(Json(json!({
        "id": meta.id.as_str(),
        "content_hash": meta.content_hash,
        "storage_key": meta.storage_key,
        "storage_kind": meta.storage_kind,
        "size_bytes": meta.size_bytes,
        "ref_count": meta.ref_count,
    })))
}

async fn download_blob(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    // F1：按 E15 的父实体做 scope + M6 R + internal admin-only；成功先写 E19 export
    // 再取字节（fail-closed），被拒写 E19 denied 后 403。manager/director 读 internal 也 403。
    let id = Id::from_str_checked(&id)?;
    let ip = crate::attachments::audit_ip(&headers);
    let meta = crate::attachments::legacy_gate_download(&state, &ctx.actor, &id, &ip).await?;
    crate::attachments::legacy_audit_export(&state, &ctx.actor, &id, &meta, &ip)?;
    let db = read(&state).await?;
    let bytes = store::download_attachment(&db, state.files.as_ref(), &state.key, &ctx.actor, &id)?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/octet-stream")],
        bytes,
    )
        .into_response())
}

async fn list_tags(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    ctx.require_ready()?;
    let db = read(&state).await?;
    let scope = q.get("scope").cloned().unwrap_or_else(|| "account".into());
    let mut stmt = db.conn().prepare(
        "SELECT id, name, color FROM tag WHERE scope=?1 AND deleted_at IS NULL ORDER BY name",
    )?;
    let items: Vec<Value> = stmt
        .query_map([scope.as_str()], |r| Ok(json!({"id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "color": r.get::<_, String>(2)?})))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(Json(json!({"items": items})))
}

// ---------------------------------------------------------------------------
// 权限变更（R-016）
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct PermissionRequest {
    role_code: RoleCode,
    #[serde(default)]
    field_visibility: Option<Value>,
}

async fn update_user_permissions(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<PermissionRequest>,
) -> ApiResult<Json<Value>> {
    let ctx = auth(&state, &headers)?;
    if !ctx.actor.is_admin() {
        let now = state.now();
        {
            let mut db = lock(&state)?;
            store::admin::audit_access_denied(&mut db, &ctx.actor, &now)?;
        }
        let mut err = ApiError::new(crm_core::ErrorCode::Denied, "仅 admin 可改角色");
        err.0.details = Some(json!({ "reason": "DENIED" }));
        return Err(err);
    }
    ctx.require_ready()?;
    let target = Id::from_str_checked(&id)?;
    let mut db = lock(&state)?;
    let now = state.now();
    store::set_user_role(
        &mut db,
        &ctx.actor,
        &now,
        &target,
        req.role_code,
        req.field_visibility,
    )?;
    Ok(Json(json!({"ok": true, "role": req.role_code.as_str()})))
}

// ---------------------------------------------------------------------------
// S9.B4 容灾：admin-only 状态/触发（只读状态文件与请求文件，不跑备份线程）
// ---------------------------------------------------------------------------

fn dr_guard(state: &ServerState, headers: &HeaderMap) -> ApiResult<AuthContext> {
    let ctx = auth(state, headers)?;
    if !ctx.actor.is_admin() {
        // 状态与配置都不读，避免非 admin 探测 DR 是否存在。
        let mut err = ApiError::new(crm_core::ErrorCode::Denied, "仅 admin 可访问容灾 API");
        err.0.details = Some(json!({ "reason": "E_DR_FORBIDDEN", "code": "DENIED" }));
        return Err(err);
    }
    ctx.require_ready()?;
    Ok(ctx)
}

fn dr_error_api(code: crm_core::ErrorCode, reason: &str, message: impl Into<String>) -> ApiError {
    let mut err = ApiError::new(code, message);
    err.0.details = Some(json!({ "reason": reason }));
    err
}

fn dr_not_configured() -> ApiError {
    dr_error_api(
        crm_core::ErrorCode::Validation,
        "E_DR_NOT_CONFIGURED",
        "容灾未配置（缺 dr.toml/instance_id）",
    )
}

async fn admin_dr_status(
    State(state): State<ServerState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let _ctx = dr_guard(&state, &headers)?;
    if !state.dr.is_configured() {
        return Err(dr_not_configured());
    }
    let data_dir = state.dr_data_dir().ok_or_else(dr_not_configured)?;
    let path = crate::dr::status::status_path(&data_dir);
    let status = crate::dr::status::read_status(&path).map_err(ApiError)?;
    let view = crate::dr::status::view(status, state.clock.now());
    Ok(Json(json!({ "ok": true, "status": view })))
}

async fn admin_dr_run(
    State(state): State<ServerState>,
    headers: HeaderMap,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let ctx = dr_guard(&state, &headers)?;
    if !state.dr.is_configured() {
        return Err(dr_not_configured());
    }
    let data_dir = state.dr_data_dir().ok_or_else(dr_not_configured)?;
    std::fs::create_dir_all(&data_dir).map_err(|e| {
        dr_error_api(
            crm_core::ErrorCode::Internal,
            "E_DR_BACKEND_UNAVAILABLE",
            format!("创建 data 目录失败：{e}"),
        )
    })?;
    let request = data_dir.join("dr-run.request");
    if request.exists() {
        return Err(dr_error_api(
            crm_core::ErrorCode::Conflict,
            "E_DR_RUN_PENDING",
            "已有未消费的备份请求（crm-dr 先删除请求再执行）",
        ));
    }
    // 原子写：同目录 create_new + fsync + rename；不直接在线程内跑备份。
    let tmp = data_dir.join(format!(".dr-run.request.tmp-{}", std::process::id()));
    let payload = serde_json::to_vec_pretty(&json!({
        "schema": 1,
        "requested_at": state.now(),
        "actor_id": ctx.actor.user_id.as_str(),
        "kind": "slot",
    }))
    .unwrap_or_default();
    {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o640);
        }
        let mut file = opts.open(&tmp).map_err(|e| {
            dr_error_api(
                crm_core::ErrorCode::Internal,
                "E_DR_BACKEND_UNAVAILABLE",
                format!("写备份请求失败：{e}"),
            )
        })?;
        file.write_all(&payload)
            .and_then(|_| file.sync_all())
            .map_err(|e| {
                dr_error_api(
                    crm_core::ErrorCode::Internal,
                    "E_DR_BACKEND_UNAVAILABLE",
                    format!("落盘备份请求失败：{e}"),
                )
            })?;
    }
    if let Err(e) = std::fs::rename(&tmp, &request) {
        let _ = std::fs::remove_file(&tmp);
        return Err(dr_error_api(
            crm_core::ErrorCode::Internal,
            "E_DR_BACKEND_UNAVAILABLE",
            format!("提交备份请求失败：{e}"),
        ));
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "ok": true,
            "accepted": true,
            "request": request.display().to_string(),
        })),
    ))
}
