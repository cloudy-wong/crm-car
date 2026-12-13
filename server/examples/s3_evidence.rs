//! S3 同步门禁证据：两个设备客户端（A/B）经 axum 真实路由完成
//! 设备注册 → A 推 → B 拉 → 不相交字段合并 → 同字段冲突 → 墓碑 → 字段裁剪，
//! 并断言 change_id 幂等与 since/seq 分页（limit=2）无重复无漏。
//!
//! 运行：`cargo run -p crm-server --example s3_evidence`
//! 退出码 0 表示全部 PASS；有任何 FAIL 以 2 退出。证据由 scripts/s3_evidence.sh 落盘。

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use crm_core::foundation::{parse_iso, Id};
use crm_core::testkit::{self, fixture, test_key};
use crm_core::FixedClock;
use crm_server::auth;
use crm_server::state::ServerState;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

const PASSWORD: &str = "Passw0rd!123";
const TAX_FULL: &str = "91310000123456789X";
const TAX_MASKED: &str = "********789X";

struct Device {
    id: String,
    token: String,
}

struct Client {
    router: Router,
    token: String,
}

impl Client {
    fn new(router: &Router, token: String) -> Self {
        Self {
            router: router.clone(),
            token,
        }
    }

    async fn get(&self, uri: &str) -> (StatusCode, Value) {
        call(&self.router, Some(&self.token), Method::GET, uri, None).await
    }

    async fn post(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        call(
            &self.router,
            Some(&self.token),
            Method::POST,
            uri,
            Some(body),
        )
        .await
    }

    async fn pull(&self, since: i64, limit: i64) -> Value {
        let (status, body) = self
            .get(&format!("/sync/changes?since={since}&limit={limit}"))
            .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "pull since={since} limit={limit}: {body}"
        );
        body
    }

    async fn push(&self, change: &Value) -> Value {
        let (status, body) = self
            .post("/sync/changes", json!({"base_seq": 0, "changes": [change]}))
            .await;
        assert_eq!(status, StatusCode::OK, "push: {body}");
        body["results"][0].clone()
    }
}

