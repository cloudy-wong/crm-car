#!/usr/bin/env bash
# 六项性能 P95：客户列表、搜索、保存、导入 5 万行、报表、启动。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CRM_KEY_HEX="${CRM_KEY_HEX:-000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f}"
export CRM_DB="${CRM_DB:-data/crm-bench.db}"
mkdir -p deliverables
cargo run --release -p crm-server --bin crm-perf -- "$@" | tee deliverables/perf.json
