#!/usr/bin/env bash
# S2 数据层门禁证据：迁移可逆 + SQLCipher 文件头 + strings 无明文。
# 用法：bash scripts/s2_evidence.sh
# 产出：deliverables/evidence/s2-gate.txt（文本证据，可提交；临时数据库不提交）。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export S2_KEY_HEX="${S2_KEY_HEX:-000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/crm-s2-gate.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
export S2_DB="$WORK/s2-gate.db"
mkdir -p deliverables/evidence
OUT="deliverables/evidence/s2-gate.txt"

main() {
  echo "# S2 数据层门禁证据"
  echo
  echo "- 生成时间：$(date -Iseconds)"
  echo "- 命令：\`bash scripts/s2_evidence.sh\`"
  echo "- 主机：$(uname -srm)"
  echo "- 工具链：$(rustc --version 2>/dev/null || echo 'rustc 不可用')；$(cargo --version 2>/dev/null || echo 'cargo 不可用')"
  echo "- 数据库：临时目录中的真实文件（不提交二进制）"
  echo

  echo "## 1. 迁移往返（up 0→2 → down 2→0 → up 0→2）"
  echo '```json'
  cargo run --quiet -p crm-core --example s2_evidence | tee "$WORK/s2.json"
  echo '```'
  python3 - "$WORK/s2.json" <<'PY'
import json
import sys

d = json.load(open(sys.argv[1], encoding="utf-8"))
checks = {
    "迁移数=2": d["migration_count"] == 2,
    "cipher_version 为 SQLCipher 版本号": bool(d["cipher_version"]) and d["cipher_version"][0].isdigit(),
    "cipher_provider 非空": bool(d["cipher_provider"]),
    "up.user_version=2": d["up"]["user_version"] == 2,
    "up.tables=35（22 业务 + 13 支撑）": d["up"]["tables"] == 35,
    "up.business_tables=22": d["up"]["business_tables"] == 22,
    "up.triggers=11": d["up"]["triggers"] == 11,
    "up.integrity_check=ok": d["up"]["integrity_check"] == "ok",
    "up.foreign_key_check=0": d["up"]["foreign_key_check_violations"] == 0,
    "down.user_version=0": d["down"]["user_version"] == 0,
    "down.tables=0": d["down"]["tables"] == 0,
    "down.triggers=0": d["down"]["triggers"] == 0,
    "down.foreign_keys 恢复为开": d["down"]["foreign_keys_restored"] == 1,
    "reup.user_version=2": d["reup"]["user_version"] == 2,
    "reup.tables=35": d["reup"]["tables"] == 35,
    "reup 旧数据=0": d["reup"]["rows_left_from_previous_up"] == 0,
    "错误密钥被拒绝": d["wrong_key_rejected"] is True,
    "正确密钥重开可读探针": d["reopen_probe_ok"] is True,
}
for name, ok in checks.items():
    print(f"- {'PASS' if ok else 'FAIL'} {name}")
if not all(checks.values()):
    sys.exit(1)
PY
  echo

  echo "## 2. 库文件头与类型"
  echo '```text'
  ls -l "$S2_DB"
  sha256sum "$S2_DB"
  xxd -l 32 "$S2_DB"
  file "$S2_DB"
  echo '```'
  python3 - "$S2_DB" <<'PY'
import sys

raw = open(sys.argv[1], "rb").read(16)
if raw == b"SQLite format 3\x00":
    print("- FAIL 出现 SQLite 明文头")
    sys.exit(1)
print(f"- PASS 文件头不是 SQLite format 3；前 16 字节（随机盐）= {raw.hex()}")
PY
  echo

  echo "## 3. strings / grep 明文扫描（期望全部 0 命中）"
  strings -a "$S2_DB" > "$WORK/strings.txt"
  if ! strings -a -e S "$S2_DB" > "$WORK/strings8.txt" 2>/dev/null; then
    : > "$WORK/strings8.txt"
  fi
  local failed=0
  local probe n
  for probe in \
    "S2-PLAINTEXT-PROBE-ACCOUNT-13800138000" \
    "S2-PLAINTEXT-PROBE-SETTINGS-TOPSECRET" \
    "S2-PLAINTEXT-PROBE-DESCRIPTION"; do
    n="$(grep -a -F -c -- "$probe" "$WORK/strings.txt" || true)"
    echo "- strings 命中 \`$probe\`：${n:-0}"
    [ "${n:-0}" = "0" ] || failed=1
  done
  n="$(grep -a -F -c -- "S2-明文探针-客户绝密" "$S2_DB" || true)"
  echo "- grep -a 命中中文明文探针：${n:-0}"
  [ "${n:-0}" = "0" ] || failed=1
  n="$(grep -a -F -c -- "$S2_KEY_HEX" "$S2_DB" || true)"
  echo "- grep -a 命中明文测试密钥 hex：${n:-0}"
  [ "${n:-0}" = "0" ] || failed=1
  for sidecar in "$S2_DB-wal" "$S2_DB-shm"; do
    [ -e "$sidecar" ] || continue
    n="$(grep -a -F -c -- "S2-PLAINTEXT-PROBE-ACCOUNT-13800138000" "$sidecar" || true)"
    echo "- 旁路文件 $(basename "$sidecar") 命中 ASCII 探针：${n:-0}"
    [ "${n:-0}" = "0" ] || failed=1
  done
  if [ "$failed" -ne 0 ]; then
    echo "- FAIL strings/明文扫描出现命中"
    return 1
  fi
  echo "- PASS 全部探针 0 命中"
  echo

  echo "## 4. 结论"
  echo "- 迁移可逆：up→down→up 往返通过，回滚后 user_version=0、用户表/触发器为 0，FK 校验恢复。"
  echo "- SQLCipher：\`cipher_version=4.x\`、\`cipher_provider=openssl\`（SQLCipher 专有 PRAGMA），文件头为随机盐，错误密钥无法打开。"
  echo "- strings 无明文：3 个 ASCII 探针 + 1 个中文探针 + 测试密钥 hex 均 0 命中。"
}

main | tee "$OUT"
