#!/usr/bin/env bash
# S4 横切门禁证据：统一写入链（审计失败回滚）、RBAC/scope 与掩码、不可见字段静默忽略、
# 只追加触发器、登录/会话/设备 token 绑定与 401/403。
# 用法：bash scripts/s4_evidence.sh
# 产出：deliverables/evidence/s4-gate.txt（文本证据，可提交；临时 SQLCipher 库不提交）。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/crm-s4-gate.XXXXXX")"
SERVER_PID=""
trap 'if [ -n "$SERVER_PID" ]; then kill "$SERVER_PID" 2>/dev/null || true; fi; rm -rf "$WORK"' EXIT
mkdir -p deliverables/evidence
OUT="deliverables/evidence/s4-gate.txt"

run_workspace_tests() {
  echo "## 1. Rust 全量测试（含 S4 定向用例）"
  echo
  echo '```text'
  echo '$ cargo test --workspace'
  if ! cargo test --workspace >"$WORK/workspace.log" 2>&1; then
    grep -E "Running (unittests|tests/)|test result:|error\[|error:|FAILED|panicked" "$WORK/workspace.log" || tail -60 "$WORK/workspace.log"
    echo "- FAIL cargo test --workspace"
    return 1
  fi
  grep -E "Running (unittests|tests/)|test result:" "$WORK/workspace.log" | sed 's/^[[:space:]]*//'
  echo '```'
  echo
  echo "- 结果：全绿（0 failed）。"
  echo
}

run_s4_tests() {
  echo "## 2. S4 定向用例（写入链回滚 / 不可见字段 / 只追加 / 掩码 / 认证）"
  echo
  echo '```text'
  for spec in "crm-core s4_cross_cutting" "crm-core r002_write_chain" "crm-server s4_auth_scope" "crm-server r015_auth" "crm-server r016_permissions"; do
    set -- $spec
    echo "\$ cargo test -p $1 --test $2"
    if ! cargo test -p "$1" --test "$2" >"$WORK/$1-$2.log" 2>&1; then
      grep -E "test result:|FAILED|panicked|error\[" "$WORK/$1-$2.log" || tail -50 "$WORK/$1-$2.log"
      echo "- FAIL cargo test -p $1 --test $2"
      return 1
    fi
    grep -E "^test |Running tests/|test result:" "$WORK/$1-$2.log" | sed 's/^[[:space:]]*//'
  done
  echo '```'
  echo
  echo "- 断言要点：审计 INSERT 被注入失败时业务行/row_version/change_log/cache_epoch 全部回滚；"
  echo "  rep PATCH 与 sync push 对 internal_note 均静默忽略并写 audit(denied)；"
  echo "  audit_log/stage_history/change_log/merge_log 的 UPDATE/DELETE 均被 append_only 触发器拒绝，saved_view 仅禁 DELETE；"
  echo "  viewer/rep 的税号/手机/金额/内部备注在服务端按角色裁剪；"
  echo "  无 token=401、跨用户/范围=403、device token 绑定 user。"
  echo
}

run_static_check() {
  echo "## 3. 静态审计（跨模块 UPDATE / K1–K3）"
  echo
  echo '```text'
  echo '$ python3 scripts/static_check.py --repo .'
  local json
  if ! json="$(python3 scripts/static_check.py --repo .)"; then
    echo "- FAIL static_check.py 退出非 0"
    return 1
  fi
  echo "$json" | head -40
  echo '```'
  echo
  if ! echo "$json" | grep -q '"ok": true'; then
    echo "- FAIL 静态审计 ok != true"
    return 1
  fi
  if ! echo "$json" | grep -q '"failures": \[\]'; then
    echo "- FAIL 静态审计存在 failures"
    return 1
  fi
  echo "- 结果：ok=true，failures=[]。"
  echo
}

run_live_tcp_smoke() {
  echo "## 4. 真实 TCP 冒烟（无 token 401 / 会话 / 设备 token 绑定 / 首登改密）"
  echo
  echo "- 目的：在真实网络栈上证明 server 二进制的鉴权入口拒绝匿名请求、actor 取 token、device token 绑定 user；"
  echo "  角色掩码与只追加触发器由第 2 节 fixture 用例覆盖（真实 server 仅内置 admin 账号）。"
  echo
  local port
  port="$(python3 - <<'PY'
import socket
s = socket.socket()
s.bind(("127.0.0.1", 0))
print(s.getsockname()[1])
s.close()
PY
)"
  export CRM_DB="$WORK/live-s4.db"
  export CRM_KEY_HEX="${CRM_KEY_HEX:-000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f}"
  export CRM_ADMIN_PASSWORD="AdminPassw0rd!"
  export CRM_BIND="127.0.0.1:$port"
  cargo run --quiet -p crm-server --bin crm-server >"$WORK/server.log" 2>&1 &
  SERVER_PID=$!
  echo '```text'
  if ! python3 - "$port" <<'PY'
