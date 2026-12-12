#!/usr/bin/env bash
# 造数：默认 10 万客户 / 20 万联系人 / 30 万商机 / 20 万活动（搜索与报表口径）。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CRM_KEY_HEX="${CRM_KEY_HEX:-000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f}"
export CRM_DB="${CRM_DB:-data/crm-bench.db}"
cargo run --release -p crm-server --bin crm-seed -- "$@"
