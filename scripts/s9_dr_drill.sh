#!/usr/bin/env bash
# S9.B4 容灾恢复演练（本地/内存后端；真实 S3/SFTP 无凭据时用 mock）。
# 退出码：0=PASS，非 0=FAIL。证据 JSON 写 s9/evidence/b4/drill/。
#
# 用法：
#   bash scripts/s9_dr_drill.sh --local
#   bash scripts/s9_dr_drill.sh --local --manifest-mismatch --degraded --bandwidth \
#        --verify-blobs --corrupt --smoke --onfailure
#   bash scripts/s9_dr_drill.sh --local --bandwidth 242.42
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/s9/evidence/b4/drill"
ARGS=()
while [ $# -gt 0 ]; do
  case "$1" in
    --out) OUT="$2"; shift 2 ;;
    --out=*) OUT="${1#--out=}"; shift ;;
    --local) shift ;;
    *) ARGS+=("$1"); shift ;;
  esac
done
mkdir -p "$OUT"

BIN="$ROOT/target/debug/crm-dr"
if [ ! -x "$BIN" ]; then
  echo "== build crm-dr =="
  (cd "$ROOT" && cargo build -p crm-server --bin crm-dr) || {
    echo "S9 DR DRILL FAIL · 无法构建 crm-dr"; exit 2;
  }
fi

echo "== crm-dr drill --local (out=$OUT) =="
"$BIN" drill --local --out "$OUT" "${ARGS[@]}"
code=$?
if [ "$code" -ne 0 ]; then
  echo "S9 DR DRILL FAIL · exit=$code · out=$OUT"
  exit "$code"
fi

python3 - "$OUT/summary.json" <<'PY'
import json, sys
path = sys.argv[1]
with open(path, encoding="utf-8") as f:
    data = json.load(f)
print("modes:")
for m in data.get("modes", []):
    print(f"  [{'PASS' if m.get('ok') else 'FAIL'}] {m.get('mode')} -> {m.get('path')}")
print("note:", data.get("note", ""))
print("S9 DR DRILL PASS" if data.get("ok") else "S9 DR DRILL FAIL")
sys.exit(0 if data.get("ok") else 1)
PY
summary_code=$?
if [ "$summary_code" -ne 0 ]; then
  echo "S9 DR DRILL FAIL · summary=$OUT/summary.json"
  exit "$summary_code"
fi
echo "evidence=$OUT"
exit 0
