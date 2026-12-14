#!/usr/bin/env bash
# 工作区自检：必需文件、占位符、绝对路径、队列格式、STATE 当前单元。
# 用法：bash release/scripts/workspace-selfcheck.sh
set -uo pipefail
cd "$(dirname "$0")/../.."
BASE="release"
FAIL=0

need=(
  README.md AGENTS.md STATE.md EXECUTION-CONTRACT.md AUDIT.md ROADMAP.md TASKS.md
  AGENT-PLAYBOOK.md CONTEXT-POLICY.md SESSION-PROTOCOL.md CHAIN.md
  ROOT-AGENTS-PATCH.md design/RELEASE-LAYOUT.md
  prompts/orchestrator.md prompts/phase-worker.md prompts/verifier.md
  handoff/TEMPLATE.md evidence/README.md
  scripts/full-gate.sh scripts/workspace-selfcheck.sh queue/CHAIN
)
for f in "${need[@]}"; do
  if [ ! -s "$BASE/$f" ]; then
    echo "MISSING/EMPTY release/$f"
    FAIL=1
  fi
done

for u in r0 r1 r2 r3 r4 r5 r6; do
  if [ ! -s "$BASE/prompts/units/$u.md" ]; then
    echo "MISSING release/prompts/units/$u.md"
    FAIL=1
  fi
done

if grep -RInE "TO[D]O|待[补]充|X[X]X|TB[D]" "$BASE" --include='*.md' --include='*.sh' \
  --exclude='workspace-selfcheck.sh' 2>/dev/null; then
  echo "PLACEHOLDER found"
  FAIL=1
fi

if grep -RIn "/mnt/persistent" "$BASE" --include='*.md' --include='*.sh' \
  --exclude='workspace-selfcheck.sh' 2>/dev/null; then
  echo "ABSOLUTE PATH found (workspace must stay portable)"
  FAIL=1
fi

if ! grep -qE '^enabled=[01]$' "$BASE/queue/CHAIN" || ! grep -qE '^next=R[0-6]$' "$BASE/queue/CHAIN"; then
  echo "bad release/queue/CHAIN (need enabled=0|1 and next=R0..R6)"
  FAIL=1
fi

if ! grep -q '当前单元' "$BASE/STATE.md"; then
  echo "STATE.md missing 当前单元"
  FAIL=1
fi

if [ "$FAIL" -eq 0 ]; then
  echo "WORKSPACE SELFCHECK PASS"
else
  echo "WORKSPACE SELFCHECK FAIL"
fi
exit "$FAIL"
