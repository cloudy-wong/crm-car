#!/usr/bin/env bash
# S3 同步门禁证据：双客户端（设备 A/B）设备注册 → A 推 → B 拉 → 不相交字段合并
# → 同字段冲突 → 墓碑 → 字段裁剪；并断言 change_id 幂等、since/seq 分页（limit=2）无重复无漏。
# 用法：bash scripts/s3_evidence.sh
# 产出：deliverables/evidence/s3-gate.txt（文本证据，可提交；临时数据库在临时目录，不提交）。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/crm-s3-gate.XXXXXX")"
SERVER_PID=""
trap 'if [ -n "$SERVER_PID" ]; then kill "$SERVER_PID" 2>/dev/null || true; fi; rm -rf "$WORK"' EXIT
mkdir -p deliverables/evidence
OUT="deliverables/evidence/s3-gate.txt"

run_workspace_tests() {
  echo "## 1. Rust 全量测试（含 sync_protocol / sync_api）"
  echo
  echo '```text'
  echo '$ cargo test --workspace'
  if ! cargo test --workspace >"$WORK/workspace.log" 2>&1; then
    grep -E "Running (unittests|tests/)|test result:|error\[|error:|FAILED" "$WORK/workspace.log" || tail -60 "$WORK/workspace.log"
    echo "- FAIL cargo test --workspace"
    return 1
  fi
  grep -E "Running (unittests|tests/)|test result:" "$WORK/workspace.log" | sed 's/^[[:space:]]*//'
  echo '```'
  echo
  echo "- 结果：全绿（0 failed）。"
  echo
}

run_s3_tests() {
  echo "## 2. S3 定向用例"
  echo
  echo '```text'
  for spec in "crm-core sync_protocol" "crm-server sync_api"; do
    set -- $spec
    echo "\$ cargo test -p $1 --test $2"
    if ! cargo test -p "$1" --test "$2" >"$WORK/$1-$2.log" 2>&1; then
      grep -E "test result:|FAILED|error" "$WORK/$1-$2.log" || tail -40 "$WORK/$1-$2.log"
      echo "- FAIL cargo test -p $1 --test $2"
      return 1
    fi
    grep -E "Running tests/|test result:" "$WORK/$1-$2.log" | sed 's/^[[:space:]]*//'
  done
  echo '```'
  echo
}

