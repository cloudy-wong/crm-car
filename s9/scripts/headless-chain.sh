#!/usr/bin/env bash
# 备选：用 dsh headless 串行跑单元（独立进程，不是 GUI 顶层会话）。
# 默认 dry-run；确认后再加 --run。失败即停，不自动重试。
set -uo pipefail
cd "$(dirname "$0")/../.."
RUN=0
[ "${1:-}" = "--run" ] && RUN=1
UNITS=(
  S9.0A S9.0B S9.0C
  S9.A1 S9.A2 S9.A3 S9.A4 S9.A5 S9.A6
  S9.B1 S9.B2 S9.B3 S9.B4
  S9.12
)
PROMPT='用 s9/ 工作区执行 S9 单元 %s。先读 s9/STATE.md、s9/EXECUTION-CONTRACT.md、s9/ROADMAP.md。只做该单元；按 s9/prompts/phase-worker.md 起 fresh 子代理；门禁+独立验收 PASS 才提交/tag 并更新 STATE；FAIL 则写 STATE 并退出。不要读 crm-car-design/。'
mkdir -p s9/evidence/headless-chain
for unit in "${UNITS[@]}"; do
  msg=$(printf "$PROMPT" "$unit")
  echo "== $unit =="
  if [ "$RUN" -eq 0 ]; then
    echo "dsh headless \"$msg\""
    continue
  fi
  # headless 是独立进程；日志落盘，终端只看尾部。
  dsh headless "$msg" >"s9/evidence/headless-chain/${unit}.log" 2>&1
  code=$?
  echo "[exit=$code] log=s9/evidence/headless-chain/${unit}.log"
  tail -n 8 "s9/evidence/headless-chain/${unit}.log"
  if [ "$code" -ne 0 ]; then
    echo "链在 $unit 停止：exit=$code"
    exit "$code"
  fi
done
