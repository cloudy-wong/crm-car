#![allow(dead_code)]

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use crm_core::foundation::Id;
use crm_core::models::*;
use crm_core::testkit::{fixture, test_key, FixtureActors};
use crm_server::auth::{self as server_auth};
use crm_server::state::ServerState;
use http_body_util::BodyExt;
use serde_json::Value;
use std::sync::{Arc, OnceLock};
use tempfile::TempDir;
use tower::ServiceExt;

pub const PASSWORD: &str = "Passw0rd!123";

pub struct Ctx {
    pub router: Router,
    pub state: ServerState,
    pub actors: FixtureActors,
    pub _dir: TempDir,
}

impl Ctx {
    pub fn new() -> Self {
        let (db, dir, actors) = fixture().into_parts();
        let hash = password_hash();
        for id in [
            &actors.admin.user_id,
            &actors.director.user_id,
            &actors.manager.user_id,
            &actors.rep.user_id,
            &actors.rep_b.user_id,
            &actors.viewer.user_id,
        ] {
            db.conn()
                .execute(
                    "UPDATE user SET password_hash=?2, must_change_pwd=0 WHERE id=?1",
                    rusqlite::params![id.as_str(), hash],
                )
                .unwrap();
        }
        let clock = Arc::new(crm_core::FixedClock::new(
            crm_core::foundation::parse_iso(&actors.now).unwrap(),
        ));
        let state = ServerState::new(
            db,
            Arc::new(crm_core::ports::MemoryFiles::new()),
            test_key(),
            clock,
        );
        let router = crm_server::router(state.clone());
        Ctx {
            router,
            state,
            actors,
            _dir: dir,
        }
    }

    pub async fn login(&self, login: &str, password: &str) -> (StatusCode, Value) {
        let (status, body) = self
            .call(
                Method::POST,
                "/auth/login",
                None,
                Some(serde_json::json!({"login": login, "password": password})),
            )
            .await;
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    pub async fn token(&self, login: &str) -> String {
        let (status, body) = self.login(login, PASSWORD).await;
        assert_eq!(status, StatusCode::OK, "login {login}: {body}");
        body["access_token"].as_str().unwrap().to_string()
    }

    pub async fn call(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Vec<u8>) {
        let headers: Vec<(String, String)> = token
            .map(|t| vec![("authorization".to_string(), format!("Bearer {t}"))])
            .unwrap_or_default();
        self.call_with_headers(method, uri, &headers, body).await
    }

    pub async fn call_with_headers(
        &self,
        method: Method,
        uri: &str,
        headers: &[(String, String)],
        body: Option<Value>,
    ) -> (StatusCode, Vec<u8>) {
        let mut builder = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        let body = match body {
            Some(v) => {
                builder = builder.header(header::CONTENT_TYPE, "application/json");
                Body::from(serde_json::to_vec(&v).unwrap())
            }
            None => Body::empty(),
        };
        let res = self
            .router
            .clone()
            .oneshot(builder.body(body).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
        (status, bytes)
    }

    /// 原始字节请求：用于 multipart 附件上传。
    pub async fn call_bytes(
        &self,
        method: Method,
        uri: &str,
        headers: &[(String, String)],
        body: Vec<u8>,
    ) -> (StatusCode, Vec<u8>) {
        let mut builder = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        let res = self
            .router
            .clone()
            .oneshot(builder.body(Body::from(body)).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
        (status, bytes)
    }

    pub async fn json(
        &self,
        method: Method,
        uri: &str,
        token: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let (status, bytes) = self.call(method, uri, Some(token), body).await;
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    pub fn account(&self, actor: &Actor, name: &str, status: AccountStatus) -> Id {
        let db = self.state.db.lock().unwrap();
        let id = Id::new();
        db.conn()
            .execute(
                "INSERT INTO account (id, name, norm_name, industry, status, owner_id, team_id, source, level, depth, created_at, created_by, updated_at, updated_by, row_version, origin_device_id) VALUES (?1,?2,?3,'其他',?4,?5,?6,'自建','C',1,?7,?8,?7,?8,1,?9)",
                rusqlite::params![id.as_str(), name, crm_core::rules::normalize_name(name), status.as_str(), actor.user_id.as_str(), actor.team_id.as_str(), self.actors.now, actor.user_id.as_str(), actor.device_id],
            )
            .unwrap();
        id
    }

    pub fn set_must_change(&self, user: &Id) {
        let db = self.state.db.lock().unwrap();
        db.conn()
            .execute(
                "UPDATE user SET must_change_pwd=1 WHERE id=?1",
                [user.as_str()],
            )
            .unwrap();
    }

    pub fn view(&self, owner: &Id, scope: ViewScope, columns: Value, filter: Value) -> Id {
        let db = self.state.db.lock().unwrap();
        let id = Id::new();
        db.conn()
            .execute(
                "INSERT INTO saved_view (id, name, entity_type, owner_id, scope, filter_json, sort_json, columns_json, is_invalid, created_at, updated_at, created_by, updated_by) VALUES (?1,?2,'account',?3,?4,?5,'{}',?6,0,?7,?7,?3,?3)",
                rusqlite::params![id.as_str(), format!("view-{}", &id.as_str()[20..]), owner.as_str(), scope.as_str(), serde_json::to_string(&filter).unwrap(), serde_json::to_string(&columns).unwrap(), self.actors.now],
            )
            .unwrap();
        id
    }
}

fn password_hash() -> String {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| server_auth::hash_password(PASSWORD).unwrap())
        .clone()
}
