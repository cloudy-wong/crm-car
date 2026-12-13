#!/usr/bin/env bash
# 一键启动：同步服务 + Web。证书与 CORS 说明见报告 §0。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CRM_KEY_HEX="${CRM_KEY_HEX:-000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f}"
export CRM_DB="${CRM_DB:-data/crm-server.db}"
export CRM_BIND="${CRM_BIND:-127.0.0.1:8787}"
mkdir -p data
cargo run -p crm-server --bin crm-server &
SERVER_PID=$!
trap 'kill "$SERVER_PID" 2>/dev/null || true' EXIT
pnpm --dir web dev &
WEB_PID=$!
trap 'kill "$SERVER_PID" "$WEB_PID" 2>/dev/null || true' EXIT
wait