import json
import sys
import time
import urllib.error
import urllib.request

BASE = f"http://127.0.0.1:{sys.argv[1]}"
PASS = 0
FAIL = 0


def check(name, ok, detail=""):
    global PASS, FAIL
    if ok:
        PASS += 1
        print(f"PASS {name}｜{detail}")
    else:
        FAIL += 1
        print(f"FAIL {name}｜{detail}")


def call(method, path, token=None, body=None, headers=None):
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(BASE + path, data=data, method=method)
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    for k, v in (headers or {}).items():
        req.add_header(k, v)
    if data is not None:
        req.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(req, timeout=10) as res:
            return res.status, json.loads(res.read() or b"{}")
    except urllib.error.HTTPError as err:
        return err.code, json.loads(err.read() or b"{}")


ready = False
for _ in range(80):
    try:
        status, health = call("GET", "/health")
        if status == 200 and health.get("protocol") == "sync-v1":
            ready = True
            break
    except Exception:
        pass
    time.sleep(0.25)
check("真实 TCP：/health 返回 sync-v1", ready, BASE)
if not ready:
    sys.exit(2)

status, body = call("GET", "/accounts")
check("无 token GET /accounts → 401 UNAUTHORIZED", status == 401 and body.get("error") == "UNAUTHORIZED", f"status={status}")
status, body = call("GET", "/sync/changes")
check("无 token GET /sync/changes → 401", status == 401 and body.get("error") == "UNAUTHORIZED", f"status={status}")
status, body = call("PATCH", "/accounts/01HX0000000000000000000001", body={"patch": {"name": "匿名改名"}})
check("无 token PATCH /accounts/:id → 401", status == 401 and body.get("error") == "UNAUTHORIZED", f"status={status}")
status, body = call("GET", "/accounts", token="bad-token")
check("伪造 Bearer token → 401", status == 401 and body.get("error") == "UNAUTHORIZED", f"status={status}")

status, login = call("POST", "/auth/login", body={"login": "admin", "password": "wrong-password"})
check("错误口令登录 → 401", status == 401, f"status={status}")
status, login = call("POST", "/auth/login", body={"login": "admin", "password": "AdminPassw0rd!"})
check("admin 登录成功且首登强制改密", status == 200 and login.get("must_change_pwd") is True, f"status={status}")
access = login["access_token"]
status, me = call("GET", "/auth/me", access)
check("登录 token 绑定 admin", status == 200 and me.get("login") == "admin" and me.get("must_change_pwd") is True, f"status={status}")

status, body = call("GET", "/accounts", access)
check("未改密前访问业务接口 → 422 PASSWORD_CHANGE_REQUIRED", status == 422 and body.get("error") == "PASSWORD_CHANGE_REQUIRED", f"status={status}")
status, _ = call("POST", "/auth/change-password", access, {"old_password": "AdminPassw0rd!", "new_password": "LivePassw0rd!123"})
check("改密成功", status == 200, f"status={status}")
status, me = call("GET", "/auth/me", access)
check("改密后 must_change_pwd=false", status == 200 and me.get("must_change_pwd") is False, f"status={status}")

status, dev = call("POST", "/sync/devices", access, {"name": "S4 TCP", "platform": "linux"})
check("设备注册返回 64 位 token 与 ULID device_id", status == 200 and len(dev.get("token", "")) == 64 and len(dev.get("device_id", "")) == 26, f"status={status}")
device_token = dev["token"]
device_id = dev["device_id"]
status, me_dev = call("GET", "/auth/me", device_token)
check("device token 解出的 user 与注册者一致", status == 200 and me_dev.get("id") == login["user"]["id"], f"status={status}")
status, me_spoof = call("GET", "/auth/me", device_token, headers={"X-User-Id": "01HX0000000000000000000001", "X-Actor": "forged"})
check("自报 X-User-Id/X-Actor 被忽略，actor 仍取 token", status == 200 and me_spoof.get("id") == login["user"]["id"], f"status={status}")
status, list_ = call("GET", "/accounts", device_token)
check("device token 可访问读接口", status == 200 and isinstance(list_.get("items"), list), f"status={status}")