run_live_tcp_smoke() {
  echo "## 3. 真实 TCP 冒烟（启动 crm-server 二进制，Python 客户端走 127.0.0.1）"
  echo
  echo "- 目的：证明 server 二进制可启动、HTTP 监听可用、登录→设备注册→push/pull→幂等在真实网络栈上成立；"
  echo "  字段裁剪/冲突/墓碑/分页的全量断言在第 4 节（同 router，避免冒烟脚本膨胀）。"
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
  export CRM_DB="$WORK/live-s3.db"
  export CRM_KEY_HEX="${CRM_KEY_HEX:-000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f}"
  export CRM_ADMIN_PASSWORD="AdminPassw0rd!"
  export CRM_BIND="127.0.0.1:$port"
  cargo run --quiet -p crm-server --bin crm-server >"$WORK/server.log" 2>&1 &
  SERVER_PID=$!
  echo '```text'
  if ! python3 - "$port" <<'PY'
import json
import secrets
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


def call(method, path, token=None, body=None):
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(BASE + path, data=data, method=method)
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    if data is not None:
        req.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(req, timeout=10) as res:
            return res.status, json.loads(res.read() or b"{}")
    except urllib.error.HTTPError as err:
        return err.code, json.loads(err.read() or b"{}")


def ulid():
    alphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
    ts = int(time.time() * 1000)
    head = "".join(alphabet[(ts >> (5 * (9 - i))) & 31] for i in range(10))
    return head + "".join(alphabet[secrets.randbelow(32)] for _ in range(16))


# 等 server 就绪（编译已完成，通常 <2s）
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

status, login = call("POST", "/auth/login", body={"login": "admin", "password": "AdminPassw0rd!"})
check("真实 TCP：admin 登录成功且首登强制改密", status == 200 and login.get("must_change_pwd") is True, f"status={status}")
token = login["access_token"]

status, _ = call("POST", "/auth/change-password", token, {"old_password": "AdminPassw0rd!", "new_password": "LivePassw0rd!123"})
check("真实 TCP：改密成功", status == 200, f"status={status}")
status, me = call("GET", "/auth/me", token)
check("真实 TCP：改密后 must_change_pwd=false", status == 200 and me.get("must_change_pwd") is False, f"status={status}")

status, dev_a = call("POST", "/sync/devices", token, {"name": "TCP A", "platform": "linux"})
status_b, dev_b = call("POST", "/sync/devices", token, {"name": "TCP B", "platform": "web"})
check("真实 TCP：两台设备注册，令牌 64 位且不同",
      status == 200 and status_b == 200 and len(dev_a.get("token", "")) == 64 and dev_a.get("device_id") != dev_b.get("device_id"),
      f"{dev_a.get('device_id')} / {dev_b.get('device_id')}")

account_id = ulid()
change_id = ulid()
create = {
    "change_id": change_id, "entity": "account", "entity_id": account_id, "op": "upsert", "base_row_version": 0,
    "fields": {"name": "TCP冒烟客户", "tax_no": "91310000123456789X", "internal_note": "TCP-内部备注"},
    "base_fields": {},
}
status, pushed = call("POST", "/sync/changes", dev_a["token"], {"base_seq": 0, "changes": [create]})
result = (pushed.get("results") or [{}])[0]
check("真实 TCP：A 推离线创建 applied/row_version=1", status == 200 and result.get("status") == "applied" and result.get("row_version") == 1, json.dumps(result, ensure_ascii=False))

status, page = call("GET", "/sync/changes?since=0&limit=500", dev_b["token"])
item = next((c for c in page.get("changes", []) if c.get("entity_id") == account_id), None)
check("真实 TCP：B 拉取到 A 的创建且 device_id 为来源设备",
      status == 200 and item is not None and item.get("fields", {}).get("name") == "TCP冒烟客户" and item.get("device_id") == dev_a["device_id"],
      json.dumps(item, ensure_ascii=False)[:200] if item else "未拉到")

status, replay = call("POST", "/sync/changes", dev_a["token"], {"base_seq": 0, "changes": [create]})
again = (replay.get("results") or [{}])[0]
check("真实 TCP：同一 change_id 重推返回相同结果", status == 200 and again == result, json.dumps(again, ensure_ascii=False))
status, page2 = call("GET", "/sync/changes?since=0&limit=500", dev_b["token"])
same = [c for c in page2.get("changes", []) if c.get("entity_id") == account_id]
check("真实 TCP：重推不新增 change_log（仍 1 条）", status == 200 and len(same) == 1, f"count={len(same)}")

status, update = call("POST", "/sync/changes", dev_a["token"], {"base_seq": 0, "changes": [{
    "change_id": ulid(), "entity": "account", "entity_id": account_id, "op": "upsert", "base_row_version": 1,
    "fields": {"name": "TCP冒烟客户-改名"}, "base_fields": {"name": "TCP冒烟客户"},
}]})
upd = (update.get("results") or [{}])[0]
status, page3 = call("GET", "/sync/changes?since=0&limit=500", dev_b["token"])
latest = [c for c in page3.get("changes", []) if c.get("entity_id") == account_id][-1]
check("真实 TCP：A 改名 applied/row_version=2 且 B 拉到新值",
      status == 200 and upd.get("status") == "applied" and upd.get("row_version") == 2 and latest.get("fields", {}).get("name") == "TCP冒烟客户-改名",
      json.dumps(upd, ensure_ascii=False))

status, sync_status = call("GET", "/sync/status", dev_b["token"])
check("真实 TCP：/sync/status 可见 last_sync_at 且 conflict=0",
      status == 200 and sync_status.get("last_sync_at") and sync_status.get("conflict_count") == 0,
      json.dumps(sync_status, ensure_ascii=False))

print(f"LIVE-SUMMARY {{\"passed\":{PASS},\"failed\":{FAIL}}}")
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
  echo "- server 进程已退出；数据库为临时文件，不提交。"
  echo
}

