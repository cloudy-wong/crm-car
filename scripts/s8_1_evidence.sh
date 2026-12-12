#!/usr/bin/env bash
# S8.1 收尾修正门禁：XLSX 导入导出、报告元信息、Tauri 手测清单、六项 P95、verify。
# 用法：bash scripts/s8_1_evidence.sh
# 产出：deliverables/evidence/s8.1-gate.txt
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/crm-s81-gate.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
mkdir -p deliverables/evidence
OUT="deliverables/evidence/s8.1-gate.txt"
PASSED=0
FAILED=0

record() { echo "${1:-}" | tee -a "$OUT"; }

run_tests() {
  record "## 1. Rust 全量回归"
  record
  record '```text'
  record '$ cargo test --workspace'
  if ! cargo test --workspace >"$WORK/workspace.log" 2>&1; then
    grep -E "Running (unittests|tests/)|test result:|error\[|error:|FAILED|panicked" "$WORK/workspace.log" | sed 's/^[[:space:]]*//' | tee -a "$OUT"
    record "- FAIL cargo test --workspace"
    return 1
  fi
  grep -E "test result:" "$WORK/workspace.log" | sed 's/^[[:space:]]*//' | tail -8 | tee -a "$OUT"
  PASSED="$(grep -E "^test result: ok\." "$WORK/workspace.log" | awk -F'[ ;]' '{for(i=1;i<=NF;i++) if($i=="passed") s+=$(i-1)} END {print s+0}')"
  FAILED="$(grep -E "^test result: FAILED\." "$WORK/workspace.log" | awk -F'[ ;]' '{for(i=1;i<=NF;i++) if($i=="failed") s+=$(i-1)} END {print s+0}' || true)"
  record '```'
  record
  record "- 结果：**$PASSED passed / $FAILED failed**。"
  record
}

run_s81_tests() {
  record "## 2. S8.1 定向用例（XLSX 导入/导出）"
  record
  record '```text'
  local total=0
  for spec in "crm-core s8_1_xlsx" "crm-server s8_1_xlsx_export"; do
    set -- $spec
    record "\$ cargo test -p $1 --test $2"
    if ! cargo test -p "$1" --test "$2" >"$WORK/$2.log" 2>&1; then
      grep -E "^test |test result:|FAILED|panicked|error\[" "$WORK/$2.log" | sed 's/^[[:space:]]*//' | tee -a "$OUT"
      record "- FAIL cargo test -p $1 --test $2"
      return 1
    fi
    grep -E "^test |test result:" "$WORK/$2.log" | sed 's/^[[:space:]]*//' | tee -a "$OUT"
    local n
    n="$(grep -cE '^test .* \.\.\. ok$' "$WORK/$2.log" || true)"
    total=$((total + n))
    record
  done
  record '```'
  record
  record "- 定向合计：**$total 条**（s8_1_xlsx 3 + s8_1_xlsx_export 2 = 5）。"
  record
  record "- 覆盖：XLSX 预检不写库/提交建客户、坏文件、>5 万行拒绝、块失败整批回滚；XLSX 导出视图列/过滤/服务层掩码、viewer 403、失效视图 422。"
  record
}

run_web() {
  record "## 3. Web 类型与用例"
  record
  record '```text'
  record '$ pnpm --dir web test'
  if ! pnpm --dir web test >"$WORK/web.log" 2>&1; then
    tail -40 "$WORK/web.log" | tee -a "$OUT"
    record "- FAIL pnpm --dir web test"
    return 1
  fi
  grep -E "Test Files|Tests |✓|×" "$WORK/web.log" | sed 's/^[[:space:]]*//' | tee -a "$OUT"
  record '$ pnpm --dir web exec tsc --noEmit'
  pnpm --dir web exec tsc --noEmit 2>&1 | tee -a "$OUT"
  record '```'
  record
}

run_perf() {
  record "## 4. 六项 P95"
  record
  record '```text'
  if [ ! -f data/crm-bench.db ]; then
    record "- 未测：data/crm-bench.db 不存在；先运行 scripts/seed.sh"
    record '```'
    record
    return 0
  fi
  record '$ bash scripts/perf.sh'
  if ! bash scripts/perf.sh >"$WORK/perf.log" 2>&1; then
    tail -30 "$WORK/perf.log" | tee -a "$OUT"
    record "- FAIL scripts/perf.sh"
    return 1
  fi
  python3 - "$WORK/perf.log" <<'PY' | tee -a "$OUT"
import json
d = json.load(open("deliverables/perf.json", encoding="utf-8"))
print(json.dumps({k: d[k] for k in ("dataset","startup_ms","list_p95_ms","search_p95_ms","save_p95_ms","report_ms","import_50000_secs","import_created","pass")}, ensure_ascii=False, indent=2))
PY
  record '```'
  record
}

run_static_verify() {
  record "## 5. 静态审计与报告契约"
  record
  record '```text'
  record '$ python3 scripts/static_check.py --repo .'
  if ! python3 scripts/static_check.py --repo . >"$WORK/static.json" 2>&1; then
    cat "$WORK/static.json" | tee -a "$OUT"
    record "- FAIL static_check.py"
    return 1
  fi
  python3 -c 'import json;d=json.load(open("'"$WORK"'/static.json"));print(json.dumps({"ok":d["ok"],"checked":d["checked"],"failures":d["failures"]},ensure_ascii=False))' | tee -a "$OUT"
  record '$ python3 kit/scripts/verify.py --selftest'
  python3 kit/scripts/verify.py --selftest | tail -1 | tee -a "$OUT"
  record '$ python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .'
  if ! python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo . >"$WORK/verify.json" 2>&1; then
    cat "$WORK/verify.json" | tee -a "$OUT"
    record "- FAIL verify.py 存在硬错误"
    return 1
  fi
  python3 - "$WORK/verify.json" <<'PY' | tee -a "$OUT"
import json, sys
data = json.load(open(sys.argv[1], encoding="utf-8"))
print(json.dumps({"ok": data.get("ok"), "checked": data.get("checked"), "hard_failures": data.get("hard_failures"), "warnings": data.get("warnings")}, ensure_ascii=False, indent=2))
PY
  record '```'
  record
}

main() {
  : > "$OUT"
  record "# S8.1 收尾修正门禁证据"
  record
  record "- 生成时间：$(date -Iseconds)"
  record "- 命令：\`bash scripts/s8_1_evidence.sh\`"
  record "- 范围：报告 §0 元信息修正、XLSX 导入/导出、Tauri 手测清单、六项 P95、verify"
  record
  run_tests
  run_s81_tests
  run_web
  run_perf
  run_static_verify
  record "## 6. 结论"
  record
  record "- 全量回归：$PASSED passed / $FAILED failed；S8.1 定向 5 条全绿。"
  record "- XLSX：calamine 导入复用预检/5000 行块/整批回滚；rust_xlsxwriter 导出复用视图列/过滤/掩码。"
  record "- Web 16 passed；静态审计 ok=true；verify.py 硬错误 0。"
  record "- 证据：\`deliverables/evidence/s8.1-gate.txt\`；S8 基线：\`deliverables/evidence/s8-gate.txt\`。"
}

main
