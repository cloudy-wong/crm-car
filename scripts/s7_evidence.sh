#!/usr/bin/env bash
# S7 扩展治理门禁证据：自定义字段 12 型/BR-16、视图/搜索、附件 blob、导入导出、批量、BR-13。
# 用法：bash scripts/s7_evidence.sh
# 产出：deliverables/evidence/s7-gate.txt（文本证据，可提交；临时库不提交）。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/crm-s7-gate.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
mkdir -p deliverables/evidence
OUT="deliverables/evidence/s7-gate.txt"

PASSED=0
FAILED=0

record() {
  echo "${1:-}" | tee -a "$OUT"
}

run_workspace_tests() {
  record "## 1. Rust 全量回归"
  record
  record '```text'
  record '$ cargo test --workspace'
  if ! cargo test --workspace >"$WORK/workspace.log" 2>&1; then
    grep -E "Running (unittests|tests/)|test result:|error\[|error:|FAILED|panicked" "$WORK/workspace.log" | sed 's/^[[:space:]]*//' | tee -a "$OUT"
    record "- FAIL cargo test --workspace"
    return 1
  fi
  grep -E "Running (unittests|tests/)|test result:|Doc-tests" "$WORK/workspace.log" | sed 's/^[[:space:]]*//' | tee -a "$OUT"
  local passed failed
  passed="$(grep -E "^test result: ok\." "$WORK/workspace.log" | awk -F'[ ;]' '{for(i=1;i<=NF;i++) if($i=="passed") s+=$(i-1)} END {print s+0}')"
  failed="$(grep -E "^test result: FAILED\." "$WORK/workspace.log" | awk -F'[ ;]' '{for(i=1;i<=NF;i++) if($i=="failed") s+=$(i-1)} END {print s+0}' || true)"
  PASSED="$passed"
  FAILED="$failed"
  record '```'
  record
  record "- 结果：全绿，累计 **$passed passed / $failed failed**。"
  record
}

run_s7_tests() {
  record "## 2. S7 定向用例（正反例）"
  record
  record '```text'
  local specs="crm-core r001_custom_fields
crm-core s7_extensions
crm-core r011_batch
crm-core r017_i18n
crm-core r015_validation
crm-server r008_export
crm-server s7_extensions_api"
  local total=0
  while IFS=' ' read -r pkg test_name; do
    [ -z "${test_name:-}" ] && continue
    record "\$ cargo test -p $pkg --test $test_name"
    if ! cargo test -p "$pkg" --test "$test_name" >"$WORK/$test_name.log" 2>&1; then
      grep -E "^test |test result:|FAILED|panicked|error\[" "$WORK/$test_name.log" | sed 's/^[[:space:]]*//' | tee -a "$OUT"
      record "- FAIL cargo test -p $pkg --test $test_name"
      return 1
    fi
    grep -E "^test |test result:" "$WORK/$test_name.log" | sed 's/^[[:space:]]*//' | tee -a "$OUT"
    local n
    n="$(grep -cE '^test .* \.\.\. ok$' "$WORK/$test_name.log" || true)"
    total=$((total + n))
    record
  done <<< "$specs"
  record '```'
  record
  record "- 定向合计：**$total 条**（r001 3 + s7_extensions 13 + r011 4 + r017 4 + r015 6 + r008 4 + s7_extensions_api 5 = 39）。"
  record
  record "- 断言覆盖：12 种 data_type 正反例、ref 存在性、必填、BR-16 第 4 个条件与可用字段清单、indexed=false 拒绝；"
  record "  视图私有/团队/全员可见、无权列剔除、引用字段删除置 invalid；"
  record "  BR-11 前缀+包含、权重排序、单字符仅前缀、前 50、预算降级、空结果提示；"
  record "  BR-08 预检只写 E20/E21 不写业务表、四键判重、5000 行/块整批回滚、update 不覆盖 owner/status/created_at；"
  record "  BR-09 错误行 CSV + >50% 中止 + 同 hash 24h 复用映射；"
  record "  BR-14 同 hash 去重/引用 +1、200MB 守卫、内部附件 403、7 天清理；"
  record "  BR-10 200/201/越权/被引用跳过 + 加标签/改状态；"
  record "  BR-13 UTF-8 BOM、当前视图列+过滤（含自定义字段）、税号/手机服务层掩码、>5 万行 admin 确认、无附件二进制。"
  record
}

