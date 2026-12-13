#!/usr/bin/env bash
# S8.4-B 桌面自动同步实测：真实 desktop 进程 + 真实 crm-server + 本地 SQLCipher。
# 1) 本地离线建客户 → /sync/run 推到 server；
# 2) 远端改电话、本地改同一字段 → 本地 /conflicts 出现冲突 → 本地裁决 → 再同步收敛；
# 3) 后台循环（CRM_SYNC_INTERVAL_SECS=2）自动推送新建客户。
# 用法：bash scripts/s8_4_desktop_sync.sh
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/crm-s84-desktop.XXXXXX")"
SERVER_PID=""
DESKTOP_PID=""
cleanup() {
  if [ -n "$DESKTOP_PID" ]; then kill "$DESKTOP_PID" 2>/dev/null || true; wait "$DESKTOP_PID" 2>/dev/null || true; fi
  if [ -n "$SERVER_PID" ]; then kill "$SERVER_PID" 2>/dev/null || true; wait "$SERVER_PID" 2>/dev/null || true; fi
  rm -rf "$WORK"
}
trap cleanup EXIT

pick_port() {
  python3 - <<'PY'
import socket
s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()
PY
}
SPORT="$(pick_port)"; LPORT="$(pick_port)"
BIN="$PWD/desktop/src-tauri/target/debug/crm-desktop"
KEY="000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"
ADMIN_PWD="AdminPassw0rd!"
LOCAL_NEW_PWD="LocalE2ePass!123"
REMOTE="http://127.0.0.1:$SPORT"
LOCAL="http://127.0.0.1:$LPORT"
PASS=0; FAIL=0
check() { if [ "$2" = "1" ]; then PASS=$((PASS+1)); echo "PASS $1｜$3"; else FAIL=$((FAIL+1)); echo "FAIL $1｜$3"; fi; }
jget() { python3 -c "import sys,json;d=json.load(sys.stdin);print(eval('d'+sys.argv[1]))" "$1"; }

[ -x "$BIN" ] || { echo "FAIL 缺少桌面二进制：$BIN（先 cargo build --manifest-path desktop/src-tauri/Cargo.toml）"; exit 2; }

# ---- 1. 起真实 server ----
export CRM_DB="$WORK/server.db" CRM_KEY_HEX="$KEY" CRM_ADMIN_PASSWORD="$ADMIN_PWD"
export CRM_BIND="127.0.0.1:$SPORT"
cargo run --quiet -p crm-server --bin crm-server >"$WORK/server.log" 2>&1 &
SERVER_PID=$!
for _ in $(seq 1 160); do curl -sf "$REMOTE/health" >/dev/null 2>&1 && break; sleep 0.25; done
curl -sf "$REMOTE/health" >/dev/null || { echo "FAIL server 未就绪"; tail -30 "$WORK/server.log"; exit 2; }

# ---- 2. Web 会话 + 设备 token ----
LOGIN="$(curl -sS -X POST "$REMOTE/auth/login" -H 'Content-Type: application/json' -d "{\"login\":\"admin\",\"password\":\"$ADMIN_PWD\"}")"
RTOKEN="$(printf '%s' "$LOGIN" | jget '["access_token"]')"
if [ "$(printf '%s' "$LOGIN" | jget '["must_change_pwd"]')" = "True" ]; then
  curl -sS -X POST "$REMOTE/auth/change-password" -H "Authorization: Bearer $RTOKEN" -H 'Content-Type: application/json' \
    -d "{\"old_password\":\"$ADMIN_PWD\",\"new_password\":\"E2ePassw0rd!123\"}" >/dev/null
fi
DEV="$(curl -sS -X POST "$REMOTE/sync/devices" -H "Authorization: Bearer $RTOKEN" -H 'Content-Type: application/json' \
  -d '{"name":"Arch 桌面自动同步","platform":"linux"}')"
DEVICE_ID="$(printf '%s' "$DEV" | jget '["device_id"]')"
DEVICE_TOKEN="$(printf '%s' "$DEV" | jget '["token"]')"
check "设备 token 注册" "$([ ${#DEVICE_TOKEN} -eq 64 ] && echo 1 || echo 0)" "device=$DEVICE_ID"

start_desktop() {
  local interval="$1"
  CRM_DB="$WORK/desktop.db" CRM_KEY_HEX="$KEY" CRM_DISABLE_SECRET_SERVICE=1 \
  CRM_DISABLE_TRAY=1 \
  CRM_ADMIN_PASSWORD="$ADMIN_PWD" CRM_LOCAL_BIND="127.0.0.1:$LPORT" \
  CRM_SYNC_SERVER="$REMOTE" CRM_SYNC_TOKEN="$DEVICE_TOKEN" CRM_SYNC_INTERVAL_SECS="$interval" \
  CRM_WEB_DIST="$PWD/web/dist" \
    "$BIN" >"$WORK/desktop-$interval.log" 2>&1 &
  DESKTOP_PID=$!
  for _ in $(seq 1 200); do curl -sf "$LOCAL/health" >/dev/null 2>&1 && return 0; sleep 0.25; done
  echo "FAIL 桌面本地服务未就绪"; tail -40 "$WORK/desktop-$interval.log"; return 1
}
stop_desktop() { kill "$DESKTOP_PID" 2>/dev/null || true; wait "$DESKTOP_PID" 2>/dev/null || true; DESKTOP_PID=""; }

