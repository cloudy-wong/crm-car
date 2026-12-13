#!/usr/bin/env bash
# S8.4 门禁（A/C/B）：测试 + 静态审计 + 报告自检 + 双实例/桌面同步 + 安装证据汇总。
# 用法：bash scripts/s8_4_evidence.sh
# 说明：本脚本不重新执行 tauri build（耗时且依赖网络/发行版工具）；若产物存在则校验并记录。
set -uo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

OUT=deliverables/evidence/s8.4-gate.txt
mkdir -p target/s8_4 deliverables/evidence
: > "$OUT"

say() { echo "$*" | tee -a "$OUT"; }
section() { say ""; say "## $*"; }
FAIL=0

run_log() {
  local name="$1"; shift
  local log="target/s8_4/${name}.log"
  say "\$ $*"
  "$@" > "$log" 2>&1
  local code=$?
  tail -n 25 "$log" | tee -a "$OUT"
  say "[exit=$code] log=$log"
  if [ "$code" -ne 0 ]; then FAIL=1; fi
  return 0
}

say "# S8.4-A/C/B 门禁 $(date -Iseconds)"
say "commit $(git rev-parse --short HEAD 2>/dev/null || echo unknown)"

section "1. verify.py 自检 + 报告自检"
run_log verify_selftest python3 kit/scripts/verify.py --selftest
run_log verify_report python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .

section "2. Rust 全量测试（workspace）"
say "\$ cargo test --workspace"
cargo test --workspace > target/s8_4/cargo-test.log 2>&1
code=$?
grep -E "^(running|test result):|^test result:" target/s8_4/cargo-test.log | tee -a "$OUT"
say "[exit=$code] log=target/s8_4/cargo-test.log"
[ "$code" -eq 0 ] || FAIL=1

section "3. S8.4 定向：DiskFiles / 附件持久化"
run_log s84_files cargo test -p crm-core --test s8_4_files
grep -E "^test |^test result:" target/s8_4/s84_files.log | tee -a "$OUT"

section "4. 桌面壳单测：保存命令/密钥引导"
run_log s84_desktop cargo test --manifest-path desktop/src-tauri/Cargo.toml --offline
grep -E "^test |^test result:" target/s8_4/s84_desktop.log | tee -a "$OUT"

section "5. Web 测试与类型检查"
run_log web_test pnpm --dir web test
grep -E "Test Files|Tests|✓ src" target/s8_4/web_test.log | tee -a "$OUT"
run_log web_tsc pnpm --dir web exec tsc --noEmit

section "6. 静态审计"
say "\$ python3 scripts/static_check.py --repo ."
python3 scripts/static_check.py --repo . > target/s8_4/static.json 2>&1
code=$?
jq '{ok, failures}' target/s8_4/static.json | tee -a "$OUT" || tail -5 target/s8_4/static.json | tee -a "$OUT"
say "[exit=$code] log=target/s8_4/static.json"
[ "$code" -eq 0 ] || FAIL=1

section "7. 桌面手测证据（文件/附件/密钥/托盘）"
EVID=deliverables/evidence/tauri-manual/s8.4
for f in "$EVID"/S8.4*; do
  [ -e "$f" ] || continue
  say "$(sha256sum "$f")"
  file "$f" | tee -a "$OUT"
done
if [ -f "$EVID/S8.4 全部客户.csv" ]; then
  say "CSV 前 8 字节：$(xxd -l 8 -p "$EVID/S8.4 全部客户.csv")（应为 efbbbf6e616d652c，UTF-8 BOM）"
fi
for f in target/s8_4/firstrun/master.key target/s8_4/firstrun/recovery.json; do
  [ -e "$f" ] && say "$(stat -c '%a %n' "$f")"
done
if compgen -G "target/s8_4/manual/blobs/blob/*/*/*" >/dev/null; then
  probe=$(strings target/s8_4/manual/blobs/blob/*/*/* 2>/dev/null | grep -c "S8.4 attachment persistence payload" || true)
  say "附件明文探针命中=$probe（应为 0）"
fi

section "8. 安装包产物与安装布局（存在则校验）"
PKG=$(ls -1 desktop/src-tauri/target/release/bundle/pacman/*.pkg.tar.zst 2>/dev/null | head -1)
if [ -n "${PKG:-}" ]; then
  say "产物：$PKG"
  sha256sum "$PKG" | tee -a "$OUT"
  file "$PKG" | tee -a "$OUT"
  pacman -Qip "$PKG" 2>&1 | tee -a "$OUT" || true
  say "文件清单（前 20 行）："
  bsdtar -tf "$PKG" 2>/dev/null | head -20 | tee -a "$OUT"
else
  say "未发现 pacman 产物（未执行 tauri build 或构建失败）"
fi
INSTALL_LOG=deliverables/evidence/s8.4-install.txt
if [ -f "$INSTALL_LOG" ]; then
  say "安装/卸载证据：$INSTALL_LOG"
  grep -E "pacman -U exit=|pacman -R exit=|pacman -Q：|结果：" "$INSTALL_LOG" | tee -a "$OUT" || true
fi
KEYRING_LOG=deliverables/evidence/s8.4-keyring.txt
if [ -f "$KEYRING_LOG" ]; then
  say "真实 keyring 证据：$KEYRING_LOG"
  grep -E "First|首次|重启|清理|label =" "$KEYRING_LOG" | head -8 | tee -a "$OUT" || true
fi

section "9. S8.4-B 同步：集成用例 + 真实 TCP 双实例"
run_log s84_sync_core cargo test -p crm-core --test s8_4_sync
grep -E "^test |^test result:" target/s8_4/s84_sync_core.log | tee -a "$OUT"
say "\$ bash scripts/s8_4_sync.sh"
bash scripts/s8_4_sync.sh > target/s8_4/s84_sync_e2e.log 2>&1
code=$?
grep -E "^(PASS|FAIL)|S84-SYNC-SUMMARY" target/s8_4/s84_sync_e2e.log | tee -a "$OUT"
say "[exit=$code] log=target/s8_4/s84_sync_e2e.log"
[ "$code" -eq 0 ] || FAIL=1
say "\$ bash scripts/s8_dual_sync.sh（S8 回归，默认 pull 语义不变）"
bash scripts/s8_dual_sync.sh > target/s8_4/s8_dual_sync.log 2>&1
code=$?
grep -E "^(PASS|FAIL)|DUAL-END-SUMMARY" target/s8_4/s8_dual_sync.log | tee -a "$OUT"
say "[exit=$code] log=target/s8_4/s8_dual_sync.log"
[ "$code" -eq 0 ] || FAIL=1

section "10. S8.4-B 桌面真实进程自动同步"
if [ -x desktop/src-tauri/target/debug/crm-desktop ] && [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ]; then
  say "\$ bash scripts/s8_4_desktop_sync.sh"
  bash scripts/s8_4_desktop_sync.sh > target/s8_4/s84_desktop_sync.log 2>&1
  code=$?
  grep -E "^(PASS|FAIL)|S84-DESKTOP-SUMMARY" target/s8_4/s84_desktop_sync.log | tee -a "$OUT"
  say "[exit=$code] log=target/s8_4/s84_desktop_sync.log"
  [ "$code" -eq 0 ] || FAIL=1
else
  say "未执行：缺 desktop 二进制或无图形会话（二进制/显示环境）"
  FAIL=1
fi

section "11. 汇总"
if [ "$FAIL" -eq 0 ]; then
  say "S8.4 门禁：PASS（各步骤 exit=0；A/C/B 产物与证据见上）"
else
  say "S8.4 门禁：FAIL（见上）"
fi
exit "$FAIL"