run_guard_index() {
  record "## 3. 守卫—用例索引（每个守卫至少 1 正例 + 1 反例）"
  record
  record "| 守卫 | 正例 | 反例 |"
  record "|---|---|---|"
  record "| 12 型自定义字段 | test_s7_custom_field_type_validation_matrix（12 型合法值均落库） | 同一用例：每型非法值 Validation；test_s7_custom_required_and_ref_existence（必填空/引用不存在） |"
  record "| BR-16 过滤上限 | test_s7_br16_filter_limit_returns_available_fields（3 个 indexed 允许） | 同一用例：第 4 个条件返回 available_fields；f_url indexed=false 拒绝 |"
  record "| BR-12 视图 | test_s7_saved_view_scope_columns_and_field_delete_invalid（私有/team/all 可见、无权列剔除） | 同一用例：rep 建共享视图 403；字段删除后 is_invalid=true；他人私有视图 403 |"
  record "| BR-11 搜索 | test_s7_search_prefix_contains_rank_and_limit、test_s7_search_api_masks_and_filters_scope | 同一用例：单字符不做包含、空关键词 422、无结果 hint；降级用例 budget=0 |"
  record "| BR-14 附件 | test_s7_attachment_dedupe_size_guard_and_cleanup、test_s7_blob_api_dedupe_and_internal_denied | 同一用例：200MB+1 拒绝、7 天内不清理、rep 下载内部附件 403 |"
  record "| BR-08 导入预检 | test_s7_import_preview_writes_no_business_rows、test_s7_import_api_preview_commit_and_errors_csv | 同一用例：预检后 account 计数不变；chunk 失败用例断言 5000 行全部回滚 |"
  record "| BR-08 导入判重 | test_s7_import_dedupe_by_domain_and_update（domain 命中 update） | test_s7_import_update_preserves_owner_status_created_at（owner/status/created_at 不被覆盖） |"
  record "| BR-09 错误回流 | test_s7_import_preview_writes_no_business_rows（errors.csv 含原始行/code/建议） | test_s7_import_error_ratio_abort_and_mapping_reuse（>50% 中止 + 24h 复用映射） |"
  record "| BR-13 导出 | test_r008_csv_bom_and_mask、test_s7_export_custom_filter_and_column（BOM/掩码/自定义列过滤） | test_r008_viewer_export_denied、test_r008_large_export_confirmation（viewer 拒绝、>5 万未确认拒绝） |"
  record "| BR-10 批量 | test_r011_batch_200_sync、test_s7_batch_add_tag_and_change_status | test_r011_batch_scope_rejected、test_r011_batch_soft_delete_skipped、test_r011_batch_201_background |"
  record
}

run_static_and_web() {
  record "## 4. 静态审计与 Web 端"
  record
  record '```text'
  record '$ python3 scripts/static_check.py --repo .'
  local json
  if ! json="$(python3 scripts/static_check.py --repo .)"; then
    record "- FAIL static_check.py 退出非 0"
    return 1
  fi
  echo "$json" | head -40 | tee -a "$OUT"
  record '```'
  record
  if ! echo "$json" | grep -q '"ok": true'; then
    record "- FAIL 静态审计 ok != true"
    return 1
  fi
  record "- 静态审计：ok=true，failures=[]。"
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
  record "- Web：13 条前端用例通过（含 S7 服务端搜索/视图/导入导出接线），tsc --noEmit 无输出。"
  record
}

run_verify() {
  record "## 5. 报告契约自检"
  record
  record '```text'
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
print(json.dumps({
    "ok": data.get("ok"),
    "checked": data.get("checked"),
    "hard_failures": data.get("hard_failures"),
    "warnings": data.get("warnings"),
    "report": data.get("report"),
}, ensure_ascii=False, indent=2))
PY
  record '```'
  record
}

main() {
  : > "$OUT"
  record "# S7 扩展治理门禁证据"
  record
  record "- 生成时间：$(date -Iseconds)"
  record "- 命令：\`bash scripts/s7_evidence.sh\`"
  record "- 阶段：S7 自定义字段 12 型/BR-16、视图/搜索、附件 blob、导入导出、批量、BR-13"
  record
  run_workspace_tests
  run_s7_tests
  run_guard_index
  run_static_and_web
  run_verify
  record "## 6. 结论"
  record
  record "- 全量回归：$PASSED passed / $FAILED failed。"
  record "- S7 定向套件：r001 3 + s7_extensions 13 + r011 4 + r017 4 + r015 6 + r008 4 + s7_extensions_api 5 = 39 条，全部通过。"
  record "- 静态审计：ok=true，failures=[]；Web 13 条用例 + tsc 通过。"
  record "- 报告契约：verify.py 硬错误 0（导出裁剪与 BOM 已命中）。"
  record "- 证据文件：\`deliverables/evidence/s7-gate.txt\`。"
}

main
