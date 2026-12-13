//! S8.4-B 双实例同步端到端：真实 crm-server（TCP）+ 两份真实 SQLCipher 本地库。
//!
//! 覆盖：离线创建/修改 → 上线同步、字段级合并、冲突进本地表并在本地裁决、
//! 重复 push 幂等、墓碑同步、同步状态可见。
//!
//! 运行（由 scripts/s8_4_sync.sh 编排）：
//!   CRM_BASE=127.0.0.1:8787 CRM_ADMIN_PASSWORD=... CRM_SYNC_WORK=/tmp/... \
//!     cargo run -p crm-server --example s8_4_sync
//!
//! 退出码 0 = 全部断言通过；2 = 有 FAIL。

use crm_core::crypto::MasterKey;
use crm_core::models::*;
use crm_core::store::{self, Db};
use crm_core::sync;
use crm_core::sync_client::{self, PullBatch, SyncConfig, SyncReport, SyncTransport};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;

const TEST_KEY_HEX: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
const NOW: &str = "2026-06-01T00:00:00Z";

// ---------------------------------------------------------------------------
// 极简 HTTP 客户端（示例不引入额外依赖；与 scripts/s8_dual_sync.sh 的 server 通信）
// ---------------------------------------------------------------------------

struct HttpClient {
    addr: String,
}

impl HttpClient {
    fn new(addr: &str) -> Self {
        Self {
            addr: addr.to_string(),
        }
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<&Value>,
    ) -> Result<(u16, Value), String> {
        let mut stream =
            TcpStream::connect(&self.addr).map_err(|e| format!("连接 {} 失败：{e}", self.addr))?;
        let payload = body
            .map(|b| serde_json::to_vec(b).unwrap_or_default())
            .unwrap_or_default();
        let mut head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
            self.addr
        );
        if !payload.is_empty() {
            head.push_str("Content-Type: application/json\r\n");
        }
        if let Some(t) = token {
            head.push_str(&format!("Authorization: Bearer {t}\r\n"));
        }
        head.push_str(&format!("Content-Length: {}\r\n\r\n", payload.len()));
        stream
            .write_all(head.as_bytes())
            .map_err(|e| e.to_string())?;
        stream.write_all(&payload).map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).map_err(|e| e.to_string())?;

        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or("响应缺少头部结束标记")?;
        let header = String::from_utf8_lossy(&raw[..split]).to_string();
        let status: u16 = header
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("无法解析状态行：{header}"))?;
        let mut body = raw[split + 4..].to_vec();
        if header
            .to_ascii_lowercase()
            .contains("transfer-encoding: chunked")
        {
            body = decode_chunked(&body)?;
        }
        let value = if body.is_empty() {
            json!({})
        } else {
            serde_json::from_slice(&body)
                .unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&body).to_string()}))
        };
        Ok((status, value))
    }

    fn get(&self, path: &str, token: &str) -> Result<(u16, Value), String> {
        self.request("GET", path, Some(token), None)
    }

    fn post(&self, path: &str, token: Option<&str>, body: &Value) -> Result<(u16, Value), String> {
        self.request("POST", path, token, Some(body))
    }
}