async fn call(
    router: &Router,
    token: Option<&str>,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let body = match body {
        Some(value) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(serde_json::to_vec(&value).unwrap())
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

async fn login(router: &Router, account: &str) -> String {
    let (status, body) = call(
        router,
        None,
        Method::POST,
        "/auth/login",
        Some(json!({"login": account, "password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "登录 {account} 失败：{body}");
    body["access_token"]
        .as_str()
        .expect("access_token")
        .to_string()
}

async fn register(router: &Router, token: &str, name: &str, platform: &str) -> Device {
    let (status, body) = call(
        router,
        Some(token),
        Method::POST,
        "/sync/devices",
        Some(json!({"name": name, "platform": platform})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "设备注册失败：{body}");
    Device {
        id: body["device_id"].as_str().expect("device_id").to_string(),
        token: body["token"].as_str().expect("token").to_string(),
    }
}

struct Report {
    pass: usize,
    fail: usize,
}

impl Report {
    fn new() -> Self {
        Self { pass: 0, fail: 0 }
    }

    fn check(&mut self, name: &str, ok: bool, detail: impl AsRef<str>) {
        if ok {
            self.pass += 1;
            println!("PASS {name}｜{}", detail.as_ref());
        } else {
            self.fail += 1;
            println!("FAIL {name}｜{}", detail.as_ref());
        }
    }

    fn eq<T: PartialEq + std::fmt::Debug>(&mut self, name: &str, actual: &T, expected: &T) {
        self.check(
            name,
            actual == expected,
            format!("实际={actual:?} 期望={expected:?}"),
        );
    }
}

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(|v| v.as_str()).unwrap_or("")
}

fn fields<'a>(change: &'a Value) -> &'a Value {
    change.get("fields").unwrap_or(&Value::Null)
}

fn find_change<'a>(page: &'a Value, entity_id: &str, op: Option<&str>) -> Option<&'a Value> {
    page["changes"].as_array()?.iter().rev().find(|c| {
        str_of(c, "entity_id") == entity_id
            && op.map(|want| str_of(c, "op") == want).unwrap_or(true)
    })
}

fn account_row(state: &ServerState, id: &str) -> Value {
    let db = state.db.lock().unwrap();
    crm_core::store::row_to_json(db.conn(), "account", id)
        .unwrap()
        .unwrap_or(Value::Null)
}

fn count(state: &ServerState, sql: &str) -> i64 {
    let db = state.db.lock().unwrap();
    db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

fn change_count(state: &ServerState) -> i64 {
    count(state, "SELECT COUNT(*) FROM change_log")
}

fn conflict_count(state: &ServerState) -> i64 {
    count(state, "SELECT COUNT(*) FROM conflict")
}

#[tokio::main]
async fn main() {
    let mut fx = fixture();
    let hash = auth::hash_password(PASSWORD).expect("hash");
    let users = [
        fx.admin.user_id.clone(),
        fx.manager.user_id.clone(),
        fx.rep.user_id.clone(),
        fx.viewer.user_id.clone(),
    ];
    for user in &users {
        testkit::set_password(&mut fx, user, &hash).expect("password");
    }
    let (db, _dir, actors) = fx.into_parts();
    let clock = Arc::new(FixedClock::new(parse_iso(&actors.now).unwrap()));
    let state = ServerState::new(
        db,
        Arc::new(crm_core::ports::MemoryFiles::new()),
        test_key(),
        clock,
    );
    let router = crm_server::router(state.clone());
    let mut r = Report::new();

    println!("# S3 双客户端同步演练（axum 真实路由，两位设备客户端 + 三种角色观察者）");
    println!("- 固定时钟：{}", actors.now);
    println!("- 初始 change_log 行数：{}", change_count(&state));

    // ---------------------------------------------------------------- 1 设备注册
    let manager_session = login(&router, "manager").await;
    let rep_session = login(&router, "rep").await;
    let viewer_session = login(&router, "viewer").await;
    let a = register(&router, &manager_session, "Arch 桌面 A", "linux").await;
    let b = register(&router, &manager_session, "Web 浏览器 B", "web").await;
    r.check(
        "设备注册-A/B 均返回 26 位 ULID 与 64 位 token",
        a.id.len() == 26
            && b.id.len() == 26
            && a.token.len() == 64
            && b.token.len() == 64
            && a.id != b.id,
        format!(
            "A={} B={} token_len={}/{}",
            a.id,
            b.id,
            a.token.len(),
            b.token.len()
        ),
    );

    let client_a = Client::new(&router, a.token.clone());
    let client_b = Client::new(&router, b.token.clone());
    let (status, me_a) = client_a.get("/auth/me").await;
    let (status_b, status_body) = client_b.get("/sync/status").await;
    r.check(
        "设备令牌绑定 user（A 的 /auth/me 为 manager）",
        status == StatusCode::OK && str_of(&me_a, "login") == "manager",
        format!("status={status} login={}", str_of(&me_a, "login")),
    );
    r.check(
        "设备令牌可访问 /sync/status",
        status_b == StatusCode::OK
            && str_of(&status_body, "user") == actors.manager.user_id.as_str(),
        format!("status={status_b} body={status_body}"),
    );

    // ---------------------------------------------------------------- 2 A 推：离线创建
    let account_id = Id::new();
    let create_change = json!({
        "change_id": Id::new().as_str(),
        "entity": "account",
        "entity_id": account_id.as_str(),
        "op": "upsert",
        "base_row_version": 0,
        "fields": {
            "name": "S3双端客户",
            "short_name": "双端",
            "domain": "s3.example.com",
            "tax_no": TAX_FULL,
            "industry": "信息技术",
            "scale": "51-200",
            "province": "上海",
            "city": "上海",
            "phone": "13800000001",
            "email": "sync@example.com",
            "address": "上海市浦东新区世纪大道 100 号",
            "source": "展会",
            "level": "B",
            "internal_note": "内部备注-S3"
        },
        "base_fields": {}
    });
    let created = client_a.push(&create_change).await;
    r.check(
        "A 推离线创建：applied / row_version=1",
        str_of(&created, "status") == "applied" && created["row_version"].as_i64() == Some(1),
        format!("{created}"),
    );
    r.eq("创建后 change_log 行数=1", &change_count(&state), &1);
    let row = account_row(&state, account_id.as_str());
    r.check(
        "服务端保留客户端 ULID 并落全量字段（非只 name/phone）",
        str_of(&row, "id") == account_id.as_str()
            && str_of(&row, "address").contains("世纪大道")
            && str_of(&row, "source") == "展会"
            && str_of(&row, "internal_note") == "内部备注-S3",
        format!(
            "id={} source={} address={}",
            str_of(&row, "id"),
            str_of(&row, "source"),
            str_of(&row, "address")
        ),
    );

    // ---------------------------------------------------------------- 3 B 拉
    let page_b = client_b.pull(0, 500).await;
    let pulled =
        find_change(&page_b, account_id.as_str(), Some("upsert")).expect("B 应拉到 A 推的创建");
    r.check(
        "B 拉：看到 A 的创建且字段完整（含地址/来源/内部备注）",
        str_of(fields(pulled), "name") == "S3双端客户"
            && str_of(fields(pulled), "address").contains("世纪大道")
            && str_of(fields(pulled), "source") == "展会"
            && str_of(fields(pulled), "internal_note") == "内部备注-S3",
        format!(
            "seq={} fields.name={} fields.source={}",
            pulled["seq"],
            str_of(fields(pulled), "name"),
            str_of(fields(pulled), "source")
        ),
    );
    r.check(
        "B 拉：change 记录的 device_id 为来源设备 A（非当前设备）",
        str_of(pulled, "device_id") == a.id,
        format!("实际={} 期望={}", str_of(pulled, "device_id"), a.id),
    );
    r.check(
        "B 拉：next_since 前移且 has_more=false",
        page_b["next_since"].as_i64().unwrap_or(0) >= pulled["seq"].as_i64().unwrap_or(0)
            && page_b["has_more"].as_bool() == Some(false),
        format!(
            "next_since={} has_more={}",
            page_b["next_since"], page_b["has_more"]
        ),
    );

    // ---------------------------------------------------------------- 4 幂等：重推同一 change_id
    let replay = client_a.push(&create_change).await;
    r.eq("幂等：重推同一 change_id 返回相同结果", &replay, &created);
    r.eq("幂等：重推不新增 change_log", &change_count(&state), &1);
    r.eq(
        "幂等：重推不递增 row_version",
        &account_row(&state, account_id.as_str())["row_version"],
        &json!(1),
    );

    // ---------------------------------------------------------------- 5 不相交字段合并
    let base1 = json!({"name": "S3双端客户", "phone": "13800000001"});
    let name_change = json!({
        "change_id": Id::new().as_str(), "entity": "account", "entity_id": account_id.as_str(), "op": "upsert",
        "base_row_version": 1,
        "fields": {"name": "S3双端客户-桌面改名"},
        "base_fields": base1
    });
    let name_result = client_a.push(&name_change).await;
    r.check(
        "A 改名：applied / row_version=2",
        str_of(&name_result, "status") == "applied"
            && name_result["row_version"].as_i64() == Some(2),
        format!("{name_result}"),
    );

    let phone_change = json!({
        "change_id": Id::new().as_str(), "entity": "account", "entity_id": account_id.as_str(), "op": "upsert",
        "base_row_version": 1,
        "fields": {"phone": "13900000002"},
        "base_fields": base1
    });
    let merge_result = client_b.push(&phone_change).await;
    let merged_row = account_row(&state, account_id.as_str());
    r.check(
        "B 基于旧版本改不相交字段：merged / row_version=3",
        str_of(&merge_result, "status") == "merged"
            && merge_result["row_version"].as_i64() == Some(3)
            && merge_result["conflict_fields"]
                .as_array()
                .map(|v| v.is_empty())
                .unwrap_or(false),
        format!("{merge_result}"),
    );
    r.check(
        "不相交合并结果：A 的 name 与 B 的 phone 同时保留",
        str_of(&merged_row, "name") == "S3双端客户-桌面改名"
            && str_of(&merged_row, "phone") == "13900000002",
        format!(
            "name={} phone={} row_version={}",
            str_of(&merged_row, "name"),
            str_of(&merged_row, "phone"),
            merged_row["row_version"]
        ),
    );
    r.eq("合并后 change_log 行数=3", &change_count(&state), &3);

    // ---------------------------------------------------------------- 6 同字段冲突与裁决
    let base2 = json!({"name": "S3双端客户-桌面改名", "phone": "13900000002"});
    let conflict_a = json!({
        "change_id": Id::new().as_str(), "entity": "account", "entity_id": account_id.as_str(), "op": "upsert",
        "base_row_version": 3, "fields": {"name": "同字段-A"}, "base_fields": base2
    });
    let conflict_b = json!({
        "change_id": Id::new().as_str(), "entity": "account", "entity_id": account_id.as_str(), "op": "upsert",
        "base_row_version": 3, "fields": {"name": "同字段-B"}, "base_fields": base2
    });
    let a_result = client_a.push(&conflict_a).await;
    let b_result = client_b.push(&conflict_b).await;
    r.check(
        "A 先改同字段：applied / row_version=4",
        str_of(&a_result, "status") == "applied" && a_result["row_version"].as_i64() == Some(4),
        format!("{a_result}"),
    );
    r.check(
        "B 再改同字段：conflict / conflict_fields=[name]",
        str_of(&b_result, "status") == "conflict"
            && b_result["conflict_fields"] == json!(["name"])
            && b_result["row_version"].as_i64() == Some(4),
        format!("{b_result}"),
    );
    r.eq(
        "冲突未裁决前库内仍为 A 的值",
        &str_of(&account_row(&state, account_id.as_str()), "name"),
        &"同字段-A",
    );
    r.eq("冲突不写 change_log（行数仍=4）", &change_count(&state), &4);

    let replay_conflict = client_b.push(&conflict_b).await;
    r.eq(
        "幂等：重推冲突 change_id 返回相同 conflict 结果",
        &replay_conflict,
        &b_result,
    );
    r.eq(
        "幂等：重推冲突不重复建 conflict 行",
        &conflict_count(&state),
        &1,
    );

    let (status, conflicts) = client_b.get("/conflicts").await;
    let items = conflicts["items"].as_array().cloned().unwrap_or_default();
    let conflict = items
        .iter()
        .find(|c| str_of(c, "entity_id") == account_id.as_str())
        .cloned()
        .unwrap_or(Value::Null);
    r.check(
        "GET /conflicts 返回 1 条 open 冲突且含双方字段",
        status == StatusCode::OK
            && items.len() == 1
            && str_of(&conflict["client_fields"], "name") == "同字段-B"
            && str_of(&conflict["server_fields"], "name") == "同字段-A",
        format!(
            "items={} client={} server={}",
            items.len(),
            conflict["client_fields"],
            conflict["server_fields"]
        ),
    );
    let conflict_id = str_of(&conflict, "id").to_string();
    let (status, resolved) = client_b
        .post(
            &format!("/conflicts/{conflict_id}/resolve"),
            json!({"resolution": "client"}),
        )
        .await;
    r.check(
        "裁决 client：HTTP 200 且库内为 B 的值、row_version=5",
        status == StatusCode::OK
            && str_of(&account_row(&state, account_id.as_str()), "name") == "同字段-B"
            && account_row(&state, account_id.as_str())["row_version"].as_i64() == Some(5),
        format!(
            "status={status} body={resolved} name={}",
            str_of(&account_row(&state, account_id.as_str()), "name")
        ),
    );
    r.eq(
        "裁决后 open 冲突=0",
        &count(&state, "SELECT COUNT(*) FROM conflict WHERE status='open'"),
        &0,
    );
    r.eq(
        "裁决结果写入 change_log（行数=5）",
        &change_count(&state),
        &5,
    );
    let page_a_after_resolve = client_a.pull(0, 500).await;
    let resolution = find_change(&page_a_after_resolve, account_id.as_str(), Some("upsert"))
        .expect("A 应拉到裁决结果");
    r.check(
        "另一设备 A 能拉到裁决结果（rv=5 / name=B）",
        resolution["row_version"].as_i64() == Some(5)
            && str_of(fields(resolution), "name") == "同字段-B",
        format!(
            "seq={} row_version={} name={}",
            resolution["seq"],
            resolution["row_version"],
            str_of(fields(resolution), "name")
        ),
    );

    // ---------------------------------------------------------------- 7 墓碑
    let delete_change = json!({
        "change_id": Id::new().as_str(), "entity": "account", "entity_id": account_id.as_str(), "op": "delete",
        "base_row_version": 5, "fields": {}, "base_fields": {}, "deleted_at": actors.now
    });
    let deleted = client_a.push(&delete_change).await;
    let tomb = account_row(&state, account_id.as_str());
    r.check(
        "删除：applied / row_version=6 且只置 deleted_at",
        str_of(&deleted, "status") == "applied"
            && deleted["row_version"].as_i64() == Some(6)
            && !tomb["deleted_at"].is_null()
            && !str_of(&tomb, "name").is_empty(),
        format!(
            "{deleted} deleted_at={} name={}",
            tomb["deleted_at"],
            str_of(&tomb, "name")
        ),
    );
    r.eq(
        "墓碑：业务行仍存在（软删不物理删）",
        &count(
            &state,
            &format!(
                "SELECT COUNT(*) FROM account WHERE id='{}'",
                account_id.as_str()
            ),
        ),
        &1,
    );
    let page_b_tomb = client_b.pull(0, 500).await;
    let tomb_change =
        find_change(&page_b_tomb, account_id.as_str(), Some("delete")).expect("B 应拉到墓碑");
    r.check(
        "B 拉：op=delete 且下发 deleted_at，不带业务字段",
        tomb_change["deleted_at"].as_str() == Some(actors.now.as_str())
            && fields(tomb_change).get("name").is_none(),
        format!(
            "seq={} deleted_at={} fields={}",
            tomb_change["seq"],
            tomb_change["deleted_at"],
            fields(tomb_change)
        ),
    );
    r.eq(
        "墓碑写 1 条 delete change_log",
        &count(&state, "SELECT COUNT(*) FROM change_log WHERE op='delete'"),
        &1,
    );
    let replay_delete = client_a.push(&delete_change).await;
    r.eq("幂等：重推删除返回相同结果", &replay_delete, &deleted);
    r.eq(
        "幂等：重推删除不新增 change_log/deleted 行",
        &change_count(&state),
        &6,
    );

    // ---------------------------------------------------------------- 8 字段裁剪
    let rep_device = register(&router, &rep_session, "Arch 桌面 rep", "linux").await;
    let rep_client = Client::new(&router, rep_device.token.clone());
    let rep_account_id = Id::new();
    let rep_create = json!({
        "change_id": Id::new().as_str(), "entity": "account", "entity_id": rep_account_id.as_str(), "op": "upsert",
        "base_row_version": 0,
        "fields": {"name": "裁剪验证客户", "tax_no": "91310000987654321Y", "internal_note": "内部备注-rep", "phone": "13700000003"},
        "base_fields": {}
    });
    let rep_created = rep_client.push(&rep_create).await;
    r.check(
        "rep 设备离线创建自有客户：applied",
        str_of(&rep_created, "status") == "applied",
        format!("{rep_created}"),
    );

    let rep_client_reader = Client::new(&router, rep_session.clone());
    let rep_page = rep_client_reader.pull(0, 500).await;
    let rep_view = find_change(&rep_page, rep_account_id.as_str(), Some("upsert"))
        .expect("rep 应拉到自己的客户");
    let rep_fields = fields(rep_view);
    r.check(
        "字段裁剪：rep 拉取 tax_no 尾 4 位掩码、internal_note 移除",
        str_of(rep_fields, "tax_no") == "********321Y" && rep_fields.get("internal_note").is_none(),
        format!(
            "tax_no={} internal_note={:?}",
            str_of(rep_fields, "tax_no"),
            rep_fields.get("internal_note")
        ),
    );
    r.check(
        "字段裁剪：_masked/_hidden 标明裁剪字段",
        rep_fields["_masked"]
            .as_array()
            .map(|v| v.iter().any(|x| x == "tax_no"))
            .unwrap_or(false)
            && rep_fields["_hidden"]
                .as_array()
                .map(|v| v.iter().any(|x| x == "internal_note"))
                .unwrap_or(false),
        format!(
            "_masked={} _hidden={}",
            rep_fields["_masked"], rep_fields["_hidden"]
        ),
    );

    let manager_reader = Client::new(&router, manager_session.clone());
    let manager_page = manager_reader.pull(0, 500).await;
    let manager_view = find_change(&manager_page, rep_account_id.as_str(), Some("upsert"))
        .expect("manager 应能看到下属客户");
    r.check(
        "字段裁剪：manager 拉同一记录见完整 tax_no 与 internal_note",
        str_of(fields(manager_view), "tax_no") == "91310000987654321Y"
            && str_of(fields(manager_view), "internal_note") == "内部备注-rep",
        format!(
            "tax_no={} internal_note={}",
            str_of(fields(manager_view), "tax_no"),
            str_of(fields(manager_view), "internal_note")
        ),
    );

    let viewer_reader = Client::new(&router, viewer_session.clone());
    let viewer_page = viewer_reader.pull(0, 500).await;
    let viewer_view = find_change(&viewer_page, rep_account_id.as_str(), Some("upsert"))
        .expect("viewer 应能看到记录");
    r.check(
        "字段裁剪：viewer 拉取 tax_no 全掩码、internal_note 移除",
        str_of(fields(viewer_view), "tax_no") == "********"
            && fields(viewer_view).get("internal_note").is_none(),
        format!(
            "tax_no={} internal_note={:?}",
            str_of(fields(viewer_view), "tax_no"),
            fields(viewer_view).get("internal_note")
        ),
    );

    // ---------------------------------------------------------------- 9 游标：limit=2 分页
    let admin_session = login(&router, "admin").await;
    let admin = Client::new(&router, admin_session);
    let total = change_count(&state);
    let mut since = 0i64;
    let mut seqs: Vec<i64> = Vec::new();
    let mut page_sizes: Vec<usize> = Vec::new();
    let mut has_more_flags: Vec<bool> = Vec::new();
    loop {
        let page = admin.pull(since, 2).await;
        let items = page["changes"].as_array().cloned().unwrap_or_default();
        for change in &items {
            let seq = change["seq"].as_i64().expect("seq");
            r.check(
                "游标：seq 严格大于 since",
                seq > since,
                format!("seq={seq} since={since}"),
            );
            seqs.push(seq);
        }
        page_sizes.push(items.len());
        has_more_flags.push(page["has_more"].as_bool().unwrap_or(false));
        let next = page["next_since"].as_i64().unwrap_or(since);
        let has_more = page["has_more"].as_bool().unwrap_or(false);
        if !has_more {
            r.eq(
                "游标：末页 next_since 收敛到最后一页",
                &next,
                &since.max(*seqs.last().unwrap_or(&0)),
            );
            break;
        }
        r.check(
            "游标：has_more 时 next_since 前移",
            next > since,
            format!("next_since={next} since={since}"),
        );
        since = next;
        if page_sizes.len() > 50 {
            panic!("分页未收敛");
        }
    }
    r.eq(
        "游标：limit=2 共 4 页（7 条 change_log）",
        &page_sizes,
        &vec![2, 2, 2, 1],
    );
    r.eq(
        "游标：前 3 页 has_more=true、末页 false",
        &has_more_flags,
        &vec![true, true, true, false],
    );
    let mut unique = seqs.clone();
    unique.sort_unstable();
    unique.dedup();
    r.eq(
        "游标：分页无重复（去重后条数不变）",
        &unique.len(),
        &seqs.len(),
    );
    r.eq(
        "游标：分页覆盖全部 change_log 行（无漏）",
        &(seqs.len() as i64),
        &total,
    );
    r.eq(
        "游标：分页 seq 升序且连续 1..=7",
        &unique,
        &(1..=total).collect::<Vec<_>>(),
    );

    let full_page = admin.pull(0, 1000).await;
    let full_seqs: Vec<i64> = full_page["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["seq"].as_i64().unwrap())
        .collect();
    r.eq("游标：分页集合与一次拉取集合一致", &unique, &full_seqs);
    let max_seq = *full_seqs.last().unwrap_or(&0);
    let tail = admin.pull(max_seq, 2).await;
    r.check(
        "游标：since=max_seq 时无新变更",
        tail["changes"]
            .as_array()
            .map(|v| v.is_empty())
            .unwrap_or(false)
            && tail["next_since"].as_i64() == Some(max_seq),
        format!("{tail}"),
    );

    // ---------------------------------------------------------------- 10 同步状态可见
    let (status, sync_status) = client_b.get("/sync/status").await;
    r.check(
        "同步状态：last_sync_at 非空 / pending=0 / conflict=0",
        status == StatusCode::OK
            && sync_status["last_sync_at"].is_string()
            && sync_status["pending_count"].as_i64() == Some(0)
            && sync_status["conflict_count"].as_i64() == Some(0),
        format!("{sync_status}"),
    );

    println!();
    println!(
        "SUMMARY {{\"passed\":{},\"failed\":{},\"change_log_rows\":{},\"conflicts\":{}}}",
        r.pass,
        r.fail,
        change_count(&state),
        conflict_count(&state)
    );
    if r.fail > 0 {
        std::process::exit(2);
    }
}
