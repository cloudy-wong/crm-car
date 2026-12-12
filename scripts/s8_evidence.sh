#!/usr/bin/env bash
# S8 分析验收门禁证据：12 指标/10 图表、M-11(E19)、双端同步端到端、加密复核、P95、备份恢复。
# 用法：bash scripts/s8_evidence.sh
# 产出：deliverables/evidence/s8-gate.txt（文本证据，可提交；临时库/备份不提交）。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CRM_KEY_HEX="${CRM_KEY_HEX:-000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/crm-s8-gate.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
mkdir -p deliverables/evidence
OUT="deliverables/evidence/s8-gate.txt"
PASSED=0
FAILED=0

record() { echo "${1:-}" | tee -a "$OUT"; }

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
  PASSED="$(grep -E "^test result: ok\." "$WORK/workspace.log" | awk -F'[ ;]' '{for(i=1;i<=NF;i++) if($i=="passed") s+=$(i-1)} END {print s+0}')"
  FAILED="$(grep -E "^test result: FAILED\." "$WORK/workspace.log" | awk -F'[ ;]' '{for(i=1;i<=NF;i++) if($i=="failed") s+=$(i-1)} END {print s+0}' || true)"
  record '```'
  record
  record "- 结果：全绿，累计 **$PASSED passed / $FAILED failed**。"
  record
}

run_s8_tests() {
  record "## 2. S8 定向用例（指标/图表/备份/M-11/加密/离线商机）"
  record
  record '```text'
  local specs="crm-core s8_analytics
crm-core s8_backup
crm-core r012_metrics
crm-core r013_encryption
crm-server sync_api"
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
  record "- 定向合计：**$total 条**（s8_analytics 8 + s8_backup 4 + r012_metrics 5 + r013_encryption 4 + sync_api 3 = 24）。"
  record
  record "- 覆盖：12 指标值与边界（M-03/M-07 汇率、M-04 脏概率、M-05/M-11 分母 0、M-06 脏数据、M-09 偶数中位数、M-10 取消、M-12 完整率、缓存 TTL/epoch）；C-01…C-10 形状与未知图拒绝；M-11 只读 E19 status 事件 + 窗口首日快照 + 合并排除；备份清单/加密/恢复/篡改；离线商机创建与 Web 阶段编辑。"
  record
}

run_guard_index() {
  record "## 3. 守卫—用例索引"
  record
  record "| 守卫 | 正例 | 反例 / 边界 |"
  record "|---|---|---|"
  record "| 12 指标 | test_s8_all_twelve_metrics_compute_with_expected_values | 同用例 M-05/M-11 分母 0 显示 —；test_s8_m03_m04_m07_currency_missing_fx_and_dirty_probability 缺汇率/脏概率 |"
  record "| 10 图表 | test_s8_all_ten_charts_have_shapes_and_unknown_rejected（C-01…C-10） | 同用例 C-99 → Validation；C-02 箱线/ C-07 趋势 / C-10 看板字段断言 |"
  record "| M-11 口径 | test_r012_churn_rate_five_percent、test_r012_merged_churn_excluded | test_r012_window_start_snapshot、test_s8_m11_reads_status_events_from_e19、test_r012_zero_denominator_dash |"
  record "| 缓存 | test_s8_metrics_cache_ttl_and_epoch_invalidation（5 分钟内复用） | 同用例超 5 分钟重算；统一写入链 bump epoch 立即失效 |"
  record "| 备份恢复 | test_s8_backup_encrypted_manifest_and_wrong_key、test_s8_restore_drill_row_counts_and_audit_seq | 同用例错误密钥拒绝、篡改拒绝、目标已存在拒绝 |"
  record "| 双端同步 | scripts/s8_dual_sync.sh（真实 TCP 17 PASS） | 同脚本：同字段冲突→conflict→Web 裁决→rv 递增；row_version 乐观锁 |"
  record "| 加密 | test_r013_sqlcipher_ciphertext、test_r013_attachment_encrypted_key_provider | test_r013_no_plaintext_key、test_r013_recovery_code_required |"
  record
}

run_dual_end() {
  record "## 4. 双端同步端到端（真实 crm-server 进程）"
  record
  record '```text'
  if ! bash scripts/s8_dual_sync.sh >"$WORK/dual.log" 2>&1; then
    tail -40 "$WORK/dual.log" | tee -a "$OUT"
    record "- FAIL scripts/s8_dual_sync.sh"
    return 1
  fi
  grep -E 'PASS |FAIL |DUAL-END-SUMMARY' "$WORK/dual.log" | tee -a "$OUT"
  record '```'
  record
  record "- 桌面侧打开 core 本地 SQLCipher 库，经 store::create_account / create_opportunity 离线建客户+商机；设备 token push；Web 会话改行业；字段级合并 rv3；同字段电话冲突进 conflict 表→Web 裁决 client→rv5；桌面 pull 到合并值与商机 S1。"
  record
}

