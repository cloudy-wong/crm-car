//! S8 双端同步端到端：桌面侧用 core 本地 SQLCipher 库写数据，经同步协议推到自托管 server；
//! Web 侧用会话 token 走 REST 改同一记录；再制造同字段冲突并由 Web 裁决。
//!
//! 运行（由 scripts/s8_evidence.sh 编排）：
//!   CRM_BASE=127.0.0.1:8787 CRM_KEY_HEX=... CRM_ADMIN_PASSWORD=AdminPassw0rd! \
//!     cargo run -p crm-server --example s8_dual_end
//!
//! 退出码 0 = 全部断言通过；2 = 有 FAIL。

use crm_core::models::*;
use crm_core::store::{self, CreateAccountOutcome};
use crm_core::testkit::fixture;
use crm_core::Currency;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;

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
            serde_json::from_slice(&body).map_err(|e| {
                format!(
                    "JSON 解析失败：{e}；原文={}",
                    String::from_utf8_lossy(&body)
                )
            })?
        };
        Ok((status, value))
    }

    fn get(&self, path: &str, token: &str) -> Result<(u16, Value), String> {
        self.request("GET", path, Some(token), None)
    }

    fn post(&self, path: &str, token: Option<&str>, body: &Value) -> Result<(u16, Value), String> {
        self.request("POST", path, token, Some(body))
    }

    fn patch(&self, path: &str, token: &str, body: &Value) -> Result<(u16, Value), String> {
        self.request("PATCH", path, Some(token), Some(body))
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
        pos += size + 2; // 跳过 chunk 结尾 CRLF
    }
    Ok(out)
}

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
        eprintln!("FAIL 双端演练中止：{e}");
        std::process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let base = std::env::var("CRM_BASE").map_err(|_| "缺少 CRM_BASE（host:port）".to_string())?;
    let admin_password =
        std::env::var("CRM_ADMIN_PASSWORD").unwrap_or_else(|_| "AdminPassw0rd!".into());
    let new_password = "E2ePassw0rd!123";
    let http = HttpClient::new(&base);
    let mut report = Report {
        passed: 0,
        failed: 0,
    };

    // 1) Web 侧登录 + 首登改密。
    let (status, login) = http.post(
        "/auth/login",
        None,
        &json!({"login": "admin", "password": admin_password}),
    )?;
    report.check(
        "web 登录成功",
        status == 200 && login.get("access_token").is_some(),
        format!("status={status}"),
    );
    let token = login["access_token"]
        .as_str()
        .ok_or("缺少 access_token")?
        .to_string();
    let (status, _) = http.post(
        "/auth/change-password",
        Some(&token),
        &json!({"old_password": admin_password, "new_password": new_password}),
    )?;
    report.check("web 首登改密", status == 200, format!("status={status}"));

    // 2) 桌面设备注册（同步 token 绑定 user+device）。
    let (status, device) = http.post(
        "/sync/devices",
        Some(&token),
        &json!({"name": "Arch 桌面", "platform": "linux"}),
    )?;
    let device_token = device["token"].as_str().unwrap_or_default().to_string();
    let device_id = device["device_id"].as_str().unwrap_or_default().to_string();
    report.check(
        "桌面设备注册",
        status == 200 && device_token.len() == 64 && !device_id.is_empty(),
        format!("device={device_id}"),
    );

    // 3) 桌面侧本地库（真实 core store 写入，离线可用）。
    let mut fx = fixture();
    let actor = fx.admin.clone();
    let now = fx.now.clone();
    let account = match store::create_account(
        &mut fx.db,
        &actor,
        &now,
        NewAccount {
            name: "双端客户-离线创建".into(),
            phone: Some("13800000000".into()),
            industry: Some(Industry::Manufacturing),
            ..Default::default()
        },
    )
    .map_err(|e| e.message)?
    {
        CreateAccountOutcome::Created(a) => a,
        CreateAccountOutcome::Duplicates(_) => {
            return Err("桌面本地建客户命中重复，演练数据异常".into())
        }
    };
    let opp = store::create_opportunity(
        &mut fx.db,
        &actor,
        &now,
        NewOpportunity {
            name: "双端商机-离线创建".into(),
            account_id: account.id.clone(),
            amount_cents: 500_000,
            currency: Currency::CNY,
            probability: Some(50),
            expected_close_date: Some("2026-09-30".into()),
            owner_id: None,
            competitor: None,
            source: Some("自建".into()),
        },
    )
    .map_err(|e| e.message)?;
    report.check(
        "桌面本地建客户+商机（SQLCipher）",
        true,
        format!("account={} opp={}", account.id.as_str(), opp.id.as_str()),
    );

    // 4) 桌面推离线创建（客户 + 商机）到 server。
    let account_fields = serde_json::to_value(&account).map_err(|e| e.to_string())?;
    let push_account = json!({
        "base_seq": 0,
        "changes": [{
            "change_id": crm_core::Id::new().as_str(),
            "entity": "account",
            "entity_id": account.id.as_str(),
            "op": "upsert",
            "base_row_version": 0,
            "fields": account_fields,
            "base_fields": {}
        }]
    });
    let (status, pushed) = http.post("/sync/changes", Some(&device_token), &push_account)?;
    let result = &pushed["results"][0];
    report.check(
        "桌面 push 客户 applied/rv=1",
        status == 200 && result["status"].as_str() == Some("applied") && result["row_version"] == 1,
        result.to_string(),
    );

    let opp_fields = serde_json::to_value(&opp).map_err(|e| e.to_string())?;
    let push_opp = json!({
        "base_seq": 0,
        "changes": [{
            "change_id": crm_core::Id::new().as_str(),
            "entity": "opportunity",
            "entity_id": opp.id.as_str(),
            "op": "upsert",
            "base_row_version": 0,
            "fields": opp_fields,
            "base_fields": {}
        }]
    });
    let (status, pushed) = http.post("/sync/changes", Some(&device_token), &push_opp)?;
    let result = &pushed["results"][0];
    report.check(
        "桌面 push 商机 applied/rv=1",
        status == 200 && result["status"].as_str() == Some("applied") && result["row_version"] == 1,
        result.to_string(),
    );

    // 5) Web 改不同字段：行业（桌面未改）。
    let (status, web_account) = http.patch(
        &format!("/accounts/{}", account.id.as_str()),
        &token,
        &json!({"patch": {"industry": "信息技术"}, "expected_row_version": 1}),
    )?;
    report.check(
        "Web 改行业 rv=2",
        status == 200
            && web_account["row_version"] == 2
            && web_account["industry"].as_str() == Some("信息技术"),
        format!("status={status} rv={}", web_account["row_version"]),
    );

    // 6) 桌面改名（基于 rv=1 的旧快照）→ 字段级合并，rv=3。
    let push_rename = json!({
        "base_seq": 0,
        "changes": [{
            "change_id": crm_core::Id::new().as_str(),
            "entity": "account",
            "entity_id": account.id.as_str(),
            "op": "upsert",
            "base_row_version": 1,
            "fields": {"name": "双端客户-桌面改名"},
            "base_fields": {"name": "双端客户-离线创建"}
        }]
    });
    let (status, pushed) = http.post("/sync/changes", Some(&device_token), &push_rename)?;
    let result = &pushed["results"][0];
    report.check(
        "不相交字段自动合并 merged/rv=3",
        status == 200 && result["status"].as_str() == Some("merged") && result["row_version"] == 3,
        result.to_string(),
    );

    // 7) 同字段冲突：Web 先改电话 rv=4，桌面基于 rv=3 改电话。
    let (status, _) = http.patch(
        &format!("/accounts/{}", account.id.as_str()),
        &token,
        &json!({"patch": {"phone": "13700000001"}, "expected_row_version": 3}),
    )?;
    report.check("Web 改电话 rv=4", status == 200, format!("status={status}"));
    let push_conflict = json!({
        "base_seq": 0,
        "changes": [{
            "change_id": crm_core::Id::new().as_str(),
            "entity": "account",
            "entity_id": account.id.as_str(),
            "op": "upsert",
            "base_row_version": 3,
            "fields": {"phone": "13900000009"},
            "base_fields": {"phone": "13800000000"}
        }]
    });
    let (status, pushed) = http.post("/sync/changes", Some(&device_token), &push_conflict)?;
    let result = &pushed["results"][0];
    report.check(
        "同字段冲突进 conflict 表",
        status == 200
            && result["status"].as_str() == Some("conflict")
            && result["conflict_fields"]
                .as_array()
                .map(|a| a.iter().any(|v| v == "phone"))
                .unwrap_or(false),
        result.to_string(),
    );

    // 8) Web 冲突页裁决：保留客户端（桌面）电话。
    let (status, conflicts) = http.get("/conflicts", &token)?;
    let conflict = conflicts["items"]
        .as_array()
        .and_then(|items| items.iter().find(|c| c["entity_id"] == account.id.as_str()))
        .cloned()
        .ok_or("未找到刚产生的冲突")?;
    let conflict_id = conflict["id"].as_str().unwrap_or_default().to_string();
    let (status_resolve, _) = http.post(
        &format!("/conflicts/{conflict_id}/resolve"),
        Some(&token),
        &json!({"resolution": "client"}),
    )?;
    report.check(
        "Web 裁决保留客户端",
        status == 200 && status_resolve == 200,
        format!("conflict={conflict_id}"),
    );
    let (_, after) = http.get(&format!("/accounts/{}", account.id.as_str()), &token)?;
    report.check(
        "裁决后电话=桌面值且 rv=5",
        after["phone"].as_str() == Some("13900000009") && after["row_version"] == 5,
        format!("phone={} rv={}", after["phone"], after["row_version"]),
    );

    // 9) 桌面拉取双向结果：客户两个字段都在、商机可被 Web 推进。
    let (status, page) = http.get("/sync/changes?since=0&limit=1000", &device_token)?;
    let account_change = page["changes"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .filter(|c| c["entity_id"] == account.id.as_str())
                .last()
        })
        .cloned()
        .ok_or("桌面未拉到客户变更")?;
    report.check(
        "桌面拉到合并结果（名称+行业）",
        status == 200
            && account_change["fields"]["name"].as_str() == Some("双端客户-桌面改名")
            && account_change["fields"]["industry"].as_str() == Some("信息技术"),
        format!(
            "name={} industry={}",
            account_change["fields"]["name"], account_change["fields"]["industry"]
        ),
    );
    let (status, opp_now) = http.get(&format!("/opportunities/{}", opp.id.as_str()), &token)?;
    report.check(
        "商机已落 server 且为 S0/rv=1",
        status == 200 && opp_now["stage"].as_str() == Some("S0") && opp_now["row_version"] == 1,
        format!(
            "status={status} stage={} rv={}",
            opp_now["stage"], opp_now["row_version"]
        ),
    );

    let (status, transitioned) = http.post(
        &format!("/opportunities/{}/transition", opp.id.as_str()),
        Some(&token),
        &json!({"to": "S1"}),
    )?;
    report.check(
        "Web 推进商机 S0→S1",
        status == 200
            && transitioned["stage"].as_str() == Some("S1")
            && transitioned["row_version"] == 2,
        format!(
            "status={status} stage={} rv={}",
            transitioned["stage"], transitioned["row_version"]
        ),
    );
    let (_, page2) = http.get("/sync/changes?since=0&limit=1000", &device_token)?;
    let opp_latest = page2["changes"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .filter(|c| c["entity_id"] == opp.id.as_str())
                .last()
        })
        .cloned()
        .ok_or("桌面未拉到商机更新")?;
    report.check(
        "桌面拉到商机 S1/rv=2",
        opp_latest["fields"]["stage"].as_str() == Some("S1") && opp_latest["row_version"] == 2,
        format!("rv={}", opp_latest["row_version"]),
    );

    let (status, sync_status) = http.get("/sync/status", &device_token)?;
    report.check(
        "同步状态可见 last_sync_at/conflict=0",
        status == 200
            && sync_status["last_sync_at"].is_string()
            && sync_status["conflict_count"] == 0,
        sync_status.to_string(),
    );

    println!(
        "DUAL-END-SUMMARY {{\"passed\":{},\"failed\":{}}}",
        report.passed, report.failed
    );
    if report.failed > 0 {
        std::process::exit(2);
    }
    Ok(())
}
