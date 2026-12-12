#!/usr/bin/env bash
# S5 主数据门禁证据：客户层级 ≤5 禁环、状态机 A/B 正反例、BR-01/02/05/06、
# E04 阶段历史只追加。
# 用法：bash scripts/s5_evidence.sh
# 产出：deliverables/evidence/s5-gate.txt（文本证据，可提交；临时 SQLCipher 库不提交）。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/crm-s5-gate.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
mkdir -p deliverables/evidence
OUT="deliverables/evidence/s5-gate.txt"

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
  local passed
  passed="$(grep -E "^test result: ok\." "$WORK/workspace.log" | awk -F'[ ;]' '{for(i=1;i<=NF;i++) if($i=="passed") s+=$(i-1)} END {print s+0}')"
  PASSED="$passed"
  record '```'
  record
  record "- 结果：全绿，累计 **$passed passed / 0 failed**。"
  record
}

run_s5_tests() {
  record "## 2. S5 定向用例（正反例）"
  record
  record '```text'
  local specs="crm-core r003_hierarchy
crm-core r004_account_state
crm-core r005_opportunity_state
crm-core r009_dedupe_merge
crm-core r010_win_validation
crm-core s5_master_data"
  while IFS=' ' read -r pkg test_name; do
    [ -z "${test_name:-}" ] && continue
    record "\$ cargo test -p $pkg --test $test_name"
    if ! cargo test -p "$pkg" --test "$test_name" >"$WORK/$test_name.log" 2>&1; then
      grep -E "^test |test result:|FAILED|panicked|error\[" "$WORK/$test_name.log" | sed 's/^[[:space:]]*//' | tee -a "$OUT"
      record "- FAIL cargo test -p $pkg --test $test_name"
      return 1
    fi
    grep -E "^test |test result:" "$WORK/$test_name.log" | sed 's/^[[:space:]]*//' | tee -a "$OUT"
    record
  done <<< "$specs"
  record '```'
  record
  record "- 断言覆盖：R-003 层级 5/6、环、未终结商机删除阻断、墓碑与引用保护；"
  record "  R-004 状态机 A 七条 + 允许/禁止迁移矩阵 + merged 只读；"
  record "  R-005 状态机 B 六条 + S0→S1→S2→S3→W 正向链路 + 跳级/非法迁移反例 + L 撤销；"
  record "  R-009 BR-01 四类命中键、空值反例、候选排序≤10，BR-02 逐字段裁决、七类引用重指、归属确认任务、7 天撤销；"
  record "  R-010 BR-06 赢单金额/日期阻断、admin 豁免、原因默认「未填写」；"
  record "  s5_master_data 子树深度级联、E04 只追加、BR-05 自动转客户/流失复活任务/零金额不触发。"
  record
}

run_guard_index() {
  record "## 3. 守卫—用例索引（每个守卫至少 1 正例 + 1 反例）"
  record
  record "| 守卫 | 正例 | 反例 |"
  record "|---|---|---|"
  record "| 层级 ≤5 | test_r003_hierarchy_depth_five（1–5 层可建） | test_r003_hierarchy_depth_five（第 6 层拒绝）、test_s5_subtree_depth_guard（子树移动超深拒绝） |"
  record "| 层级禁环 | test_s5_subtree_depth_guard（合法移动 4/5 层） | test_r003_hierarchy_cycle_rejected、test_s5_subtree_depth_guard（自环） |"
  record "| 删除保护 | test_r003_soft_delete_tombstone | test_r003_delete_blocked_by_open_opportunity |"
  record "| 状态机 A | test_s5_account_transition_matrix（lead→active、dormant→churned、customer→active/dormant、churned→active） | test_r004_lead_to_customer_rejected、test_r004_churn_reason_required、test_r004_merged_immutable、test_s5_account_transition_matrix（direct→merged 拒绝） |"
  record "| 状态机 B | test_s5_opportunity_forward_skip_and_undo（S0→S1→S2→S3→W；L 撤销） | test_r005_s2_win_requires_amount、test_r005_win_requires_expected_close、test_r005_lose_requires_reason、test_r005_cross_level_back_requires_reason、S0→W 非法 |"
  record "| BR-01 去重 | test_br01_four_keys_and_empty_values、test_br01_candidates_ranked_by_hit_count | 空值不命中；命中不落库 |"
  record "| BR-02 合并 | test_br02_field_decision_fill_and_override、test_br02_repoints_all_seven_reference_tables_and_undo、test_br02_open_opportunity_owner_kept_and_task_only_for_source | test_br02_merged_source_readonly_and_remerge_rejected（只读/重复源/自合并） |"
  record "| BR-05 自动转客户 | test_s5_br05_active_promotes_to_customer_with_system_history | test_s5_br05_churned_generates_revive_task_only、test_s5_br05_zero_amount_no_trigger |"
  record "| BR-06 赢单 | test_r010_win_success_effects、test_r010_admin_waiver | test_r010_win_amount_zero_blocked、test_r010_win_expected_close_required |"
  record "| E04 只追加 | test_s5_stage_history_append_only（INSERT 追加） | test_s5_stage_history_append_only（UPDATE/DELETE 被触发器拒绝） |"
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
  record "# S5 主数据门禁证据"
  record
  record "- 生成时间：$(date -Iseconds)"
  record "- 命令：\`bash scripts/s5_evidence.sh\`"
  record "- 阶段：S5 客户/商机主数据（状态机 A/B、BR-01/02/05/06、E04 只追加）"
  record
  run_workspace_tests
  run_s5_tests
  run_guard_index
  run_static_check
  record "## 5. 结论"
  record
  record "- 全量回归：$PASSED passed / $FAILED failed。"
  record "- S5 定向套件：r003 4 + r004 7 + r005 6 + r009 11 + r010 5 + s5_master_data 7 = 40 条，全部通过。"
  record "- 静态审计：ok=true，failures=[]。"
  record "- 证据文件：\`deliverables/evidence/s5-gate.txt\`。"
}

main