run_dual_client() {
  echo "## 4. 双客户端演练（同一 axum 路由，设备 A/B 独立令牌）"
  echo
  echo "- 客户端 A：设备令牌（Arch 桌面 A，manager 用户）"
  echo "- 客户端 B：设备令牌（Web 浏览器 B，manager 用户）"
  echo "- 观察者：manager / rep / viewer 三种角色的会话令牌；admin 会话用于游标全量校验"
  echo
  echo '```text'
  echo '$ cargo run --quiet -p crm-server --example s3_evidence'
  cargo run --quiet -p crm-server --example s3_evidence
  echo '```'
  echo
}

main() {
  echo "# S3 同步门禁证据"
  echo
  echo "- 生成时间：$(date -Iseconds)"
  echo "- 命令：\`bash scripts/s3_evidence.sh\`"
  echo "- 主机：$(uname -srm)"
  echo "- 工具链：$(rustc --version 2>/dev/null || echo 'rustc 不可用')；$(cargo --version 2>/dev/null || echo 'cargo 不可用')"
  echo "- 协议：sync-v1（\`specs/施工手册.md\` §5）；数据层：SQLCipher 临时库"
  echo
  run_workspace_tests || exit 1
  run_s3_tests || exit 1
  run_live_tcp_smoke || exit 1
  run_dual_client || exit 1
}

if main | tee "$OUT"; then
  :
else
  echo "- FAIL 证据生成中断（见上方输出）" | tee -a "$OUT"
  exit 1
fi

pass="$(grep -c '^PASS ' "$OUT" || true)"
fail="$(grep -c '^FAIL ' "$OUT" || true)"
if ! grep -q 'SUMMARY {"passed":.*"failed":0' "$OUT"; then
  echo "- FAIL 未找到全 PASS 的 SUMMARY 行" | tee -a "$OUT"
  exit 1
fi
if [ "${fail:-0}" -ne 0 ]; then
  echo "- FAIL 存在 FAIL 断言：$fail 条" | tee -a "$OUT"
  exit 1
fi
# 当前演练共 57 条断言；少于阈值说明脚本被裁剪或提前退出。
if [ "${pass:-0}" -lt 50 ]; then
  echo "- FAIL PASS 断言数不足：$pass（阈值 50）" | tee -a "$OUT"
  exit 1
fi

{
  echo "## 5. 结论"
  echo
  echo "- 真实 TCP：crm-server 二进制可启动；admin 首登改密、两台设备注册、A 推/B 拉与重推幂等在 127.0.0.1 网络栈上通过（11 条断言）。"
  echo "- 双客户端互通：设备 A/B 注册成功；A 推离线创建、B 拉取字段完整；A/B 旧版本不相交字段 \`merged\`；同字段 \`conflict\` 进入 \`conflict\` 表并可裁决。"
  echo "- 幂等：同一 \`change_id\` 重推创建/冲突/删除，返回结果与首次一致，\`change_log\` 行数与 \`row_version\` 不变；冲突重推不重复建冲突行。"
  echo "- 游标：\`limit=2\` 分页 4 页（2/2/2/1），\`seq\` 严格递增、无重复、覆盖全部 change_log 行；\`since=max_seq\` 返回空页。"
  echo "- 墓碑：删除只置 \`deleted_at\` 并写 1 条 \`op=delete\` 日志，业务行仍存在；另一端拉到 \`deleted_at\`。"
  echo "- 字段裁剪：rep 拉取税号尾 4 位、内部备注移除；manager 看全量；viewer 税号全掩码。"
  echo "- 断言计数：PASS=${pass}、FAIL=${fail}。"
  echo
} | tee -a "$OUT"