status, created = call("POST", "/accounts", access, {"name": "S4-TCP-客户", "tax_no": "91310000123456789X", "internal_note": "TCP 内部备注"})
account_id = (created.get("account") or {}).get("id")
check("admin 创建客户成功", status == 200 and created.get("status") == "created" and account_id, f"status={status} {json.dumps(created, ensure_ascii=False)[:120]}")
status, detail = call("GET", f"/accounts/{account_id}", device_token)
check("admin/设备 token 读取客户全量（税号/内部备注不掩码）",
      status == 200 and detail.get("tax_no") == "91310000123456789X" and detail.get("internal_note") == "TCP 内部备注",
      f"status={status}")

status, _ = call("POST", "/auth/logout", access)
check("登出成功", status == 200, f"status={status}")
status, body = call("GET", "/auth/me", access)
check("登出后旧 access → 401", status == 401 and body.get("error") == "UNAUTHORIZED", f"status={status}")

print(f"LIVE-SUMMARY {{\"passed\":{PASS},\"failed\":{FAIL},\"device_id\":\"{device_id}\"}}")
sys.exit(2 if FAIL else 0)
PY
  then
    echo "- FAIL 真实 TCP 冒烟失败（server 日志见下）"
    tail -30 "$WORK/server.log"
    kill "$SERVER_PID" 2>/dev/null || true
    SERVER_PID=""
    return 1
  fi
  echo '```'
  echo
  kill "$SERVER_PID" 2>/dev/null || true
  wait "$SERVER_PID" 2>/dev/null || true
  SERVER_PID=""
}

main() {
  echo "# S4 横切门禁证据"
  echo
  echo "- 生成时间：$(date -Iseconds)"
  echo "- 命令：\`bash scripts/s4_evidence.sh\`"
  echo "- 主机：$(uname -srm)"
  echo "- 工具链：$(rustc --version 2>/dev/null || echo 'rustc 不可用')；$(cargo --version 2>/dev/null || echo 'cargo 不可用')"
  echo "- 范围：M7 鉴权 → M10 审计 → M11 缓存失效、RBAC/scope、字段掩码、只追加触发器、登录/会话/设备 token"
  echo
  run_workspace_tests || exit 1
  run_s4_tests || exit 1
  run_static_check || exit 1
  run_live_tcp_smoke || exit 1
}

if main | tee "$OUT"; then
  :
else
  echo "- FAIL 证据生成中断（见上方输出）" | tee -a "$OUT"
  exit 1
fi

pass="$(grep -c '^PASS ' "$OUT" || true)"
fail="$(grep -c '^FAIL ' "$OUT" || true)"
if ! grep -q 'LIVE-SUMMARY {"passed":.*"failed":0' "$OUT"; then
  echo "- FAIL 未找到全 PASS 的 LIVE-SUMMARY 行" | tee -a "$OUT"
  exit 1
fi
if [ "${fail:-0}" -ne 0 ]; then
  echo "- FAIL 存在 FAIL 断言：$fail 条" | tee -a "$OUT"
  exit 1
fi
if [ "${pass:-0}" -lt 12 ]; then
  echo "- FAIL PASS 断言数不足：$pass（阈值 12）" | tee -a "$OUT"
  exit 1
fi

{
  echo "## 5. 结论"
  echo
  echo "- 写入链：\`store::write\` 在同一事务内执行 M7（角色+scope）→ 业务写入 → M10 审计 → M11 \`cache_epoch\`；注入审计 INSERT 失败后业务行、\`row_version\`、\`change_log\`、\`cache_epoch\` 全部回滚。"
  echo "- 权限与掩码：服务端按角色/scope 裁剪；viewer 税号/手机/金额/内部备注全掩码，rep 税号与手机尾 4 位、内部备注与合同金额移除；\`_masked\`/\`_hidden\` 标明裁剪字段；机会/合同详情补 scope 403。"
  echo "- 不可见字段：rep 对 \`internal_note\` 的 PATCH 与 sync push 均静默忽略（HTTP 200 / applied），业务列不变，并写 \`audit(result=denied)\`。"
  echo "- 只追加：\`audit_log/stage_history/change_log/merge_log\` 的 UPDATE/DELETE 均被 \`append_only\` 触发器拒绝；\`saved_view\` 仅禁 DELETE（E18 裁定允许改 filter/sort/columns）。"
  echo "- 认证：无 token/伪造 token=401；跨用户/范围=403；device token 绑定 user；refresh 轮换旧 access 失效；登出后 401。"
  echo "- 断言计数：真实 TCP PASS=${pass}、FAIL=${fail}（19 条）；全量 Rust 测试 0 failed（计数见第 1 节），S4 定向用例 19 条（6+3+5+2+3）全绿。"
  echo
} | tee -a "$OUT"