# ---- 3. 桌面（手动触发，interval=0） ----
start_desktop 0
LLOGIN="$(curl -sS -X POST "$LOCAL/auth/login" -H 'Content-Type: application/json' -d "{\"login\":\"admin\",\"password\":\"$ADMIN_PWD\"}")"
LTOKEN="$(printf '%s' "$LLOGIN" | jget '["access_token"]')"
if [ "$(printf '%s' "$LLOGIN" | jget '["must_change_pwd"]')" = "True" ]; then
  curl -sS -X POST "$LOCAL/auth/change-password" -H "Authorization: Bearer $LTOKEN" -H 'Content-Type: application/json' \
    -d "{\"old_password\":\"$ADMIN_PWD\",\"new_password\":\"$LOCAL_NEW_PWD\"}" >/dev/null
fi
LTOKEN="$(curl -sS -X POST "$LOCAL/auth/login" -H 'Content-Type: application/json' -d "{\"login\":\"admin\",\"password\":\"$LOCAL_NEW_PWD\"}" | jget '["access_token"]')"
API() { curl -sS -H "Authorization: Bearer $LTOKEN" -H 'Content-Type: application/json' "$@"; }

ACCOUNT="$(API -X POST "$LOCAL/accounts" -d '{"name":"桌面离线客户","phone":"13600000101"}')"
ACC_ID="$(printf '%s' "$ACCOUNT" | jget '["account"]["id"]')"
check "桌面本地离线创建" "$([ -n "$ACC_ID" ] && echo 1 || echo 0)" "account=$ACC_ID"

RUN1="$(API -X POST "$LOCAL/sync/run")"
check "手动同步推送到远端" "$(printf '%s' "$RUN1" | jget '["errors"]' | grep -q '\[\]' && echo 1 || echo 0)" "$RUN1"
SRV="$(curl -sS "$REMOTE/accounts/$ACC_ID" -H "Authorization: Bearer $RTOKEN")"
check "远端可见离线客户" "$([ "$(printf '%s' "$SRV" | jget '["name"]')" = "桌面离线客户" ] && echo 1 || echo 0)" "$SRV"

# ---- 4. 同字段冲突：远端先改，本地再改，同步进本地 conflict ----
curl -sS -X PATCH "$REMOTE/accounts/$ACC_ID" -H "Authorization: Bearer $RTOKEN" -H 'Content-Type: application/json' \
  -d '{"patch":{"phone":"13900000111"},"expected_row_version":1}' >/dev/null
API -X PATCH "$LOCAL/accounts/$ACC_ID" -d '{"patch":{"phone":"13900000222"}}' >/dev/null
RUN2="$(API -X POST "$LOCAL/sync/run")"
CONFLICTS="$(API "$LOCAL/conflicts")"
CID="$(printf '%s' "$CONFLICTS" | python3 -c 'import sys,json;items=json.load(sys.stdin)["items"];print(items[0]["id"] if items else "")')"
check "冲突进本地 conflict 表（UI 同一接口）" "$([ -n "$CID" ] && echo 1 || echo 0)" "conflict=$CID；$RUN2"

# 本地页面使用的裁决接口：保留本地
API -X POST "$LOCAL/conflicts/$CID/resolve" -d '{"resolution":"client"}' >/dev/null
RUN3="$(API -X POST "$LOCAL/sync/run")"
SRV2="$(curl -sS "$REMOTE/accounts/$ACC_ID" -H "Authorization: Bearer $RTOKEN")"
STATUS="$(API "$LOCAL/sync/status")"
check "本地裁决后远端收敛" "$([ "$(printf '%s' "$SRV2" | jget '["phone"]')" = "13900000222" ] && echo 1 || echo 0)" "phone=$(printf '%s' "$SRV2" | jget '["phone"]')；$RUN3"
check "本地无待裁决冲突" "$([ "$(printf '%s' "$STATUS" | jget '["conflict_count"]')" = "0" ] && echo 1 || echo 0)" "$STATUS"

stop_desktop

# ---- 5. 自动同步循环（interval=2）：只建客户，之后等待后台推送 ----
start_desktop 2
sleep 1
LLOGIN="$(curl -sS -X POST "$LOCAL/auth/login" -H 'Content-Type: application/json' -d "{\"login\":\"admin\",\"password\":\"$LOCAL_NEW_PWD\"}")"
LTOKEN="$(printf '%s' "$LLOGIN" | jget '["access_token"]')"
API() { curl -sS -H "Authorization: Bearer $LTOKEN" -H 'Content-Type: application/json' "$@"; }
AUTO="$(API -X POST "$LOCAL/accounts" -d '{"name":"自动同步客户","phone":"13600000202"}')"
AUTO_ID="$(printf '%s' "$AUTO" | jget '["account"]["id"]')"
AUTO_OK=0
for _ in $(seq 1 40); do
  CODE="$(curl -s -o "$WORK/auto.json" -w '%{http_code}' "$REMOTE/accounts/$AUTO_ID" -H "Authorization: Bearer $RTOKEN")"
  if [ "$CODE" = "200" ] && [ "$(jget '["name"]' < "$WORK/auto.json")" = "自动同步客户" ]; then AUTO_OK=1; break; fi
  sleep 0.5
done
check "后台循环自动推送（≤20s）" "$AUTO_OK" "account=$AUTO_ID"
stop_desktop

echo
echo "S84-DESKTOP-SUMMARY {\"passed\":$PASS,\"failed\":$FAIL}"
[ "$FAIL" -eq 0 ] || exit 2
