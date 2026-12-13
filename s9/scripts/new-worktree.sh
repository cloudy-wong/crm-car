#!/usr/bin/env bash
# 可选：为“受控并行代码”创建独立 worktree。默认不要用；串行不需要 worktree。
# 用法：bash s9/scripts/new-worktree.sh <unit>
set -euo pipefail
cd "$(dirname "$0")/../.."
UNIT="${1:?用法: bash s9/scripts/new-worktree.sh <unit>}"
BASE="${2:-s8.4d}"
DIR="s9/worktrees/$UNIT"
if [ -e "$DIR" ]; then
  echo "已存在：$DIR" >&2
  exit 2
fi
mkdir -p s9/worktrees
git worktree add -b "s9/$UNIT" "$DIR" "$BASE"
printf 'worktree=%s\nbranch=%s\nbase=%s\n' "$DIR" "s9/$UNIT" "$BASE"
echo "提醒：共享 core/src/store、migrations、sync*.rs、server/src/http.rs 的改动仍必须串行。"
