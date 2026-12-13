#!/usr/bin/env bash
# S8.2 门禁：Clock 注入、密钥来源、备份调度/RPO/RTO、真实浏览器 PNG 导出。
# 证据落 deliverables/evidence/s8.2-gate.txt；PNG 落 deliverables/evidence/png/chart-export.png。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CRM_KEY_HEX="${CRM_KEY_HEX:-000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f}"
OUT="deliverables/evidence/s8.2-gate.txt"
mkdir -p deliverables/evidence/png target/s8_2

{
  echo "# S8.2 门禁 $(date -Is)"
  echo "commit $(git rev-parse --short HEAD 2>/dev/null || echo no-git)"
  echo

  echo "## 1. 定向测试（Clock / 备份 / 密钥来源）"
  cargo test -q -p crm-core --test s8_backup 2>&1 | tail -10
  cargo test -q -p crm-core --test sync_protocol 2>&1 | tail -6
  cargo test -q -p crm-server --lib 2>&1 | tail -8
  cargo test -q -p crm-server --test sync_api 2>&1 | tail -8
  echo

  echo "## 2. 真实 Chromium（Blink）PNG 导出"
  ESBUILD="$(find web/node_modules/.pnpm -path '*/esbuild/bin/esbuild' 2>/dev/null | sort | tail -1)"
  test -n "$ESBUILD"
  "$ESBUILD" web/src/charts.ts --bundle --format=iife --global-name=Charts --outfile=target/s8_2/charts.js >/dev/null
  node scripts/png_export_check.mjs target/s8_2/charts.js deliverables/evidence/png/chart-export.png
  file deliverables/evidence/png/chart-export.png
  python3 - <<'PY'
from PIL import Image
im = Image.open("deliverables/evidence/png/chart-export.png").convert("RGB")
colors = im.getcolors(maxcolors=1 << 24) or []
non_white = sum(n for n, c in colors if c != (255, 255, 255))
print({"size": im.size, "non_white_pixels": non_white})
assert im.size == (720, 360), "PNG 尺寸必须是 720x360"
assert non_white > 1000, "PNG 不应是空白图"
PY
  echo

  echo "## 3. 备份 tick / RPO / RTO"
  cargo build -q -p crm-server --bin crm-backup
  if [ -f data/crm-bench.db ]; then
    DB=data/crm-bench.db
    echo "drill db=data/crm-bench.db（性能库 15 万客户/20 万联系人/30 万商机）"
  else
    DB=target/s8_2/drill-source.db
    rm -f "$DB"
    CRM_DB="$DB" cargo run -q -p crm-server --bin crm-seed -- --accounts 5000 --contacts 10000 --opps 10000 --activities 10000
    echo "drill db=$DB（5000 客户小库）"
  fi
  ROOT=target/s8_2/drill
  rm -rf "$ROOT" target/s8_2/drill-restore.db
  ./target/debug/crm-backup tick "$DB" "$ROOT" --now 2026-06-01T00:05:00Z
  ./target/debug/crm-backup tick "$DB" "$ROOT" --now 2026-06-01T01:05:00Z
  ./target/debug/crm-backup tick "$DB" "$ROOT" --now 2026-06-01T01:10:00Z
  echo "RPO：15 分钟 slot 任务正常时 ≤15min；每小时任务 ≤1h；每日全量 ≤24h"
  ls -la "$ROOT/daily" "$ROOT/hourly"

  ROOT15=target/s8_2/drill15
  rm -rf "$ROOT15"
  ./target/debug/crm-backup tick "$DB" "$ROOT15" --now 2026-06-01T00:05:00Z --slot-minutes 15 --slots-keep 4
  ./target/debug/crm-backup tick "$DB" "$ROOT15" --now 2026-06-01T00:20:00Z --slot-minutes 15 --slots-keep 4
  ./target/debug/crm-backup tick "$DB" "$ROOT15" --now 2026-06-01T00:20:00Z --slot-minutes 15 --slots-keep 4
  ls -la "$ROOT15/slots"

  echo "## 4. 生产密钥路径（0600 key file）"
  KEYFILE=target/s8_2/crm.key
  (umask 077; printf '%s\n' "$CRM_KEY_HEX" > "$KEYFILE")
  chmod 600 "$KEYFILE"
  env -u CRM_KEY_HEX CRM_KEY_FILE="$KEYFILE" ./target/debug/crm-backup verify "$ROOT/daily/crm-20260601.db" | tail -c 300
  echo
  chmod 644 "$KEYFILE"
  if env -u CRM_KEY_HEX CRM_KEY_FILE="$KEYFILE" ./target/debug/crm-backup verify "$ROOT/daily/crm-20260601.db" >/dev/null 2>&1; then
    echo "FAIL：0644 权限的 key file 被接受"
    exit 1
  else
    echo "PASS：0644 key file 被拒绝（要求 0600/0400）"
  fi
  chmod 600 "$KEYFILE"
  echo

  echo "## 5. 恢复演练（RTO）"
  START=$(date +%s%N)
  env -u CRM_KEY_HEX CRM_KEY_FILE="$KEYFILE" ./target/debug/crm-backup restore "$ROOT/hourly/crm-20260601T01.db" target/s8_2/drill-restore.db | tail -c 300
  END=$(date +%s%N)
  MS=$(( (END - START) / 1000000 ))
  echo "restore_ms=$MS"
  if [ "$MS" -lt 14400000 ]; then
    echo "RTO PASS：${MS}ms < 4h（本次数据集：$(basename "$DB")）"
  else
    echo "RTO FAIL：${MS}ms >= 4h"
    exit 1
  fi
  echo
  echo "## 结论"
  echo "PASS：Clock 注入、0600/0400 密钥文件、每日全量+15 分钟/每小时快照、真实 Chromium PNG、恢复清单一致"
} 2>&1 | tee "$OUT"
