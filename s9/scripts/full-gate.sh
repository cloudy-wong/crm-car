#!/usr/bin/env bash
# S9 全量门禁：日志落 s9/evidence/<unit>/，终端只回摘要。
# 用法：bash s9/scripts/full-gate.sh <unit> [--skip-desktop]
set -uo pipefail
cd "$(dirname "$0")/../.."
UNIT="${1:?用法: bash s9/scripts/full-gate.sh <unit> [--skip-desktop]}"
SKIP_DESKTOP=0
[ "${2:-}" = "--skip-desktop" ] && SKIP_DESKTOP=1
OUT="s9/evidence/$UNIT"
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
if [ "$SKIP_DESKTOP" -eq 0 ]; then
  run desktop_test cargo test --manifest-path desktop/src-tauri/Cargo.toml
fi
run static python3 scripts/static_check.py --repo .
run verify_selftest python3 kit/scripts/verify.py --selftest
run verify_report python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .

echo
if [ "$FAIL" -eq 0 ]; then
  echo "S9 GATE PASS · $UNIT · logs=$OUT"
else
  echo "S9 GATE FAIL · $UNIT · 见 $OUT/*.log"
fi
exit "$FAIL"
