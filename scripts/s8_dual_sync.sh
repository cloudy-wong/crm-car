#!/usr/bin/env bash
# S8 双端同步端到端：真实 crm-server 进程 + 桌面侧 core 本地 SQLCipher 库 + Web REST 会话。
# 用法：bash scripts/s8_dual_sync.sh
# 退出码 0 = 全部断言通过；2 = 有 FAIL。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/crm-s8-dual.XXXXXX")"
SERVER_PID=""
cleanup() {
  if [ -n "$SERVER_PID" ]; then kill "$SERVER_PID" 2>/dev/null || true; wait "$SERVER_PID" 2>/dev/null || true; fi
  rm -rf "$WORK"
}
trap cleanup EXIT

PORT="$(python3 - <<'PY'
import socket
s = socket.socket()
s.bind(("127.0.0.1", 0))
print(s.getsockname()[1])
s.close()
PY
)"

export CRM_DB="$WORK/dual.db"
export CRM_KEY_HEX="000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"
export CRM_ADMIN_PASSWORD="AdminPassw0rd!"
export CRM_BIND="127.0.0.1:$PORT"

cargo run --quiet -p crm-server --bin crm-server >"$WORK/server.log" 2>&1 &
SERVER_PID=$!

ready=0
for _ in $(seq 1 120); do
  if curl -sf "http://127.0.0.1:$PORT/health" >/dev/null 2>&1; then ready=1; break; fi
  sleep 0.25
done
if [ "$ready" != 1 ]; then
  echo "FAIL crm-server 未就绪（日志尾部）"
  tail -30 "$WORK/server.log"
  exit 2
fi

echo "## 双端同步端到端（真实 TCP 127.0.0.1:$PORT）"
echo
CRM_BASE="127.0.0.1:$PORT" cargo run --quiet -p crm-server --example s8_dual_end