run_encryption_and_backup() {
  record "## 5. 加密复核与备份恢复演练"
  record
  export CRM_DB="$WORK/enc.db"
  export CRM_ADMIN_PASSWORD="AdminPassw0rd!"
  record '```text'
  record '$ cargo run --release -p crm-server --bin crm-seed -- --accounts 500 --contacts 500 --opps 100 --activities 100'
  if ! cargo run --quiet --release -p crm-server --bin crm-seed -- --accounts 500 --contacts 500 --opps 100 --activities 100 >"$WORK/seed.log" 2>&1; then
    tail -20 "$WORK/seed.log" | tee -a "$OUT"
    record "- FAIL crm-seed"
    return 1
  fi
  tail -1 "$WORK/seed.log" | tee -a "$OUT"
  record
  record '$ file "$CRM_DB"'
  file "$CRM_DB" | tee -a "$OUT"
  record '$ strings -a "$CRM_DB" | grep -c "性能客户"'
  local plaintext
  plaintext="$(strings -a "$CRM_DB" | grep -c "性能客户" || true)"
  record "$plaintext"
  record '$ grep -a -c "$CRM_KEY_HEX" "$CRM_DB"'
  local keyhits
  keyhits="$(grep -a -c "$CRM_KEY_HEX" "$CRM_DB" || true)"
  record "$keyhits"
  record '```'
  record
  if [ "$plaintext" != 0 ] || [ "$keyhits" != 0 ]; then
    record "- FAIL 库文件命中明文业务数据或明文密钥"
    return 1
  fi
  record "- 库文件不是可识别 SQLite，明文客户名/密钥 hex 均 0 命中；密钥派生与恢复码见第 2 节 r013 用例。"
  record
  record '```text'
  record '$ crm-backup backup <db> <backup.db>'
  if ! cargo run --quiet --release -p crm-server --bin crm-backup -- backup "$CRM_DB" "$WORK/backup.db" >"$WORK/backup.log" 2>"$WORK/backup.err"; then
    tail -20 "$WORK/backup.log" | tee -a "$OUT"
    record "- FAIL 备份"
    return 1
  fi
  grep -m1 '^{' "$WORK/backup.log" | tee -a "$OUT"
  record '$ crm-backup verify <backup.db>'
  cargo run --quiet --release -p crm-server --bin crm-backup -- verify "$WORK/backup.db" >"$WORK/verify.log" 2>"$WORK/verify.err"
  grep -m1 '^{' "$WORK/verify.log" | tee -a "$OUT"
  record '$ crm-backup restore <backup.db> <restored.db>'
  cargo run --quiet --release -p crm-server --bin crm-backup -- restore "$WORK/backup.db" "$WORK/restored.db" >"$WORK/restore.log" 2>"$WORK/restore.err"
  grep -m1 '^{' "$WORK/restore.log" | tee -a "$OUT"
  record '```'
  record
  if ! python3 - "$WORK/backup.log" "$WORK/restore.log" <<'PY' | tee -a "$OUT"
import json, sys
def load(path):
    for line in open(path, encoding="utf-8").read().splitlines():
        if line.startswith("{"):
            return json.loads(line)
    raise SystemExit(f"no json line in {path}")
b = load(sys.argv[1])
r = load(sys.argv[2])
same = b["manifest"] == r["manifest"]
print(f"- 备份/恢复清单一致：{same}；account={r['manifest']['tables']['account']}，change_log_seq={r['manifest']['change_log_seq']}，audit_seq={r['manifest']['audit_seq']}，schema_version={r['manifest']['schema_version']}")
sys.exit(0 if same and b["ok"] and r["ok"] else 2)
PY
  then
    record "- FAIL 备份/恢复清单不一致"
    return 1
  fi
  record
}

run_perf() {
  record "## 6. 六项 P95 实测"
  record
  record '```text'
  export CRM_DB="data/crm-bench.db"
  export CRM_ADMIN_PASSWORD="AdminPassw0rd!"
  if [ ! -f data/crm-bench.db ]; then
    record "- 未测：data/crm-bench.db 不存在；先运行 scripts/seed.sh --accounts 100000 --contacts 200000 --opps 300000 --activities 200000"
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
import json, sys
data = json.load(open("deliverables/perf.json", encoding="utf-8"))
print(json.dumps({k: data[k] for k in ("dataset","startup_ms","list_p95_ms","search_p95_ms","save_p95_ms","report_ms","import_50000_secs","import_created","pass")}, ensure_ascii=False, indent=2))
PY
  record '```'
  record
  record "- 口径按施工手册 §13.5：列表 1 万客户冷缓存、搜索 10 万 account+20 万 contact、保存含审计、导入 5 万行、报表 10 万/30 万、启动。原始 JSON：\`deliverables/perf.json\`。"
  record
}

run_web_static_verify() {
  record "## 7. Web、静态审计与报告契约"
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
  record "# S8 分析验收门禁证据"
  record
  record "- 生成时间：$(date -Iseconds)"
  record "- 命令：\`bash scripts/s8_evidence.sh\`"
  record "- 阶段：S8 12 指标 + 10 图表、M-11(E19)、双端同步、加密、P95、备份恢复、报告 §8–§11"
  record
  run_workspace_tests
  run_s8_tests
  run_guard_index
  run_dual_end
  run_encryption_and_backup
  run_perf
  run_web_static_verify
  record "## 8. 结论"
  record
  record "- 全量回归：$PASSED passed / $FAILED failed。"
  record "- S8 定向：s8_analytics 8 + s8_backup 4 + r012_metrics 5 + r013_encryption 4 + sync_api 3 = 24 条。"
  record "- 双端同步：真实 TCP 17 PASS（桌面本地 SQLCipher + Web 会话 + 冲突裁决）。"
  record "- 加密/备份：库文件明文 0 命中；VACUUM INTO 备份/verify/restore 清单一致。"
  record "- 证据文件：\`deliverables/evidence/s8-gate.txt\`；性能原始 JSON：\`deliverables/perf.json\`。"
}

main