fn decode_chunked(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    loop {
        let line_end = raw[pos..]
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("chunk 大小行损坏")?
            + pos;
        let size_text = String::from_utf8_lossy(&raw[pos..line_end]);
        let size = usize::from_str_radix(size_text.trim(), 16)
            .map_err(|_| format!("chunk 大小非法：{size_text}"))?;
        pos = line_end + 2;
        if size == 0 {
            break;
        }
        if pos + size > raw.len() {
            return Err("chunk 数据越界".into());
        }
        out.extend_from_slice(&raw[pos..pos + size]);
        pos += size + 2;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 传输层：真实 HTTP + 设备 token
// ---------------------------------------------------------------------------

struct HttpTransport {
    http: HttpClient,
    token: String,
}

impl HttpTransport {
    fn new(addr: &str, token: &str) -> Self {
        Self {
            http: HttpClient::new(addr),
            token: token.to_string(),
        }
    }
}

impl SyncTransport for HttpTransport {
    fn push(&self, changes: &[PushChange]) -> Result<Vec<PushResult>, String> {
        let (status, value) = self.http.post(
            "/sync/changes",
            Some(&self.token),
            &json!({"changes": changes}),
        )?;
        if status != 200 {
            return Err(format!("push HTTP {status}: {value}"));
        }
        serde_json::from_value(value.get("results").cloned().unwrap_or_else(|| json!([])))
            .map_err(|e| format!("解析 push 结果失败：{e}"))
    }

    fn pull(&self, since: i64, limit: i64) -> Result<PullBatch, String> {
        let (status, value) = self.http.get(
            &format!("/sync/changes?since={since}&limit={limit}&include_own=1"),
            &self.token,
        )?;
        if status != 200 {
            return Err(format!("pull HTTP {status}: {value}"));
        }
        let changes = value.get("changes").cloned().unwrap_or_else(|| json!([]));
        Ok(PullBatch {
            changes: serde_json::from_value(changes).map_err(|e| e.to_string())?,
            next_since: value
                .get("next_since")
                .and_then(Value::as_i64)
                .unwrap_or(since),
            has_more: value
                .get("has_more")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    fn open_conflicts(&self) -> Result<Vec<ConflictRecord>, String> {
        let (status, value) = self.http.get("/conflicts", &self.token)?;
        if status != 200 {
            return Err(format!("conflicts HTTP {status}: {value}"));
        }
        serde_json::from_value(value.get("items").cloned().unwrap_or_else(|| json!([])))
            .map_err(|e| e.to_string())
    }

    fn resolve_conflict(
        &self,
        id: &str,
        resolution: &str,
        fields: Option<serde_json::Map<String, Value>>,
    ) -> Result<(), String> {
        let (status, value) = self.http.post(
            &format!("/conflicts/{id}/resolve"),
            Some(&self.token),
            &json!({"resolution": resolution, "fields": fields}),
        )?;
        if status != 200 {
            return Err(format!("resolve HTTP {status}: {value}"));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// 报告
// ---------------------------------------------------------------------------

struct Report {
    passed: u32,
    failed: u32,
}

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl std::fmt::Display) {
        if ok {
            self.passed += 1;
            println!("PASS {name}｜{detail}");
        } else {
            self.failed += 1;
            println!("FAIL {name}｜{detail}");
        }
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("FAIL 双实例同步演练中止：{e}");
        std::process::exit(2);
    }
}

fn open_local(path: &Path, device: &str) -> Result<(Db, Actor), String> {
    let key = MasterKey::from_hex(TEST_KEY_HEX).map_err(|e| e.message)?;
    let mut db = Db::open(path, &key).map_err(|e| e.message)?;
    db.migrate().map_err(|e| e.message)?;
    crm_server::bootstrap::ensure_admin(&mut db, "LocalPassw0rd!")
        .map_err(|e| format!("本地初始化失败：{e:?}"))?;
    let id: String = db
        .conn()
        .query_row(
            "SELECT u.id FROM user u JOIN role r ON r.id=u.role_id WHERE r.code='admin' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let uid = crm_core::Id::from_str_checked(&id).map_err(|e| e.message)?;
    let user = store::load_user(db.conn(), &uid).map_err(|e| e.message)?;
    let actor = store::actor_from_user(&user, device);
    Ok((db, actor))
}

fn sync(db: &mut Db, actor: &Actor, t: &dyn SyncTransport) -> SyncReport {
    sync_client::sync_once(db, actor, NOW, &SyncConfig::default(), t)
}

fn new_account(db: &mut Db, actor: &Actor, name: &str, phone: &str) -> Result<Account, String> {
    match store::create_account(
        db,
        actor,
        NOW,
        NewAccount {
            name: name.into(),
            phone: Some(phone.into()),
            ..Default::default()
        },
    )
    .map_err(|e| e.message)?
    {
        store::CreateAccountOutcome::Created(a) => Ok(a),
        store::CreateAccountOutcome::Duplicates(_) => Err(format!("夹具客户重复：{name}")),
    }
}

fn update_account(
    db: &mut Db,
    actor: &Actor,
    id: &crm_core::Id,
    patch: AccountPatch,
) -> Result<(), String> {
    store::update_account(db, actor, NOW, id, patch, None)
        .map(|_| ())
        .map_err(|e| e.message)
}

fn run() -> Result<(), String> {
    let base = std::env::var("CRM_BASE").map_err(|_| "缺少 CRM_BASE（host:port）".to_string())?;
    let admin_password =
        std::env::var("CRM_ADMIN_PASSWORD").unwrap_or_else(|_| "AdminPassw0rd!".into());
    let work = std::env::var("CRM_SYNC_WORK").unwrap_or_else(|_| "/tmp/crm-s84-sync".into());
    let work = Path::new(&work);
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let http = HttpClient::new(&base);
    let mut report = Report {
        passed: 0,
        failed: 0,
    };

    // 1) Web 会话登录 + 首登改密 + 注册两个桌面设备 token。
    let (status, login) = http.post(
        "/auth/login",
        None,
        &json!({"login": "admin", "password": admin_password}),
    )?;
    report.check(
        "web 登录",
        status == 200 && login.get("access_token").is_some(),
        format!("status={status}"),
    );
    let token = login["access_token"]
        .as_str()
        .ok_or("缺少 access_token")?
        .to_string();
    if login["must_change_pwd"].as_bool().unwrap_or(false) {
        let (status, _) = http.post(
            "/auth/change-password",
            Some(&token),
            &json!({"old_password": admin_password, "new_password": "E2ePassw0rd!123"}),
        )?;
        report.check("首登改密", status == 200, format!("status={status}"));
    }
    let register = |name: &str| -> Result<(String, String), String> {
        let (status, device) = http.post(
            "/sync/devices",
            Some(&token),
            &json!({"name": name, "platform": "linux"}),
        )?;
        Ok((
            status.to_string(),
            format!(
                "{}|{}",
                device["device_id"].as_str().unwrap_or_default(),
                device["token"].as_str().unwrap_or_default()
            ),
        ))
    };
    let (status_a, dev_a) = register("桌面 A")?;
    let (status_b, dev_b) = register("桌面 B")?;
    let (id_a, token_a) = dev_a.split_once('|').ok_or("设备 A 响应异常")?;
    let (id_b, token_b) = dev_b.split_once('|').ok_or("设备 B 响应异常")?;
    report.check(
        "注册两个设备 token",
        status_a == "200" && status_b == "200" && token_a.len() == 64 && token_b.len() == 64,
        format!("deviceA={id_a} deviceB={id_b}"),
    );
    let ta = HttpTransport::new(&base, token_a);
    let tb = HttpTransport::new(&base, token_b);

    // 2) 两份本地 SQLCipher 库（真实文件），各自离线创建客户。
    let (mut a, actor_a) = open_local(&work.join("local-a.db"), "desktop-local-a")?;
    let (mut b, actor_b) = open_local(&work.join("local-b.db"), "desktop-local-b")?;
    let acc_a = new_account(&mut a, &actor_a, "双实例-离线A", "13800000101")?;
    let acc_b = new_account(&mut b, &actor_b, "双实例-离线B", "13800000102")?;
    report.check(
        "离线创建（服务器未参与）",
        store::list_accounts(a.conn(), &actor_a, 50, 0)
            .map_err(|e| e.message)?
            .len()
            == 1,
        format!("A={} B={}", acc_a.id.as_str(), acc_b.id.as_str()),
    );

    // 3) 上线同步：A→server，B↔server，A 再拉。
    let ra = sync(&mut a, &actor_a, &ta);
    let rb = sync(&mut b, &actor_b, &tb);
    let ra2 = sync(&mut a, &actor_a, &ta);
    report.check(
        "离线创建上线同步",
        ra.ok() && rb.ok() && ra2.ok(),
        format!(
            "A pulled={} pushed={}；B pulled={} pushed={}{:?}{:?}{:?}",
            ra.pulled, ra.pushed, rb.pulled, rb.pushed, ra.errors, rb.errors, ra2.errors
        ),
    );
    report.check(
        "双实例互相可见",
        store::list_accounts(a.conn(), &actor_a, 50, 0)
            .map_err(|e| e.message)?
            .len()
            == 2
            && store::list_accounts(b.conn(), &actor_b, 50, 0)
                .map_err(|e| e.message)?
                .len()
                == 2
            && store::get_account(a.conn(), &acc_b.id)
                .map_err(|e| e.message)?
                .name
                == "双实例-离线B"
            && store::get_account(b.conn(), &acc_a.id)
                .map_err(|e| e.message)?
                .name
                == "双实例-离线A",
        "两库各 2 条",
    );

    // 4) 离线改不相交字段 → 字段级合并。
    update_account(
        &mut a,
        &actor_a,
        &acc_a.id,
        AccountPatch {
            name: Some("双实例-离线A-改名".into()),
            ..Default::default()
        },
    )?;
    update_account(
        &mut b,
        &actor_b,
        &acc_a.id,
        AccountPatch {
            phone: Some("13800000109".into()),
            ..Default::default()
        },
    )?;
    let _ = sync(&mut a, &actor_a, &ta);
    let rmerge = sync(&mut b, &actor_b, &tb);
    let _ = sync(&mut a, &actor_a, &ta);
    let a_merged = store::get_account(a.conn(), &acc_a.id).map_err(|e| e.message)?;
    let b_merged = store::get_account(b.conn(), &acc_a.id).map_err(|e| e.message)?;
    report.check(
        "不相交字段自动合并",
        rmerge.ok()
            && a_merged.name == "双实例-离线A-改名"
            && a_merged.phone.as_deref() == Some("13800000109")
            && b_merged.name == "双实例-离线A-改名"
            && b_merged.phone.as_deref() == Some("13800000109"),
        format!(
            "A name={} phone={:?}；B name={} phone={:?}",
            a_merged.name, a_merged.phone, b_merged.name, b_merged.phone
        ),
    );

    // 5) 同字段冲突：A、B 都改电话；B 上线后进本地 conflict 表并由本地裁决。
    update_account(
        &mut a,
        &actor_a,
        &acc_a.id,
        AccountPatch {
            phone: Some("13900000101".into()),
            ..Default::default()
        },
    )?;
    update_account(
        &mut b,
        &actor_b,
        &acc_a.id,
        AccountPatch {
            phone: Some("13900000102".into()),
            ..Default::default()
        },
    )?;
    let _ = sync(&mut a, &actor_a, &ta);
    let rb_conflict = sync(&mut b, &actor_b, &tb);
    let conflicts = sync::open_conflicts(&b, &actor_b).map_err(|e| e.message)?;
    let conflict = conflicts
        .iter()
        .find(|c| c["entity_id"] == acc_a.id.as_str());
    report.check(
        "同字段冲突进本地 conflict 表",
        rb_conflict.conflicts_created >= 1
            && conflict.is_some()
            && conflict
                .map(|c| {
                    c["conflict_fields"]
                        .as_array()
                        .map(|a| a.iter().any(|v| v == "phone"))
                        .unwrap_or(false)
                })
                .unwrap_or(false),
        format!(
            "created={} open={} 本地值={:?}",
            rb_conflict.conflicts_created,
            conflicts.len(),
            store::get_account(b.conn(), &acc_a.id)
                .map_err(|e| e.message)?
                .phone
        ),
    );
    let local_still_b = store::get_account(b.conn(), &acc_a.id)
        .map_err(|e| e.message)?
        .phone
        .as_deref()
        == Some("13900000102");
    report.check("冲突未决保留本地值", local_still_b, "phone=13900000102");
    if let Some(conflict) = conflict {
        let cid = crm_core::Id::from_str_checked(conflict["id"].as_str().unwrap_or_default())
            .map_err(|e| e.message)?;
        sync::resolve_conflict(&mut b, &actor_b, NOW, &cid, "client", None)
            .map_err(|e| e.message)?;
        report.check("本地裁决保留本地（client）", true, cid.as_str());
    }
    let rb_resolved = sync(&mut b, &actor_b, &tb);
    let _ = sync(&mut a, &actor_a, &ta);
    let (srv_status, srv_row) = http.get(&format!("/accounts/{}", acc_a.id.as_str()), &token)?;
    report.check(
        "裁决后服务端与双实例收敛",
        rb_resolved.ok()
            && srv_status == 200
            && srv_row["phone"].as_str() == Some("13900000102")
            && store::get_account(a.conn(), &acc_a.id)
                .map_err(|e| e.message)?
                .phone
                .as_deref()
                == Some("13900000102")
            && store::get_account(b.conn(), &acc_a.id)
                .map_err(|e| e.message)?
                .phone
                .as_deref()
                == Some("13900000102"),
        format!(
            "server={} A={:?} B={:?} errs={:?}",
            srv_row["phone"],
            store::get_account(a.conn(), &acc_a.id)
                .map_err(|e| e.message)?
                .phone,
            store::get_account(b.conn(), &acc_a.id)
                .map_err(|e| e.message)?
                .phone,
            rb_resolved.errors
        ),
    );
    report.check(
        "裁决后本地无 open 冲突",
        sync::open_conflicts(&b, &actor_b)
            .map_err(|e| e.message)?
            .is_empty(),
        "conflict_count=0",
    );

    // 6) 重复 push 幂等：同一 change_id 连发两次，服务端 rv 仍为 1。
    let probe_id = crm_core::Id::new();
    let probe_body = json!({
        "base_seq": 0,
        "changes": [{
            "change_id": crm_core::Id::new().as_str(),
            "entity": "account",
            "entity_id": probe_id.as_str(),
            "op": "upsert",
            "base_row_version": 0,
            "fields": {"name": "幂等探针客户", "phone": "13700000177"},
            "base_fields": {}
        }]
    });
    let (s1, r1) = http.post("/sync/changes", Some(token_a), &probe_body)?;
    let (s2, r2) = http.post("/sync/changes", Some(token_a), &probe_body)?;
    let (s3, row3) = http.get(&format!("/accounts/{}", probe_id.as_str()), &token)?;
    report.check(
        "重复 push 幂等（rv 不二次递增）",
        s1 == 200
            && s2 == 200
            && r1["results"][0]["status"].as_str() == Some("applied")
            && r2["results"][0]["status"].as_str() == Some("applied")
            && r1["results"][0]["row_version"] == r2["results"][0]["row_version"]
            && s3 == 200
            && row3["row_version"] == 1,
        format!(
            "rv1={} rv2={} server_rv={}",
            r1["results"][0]["row_version"], r2["results"][0]["row_version"], row3["row_version"]
        ),
    );

    // 7) 墓碑同步。
    store::delete_account(&mut a, &actor_a, NOW, &acc_a.id).map_err(|e| e.message)?;
    let rdel_a = sync(&mut a, &actor_a, &ta);
    let rdel_b = sync(&mut b, &actor_b, &tb);
    let deleted_local = store::get_account(b.conn(), &acc_a.id).is_err();
    let (srv_del_status, _) = http.get(&format!("/accounts/{}", acc_a.id.as_str()), &token)?;
    report.check(
        "墓碑同步（本地与 server 都不再返回）",
        rdel_a.ok() && rdel_b.ok() && deleted_local && srv_del_status == 404,
        format!(
            "A={:?} B={:?} server={srv_del_status}",
            rdel_a.errors, rdel_b.errors
        ),
    );

    // 8) 状态可见：last_sync_at / pending / conflict。
    let (status, st) = http.get("/sync/status", token_a)?;
    report.check(
        "同步状态可见",
        status == 200 && st["last_sync_at"].is_string() && st["conflict_count"] == 0,
        st.to_string(),
    );

    println!(
        "S84-SYNC-SUMMARY {{\"passed\":{},\"failed\":{}}}",
        report.passed, report.failed
    );
    if report.failed > 0 {
        std::process::exit(2);
    }
    Ok(())
}
