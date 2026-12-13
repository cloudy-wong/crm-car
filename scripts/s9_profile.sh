#!/usr/bin/env bash
# S9.A4 可复现证据：启动闸门判定、旧库迁移成功/回滚、真实第二实例 exit 3、
# 以及桌面 HttpProfileApi 与 server 的 5 条请求契约。
# 全程走桌面同款 ProfileManager / ProfileApi 路径；不打印任何密码/token。
set -euo pipefail
cd "$(dirname "$0")/.."

for name in \
  s9_a4_boot_gate \
  s9_a4_migrate_legacy \
  s9_a4_migrate_rollback \
  s9_a4_second_instance
do
  echo "== core: $name =="
  cargo test -p crm-core --test s9_profiles "$name" -- --exact --nocapture
done

echo "== desktop: HttpProfileApi server 契约 =="
cargo test --manifest-path desktop/src-tauri/Cargo.toml \
  tests::test_http_profile_api_contract -- --exact --nocapture

echo "S9.A4 PROFILE EVIDENCE OK"
