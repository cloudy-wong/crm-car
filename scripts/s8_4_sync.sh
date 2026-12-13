#!/usr/bin/env bash
# S8.4-B 双实例同步：真实 crm-server 进程 + 两份真实 SQLCipher 本地库（落盘文件）。
# 用法：bash scripts/s8_4_sync.sh
# 退出码 0 = 全部断言通过；2 = 有 FAIL。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/crm-s84-sync.XXXXXX")"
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

export CRM_DB="$WORK/server.db"
export CRM_KEY_HEX="000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"
export CRM_ADMIN_PASSWORD="AdminPassw0rd!"
export CRM_BIND="127.0.0.1:$PORT"

cargo run --quiet -p crm-server --bin crm-server >"$WORK/server.log" 2>&1 &
SERVER_PID=$!

ready=0
for _ in $(seq 1 160); do
  if curl -sf "http://127.0.0.1:$PORT/health" >/dev/null 2>&1; then ready=1; break; fi
  sleep 0.25
done
if [ "$ready" != 1 ]; then
  echo "FAIL crm-server 未就绪（日志尾部）"
  tail -40 "$WORK/server.log"
  exit 2
fi

echo "## 双实例同步端到端（真实 TCP 127.0.0.1:$PORT，两份 SQLCipher 本地库）"
echo
CRM_BASE="127.0.0.1:$PORT" CRM_SYNC_WORK="$WORK/local" \
  cargo run --quiet -p crm-server --example s8_4_sync
