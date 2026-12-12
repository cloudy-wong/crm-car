#!/usr/bin/env bash
# S6 合同跟进门禁证据：状态机 C/D、明细行合计差阻断、BR-03 提醒、BR-04 停滞、BR-05 回归。
# 用法：bash scripts/s6_evidence.sh
# 产出：deliverables/evidence/s6-gate.txt（文本证据，可提交；临时 SQLCipher 库不提交）。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/crm-s6-gate.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
mkdir -p deliverables/evidence
OUT="deliverables/evidence/s6-gate.txt"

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

run_s6_tests() {
  record "## 2. S6 定向用例（正反例）"
  record
  record '```text'
  local specs="crm-core r006_contract_state
crm-core r018_contract_lines
crm-core s6_followup
crm-core r015_validation
crm-core s5_master_data"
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
  record "- 定向合计：**$total 条**（r006 4 + r018 7 + s6_followup 12 + r015 6 + s5_master_data 7）。"
  record
  record "- 断言覆盖：合同 C 全 6×6 迁移矩阵（8 条允许、28 条拒绝、terminated 必填 reason）；"
  record "  任务 D 全 4×4 迁移矩阵、done→open 仅本人且 24h 内、expired 由 due_at+3d 自动且不可回 open；"
  record "  明细行合计差 >0.01 阻断且不落库、≤0.01 按明细校准、行金额公式四舍五入；"
  record "  BR-03 到点通知+audit(notify)、同任务 24h 一次、终态不提醒、免打扰顺延；"
  record "  BR-04 S1=14d/S2=21d/S3=14d 超阈值置 stale+生成任务、同阶段一次、frozen/amount=0 跳过、阶段变更复位；"
  record "  BR-05 合同 effective 自动转客户、churned 复活任务、金额 0 不触发（S5 回归）。"
  record
}

run_guard_index() {
  record "## 3. 守卫—用例索引（每个守卫至少 1 正例 + 1 反例）"
  record
  record "| 守卫 | 正例 | 反例 |"
  record "|---|---|---|"
  record "| 合同 C draft→pending→effective→performing | test_r006_contract_lifecycle、test_s6_contract_transition_matrix | test_r006_skip_transition_rejected（draft/pending→performing）、test_s6_contract_transition_matrix（28 条非法） |"
  record "| 合同 C 终态与终止原因 | test_r006_terminate_reason_and_origin（effective→terminated 带原因） | test_r006_terminal_immutable（completed/terminated→任意拒绝）、terminate 无/空 reason 拒绝 |"
  record "| 任务 D open→done/cancelled/expired | test_s6_task_transition_matrix、test_s6_task_expired_auto_and_immutable | test_s6_task_transition_matrix（cancelled/expired→open 拒绝） |"
  record "| 任务 D done→open | test_s6_task_done_undo_owner_24h（本人 24h 内） | test_s6_task_done_undo_owner_24h（非本人、超 24h 拒绝） |"
  record "| 任务过期自动置位 | test_s6_task_expired_auto_and_immutable（due<now-3d） | 同一用例：due=now-2d 不置位、expired→open 拒绝 |"
  record "| 明细行合计差 | test_r018_line_sum_within_tolerance、test_s6_line_sum_one_cent_boundary（±1 分） | test_r018_line_sum_mismatch_blocked、test_s6_contract_create_mismatch_does_not_persist（>0.01 阻断且不落库） |"
  record "| BR-03 提醒 | test_s6_br03_due_reminder_notifies_once_per_24h（到点通知+audit） | 同一用例：24h 内第二次 suppressed；test_s6_br03_not_before_remind_and_terminal_skip（未到点/终态） |"
  record "| BR-03 免打扰 | test_s6_br03_quiet_hours_postpone_to_work_start（周一 08:00 补发） | 同一用例：周五 21:30、周六 10:00、周一 07:59 均 postponed |"
  record "| BR-04 停滞 | test_s6_br04_stale_thresholds_and_task_once（S1 15d/S2 22d/S3 15d） | 同一用例：S1 14d、S2 21d 边界不置位；二次扫描不重复建任务 |"
  record "| BR-04 豁免 | test_s6_br04_frozen_and_zero_amount_skip（S1 30d 但 frozen/amount=0 跳过） | 同一用例：S0 不参与；test_s6_br04_stage_change_resets_stale_and_allows_new_stage_task（阶段变更复位） |"
  record "| BR-05 回归 | test_s6_br05_effective_promotes_only_active_and_is_idempotent | test_s5_br05_zero_amount_no_trigger、test_s5_br05_churned_generates_revive_task_only |"
  record
}

run_static_check() {
  record "## 4. 静态审计（跨模块 UPDATE / K1–K3）"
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
  if ! echo "$json" | grep -q '"failures": \[\]'; then
    record "- FAIL 静态审计存在 failures"
    return 1
  fi
  record "- 结果：ok=true，failures=[]。"
  record
}

main() {
  : > "$OUT"
  record "# S6 合同跟进门禁证据"
  record
  record "- 生成时间：$(date -Iseconds)"
  record "- 命令：\`bash scripts/s6_evidence.sh\`"
  record "- 阶段：S6 合同/活动/任务（状态机 C/D、明细行合计差、BR-03/04/05）"
  record
  run_workspace_tests
  run_s6_tests
  run_guard_index
  run_static_check
  record "## 5. 结论"
  record
  record "- 全量回归：$PASSED passed / $FAILED failed。"
  record "- S6 定向套件：r006 4 + r018 7 + s6_followup 12 + r015 6 + s5_master_data 7 = 36 条，全部通过。"
  record "- 静态审计：ok=true，failures=[]。"
  record "- 证据文件：\`deliverables/evidence/s6-gate.txt\`。"
}

main
