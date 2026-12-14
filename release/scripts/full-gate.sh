#!/usr/bin/env bash
# 发行全量门禁：日志落 release/evidence/<unit>/，终端只回摘要。
# 用法：bash release/scripts/full-gate.sh <unit>
set -uo pipefail
cd "$(dirname "$0")/../.."

UNIT="${1:?用法: bash release/scripts/full-gate.sh <unit>}"
OUT="release/evidence/$UNIT"
mkdir -p "$OUT"
FAIL=0

run() {
  local name="$1"; shift
  local log="$OUT/${name}.log"
  echo "== $name =="
  "$@" >"$log" 2>&1
  local code=$?
  echo "[exit=$code] log=$log"
  tail -n 6 "$log"
  [ "$code" -eq 0 ] || FAIL=1
}

run cargo_test cargo test --workspace
run web_test pnpm --dir web test
run web_tsc pnpm --dir web exec tsc --noEmit
run fmt cargo fmt --all --check
run fmt_desktop cargo fmt --manifest-path desktop/src-tauri/Cargo.toml --check
run desktop_test cargo test --manifest-path desktop/src-tauri/Cargo.toml
run static python3 scripts/static_check.py --repo .
run verify_selftest python3 kit/scripts/verify.py --selftest
run verify_report python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .
run workspace bash release/scripts/workspace-selfcheck.sh

echo
if [ "$FAIL" -eq 0 ]; then
  echo "RELEASE GATE PASS · $UNIT · logs=$OUT"
else
  echo "RELEASE GATE FAIL · $UNIT · 见 $OUT/*.log"
fi
exit "$FAIL"
