#!/usr/bin/env bash
# CRM-Car R6 发行组装与自校验脚本。
#
# 用法（从仓库任意位置，脚本会定位到仓库根）：
#   bash scripts/release/assemble-release.sh                  # 组装 dist/crm-car-v<version>/
#   bash scripts/release/assemble-release.sh --dry-run        # 只做输入/前置检查，不写文件
#   bash scripts/release/assemble-release.sh --verify <目录>  # 对已组装发行包做自校验（只读）
#
# 可选参数/环境：
#   --stage-dir <dir>            暂存构建产物目录（默认 dist/r2；由 bash scripts/release.sh 产生）
#   --out-dir <dir>              输出目录（默认 dist/crm-car-v<version>）
#   RELEASE_ALLOW_DIRTY=1        受控覆盖工作树干净检查（组装预览/开发用，记录到 MANIFEST.md）
#   RELEASE_ALLOW_STALE_STAGE=1  受控覆盖「暂存产物基线 HEAD 必须等于当前 HEAD」（仅预览用，记录到 MANIFEST.md）
#
# 行为：
# - 组装前校验暂存目录 SHA256SUMS 自校验、BUILD-INFO 版本、当前 HEAD 与暂存基线一致、工作树干净；
# - 先清理旧的输出目录，再按 release/design/RELEASE-LAYOUT.md 复制产物/部署件/文档并生成
#   README.md、MANIFEST.md、SHA256SUMS；
# - 组装后立即执行与 --verify 相同的自校验：布局必需项、文档与仓库一致、sha256sum -c、
#   SHA256SUMS 覆盖与 MANIFEST 逐文件哈希/大小一致、禁带文件名/密钥特征扫描（含解包 pacman 与源码归档）；
# - 任一检查失败非 0 退出并清理部分输出；成功退出 0。
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT" || { echo "ERROR: 无法进入仓库根 $ROOT" >&2; exit 1; }

MODE="assemble"
DRY_RUN=0
VERIFY_DIR=""
STAGE_ARG=""
OUT_ARG=""
ALLOW_DIRTY="${RELEASE_ALLOW_DIRTY:-0}"
ALLOW_STALE_STAGE="${RELEASE_ALLOW_STALE_STAGE:-0}"

usage() {
  cat <<'EOF'
用法：
  bash scripts/release/assemble-release.sh [assemble] [--stage-dir DIR] [--out-dir DIR]
  bash scripts/release/assemble-release.sh --dry-run [--stage-dir DIR] [--out-dir DIR]
  bash scripts/release/assemble-release.sh --verify DIR
说明：
  assemble   从暂存产物（默认 dist/r2）组装 dist/crm-car-v<version>/ 并自校验。
  --dry-run  只检查输入与前置条件并打印计划，不写/不删任何文件。
  --verify   对已组装发行包做只读自校验；文件被篡改或布局/清单不一致时非 0 退出。
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    assemble) MODE="assemble" ;;
    --verify)
      [ "$#" -ge 2 ] || { echo "ERROR: --verify 需要发行包目录" >&2; exit 2; }
      MODE="verify"; VERIFY_DIR="$2"; shift ;;
    --verify=*) MODE="verify"; VERIFY_DIR="${1#--verify=}" ;;
    --dry-run) DRY_RUN=1 ;;
    --stage-dir)
      [ "$#" -ge 2 ] || { echo "ERROR: --stage-dir 需要目录" >&2; exit 2; }
      STAGE_ARG="$2"; shift ;;
    --out-dir)
      [ "$#" -ge 2 ] || { echo "ERROR: --out-dir 需要目录" >&2; exit 2; }
      OUT_ARG="$2"; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "ERROR: 未知参数: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

say() { printf '[assemble] %s\n' "$*"; }
die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }
require_cmd() {
  local name="$1" hint="${2:-}" resolved
  if ! resolved="$(command -v "$name" 2>/dev/null)" || [ -z "$resolved" ]; then
    die "缺少必需命令: $name${hint:+（$hint）}"
  fi
}
sha256_of() {
  local digest _
  read -r digest _ < <(sha256sum "$1") || die "无法计算 sha256: $1"
  printf '%s' "$digest"
}

for cmd in bash git python3 tar gzip bsdtar sha256sum stat find sort xargs grep diff cmp install mktemp; do
  require_cmd "$cmd"
done

# 解析版本/包名/pkgrel（以 desktop/src-tauri/tauri.conf.json 为准；与 check-versions.sh 一致）。
read -r VERSION PKGNAME PKGREL < <(python3 - "$ROOT/desktop/src-tauri/tauri.conf.json" <<'PY'
import json
import sys
from pathlib import Path

conf = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
pacman = conf.get("bundle", {}).get("linux", {}).get("pacman", {})
print(conf["version"], pacman.get("pkgname", "crm-car-bin"), str(pacman.get("pkgrel", "1")))
PY
) || die "解析 desktop/src-tauri/tauri.conf.json 失败"
[ -n "${VERSION:-}" ] && [ -n "${PKGNAME:-}" ] && [ -n "${PKGREL:-}" ] || die "无法读取版本/包名/pkgrel"

PKG_REL="arch/x86_64/${PKGNAME}-${VERSION}-${PKGREL}-x86_64.pkg.tar.zst"
SRC_REL="source/crm-car-${VERSION}-src.tar.gz"
WINDOWS_REL="windows/x86_64/CRM-Car_${VERSION}_x64-setup.exe"
ANDROID_REL="android/CRM-Car_${VERSION}_universal.apk"
STAGE="${STAGE_ARG:-${RELEASE_STAGE_DIR:-$ROOT/dist/r2}}"
OUT="${OUT_ARG:-${RELEASE_OUT_DIR:-$ROOT/dist/crm-car-v${VERSION}}}"
case "$STAGE" in /*) ;; *) STAGE="$ROOT/$STAGE" ;; esac
case "$OUT" in /*) ;; *) OUT="$ROOT/$OUT" ;; esac

VERIFY_TMP=""
PARTIAL_OUT=""
cleanup() {
  if [ -n "${VERIFY_TMP:-}" ] && [ -d "$VERIFY_TMP" ]; then
    rm -rf "$VERIFY_TMP" || true
  fi
  if [ -n "${PARTIAL_OUT:-}" ] && [ -d "$PARTIAL_OUT" ]; then
    rm -rf "$PARTIAL_OUT" || true
  fi
}
trap cleanup EXIT

DOC_FILES=(
  "INSTALL.md"
  "UPGRADE.md"
  "ROLLBACK.md"
  "DEPLOY.md"
  "KNOWN-LIMITATIONS.md"
  "THIRD-PARTY-NOTICES.md"
  "RELEASE-NOTES.md"
  "PLATFORM-CLIENTS.md"
  "README.md"
)
SYSTEMD_FILES=(
  "crm-server.service"
  "crm-server.env.example"
  "crm-backup.service"
  "crm-backup.timer"
  "README.md"
)
PROXY_FILES=(
  "nginx.conf"
  "caddy.Caddyfile"
  "runtime-config.js"
  "install-web.sh"
)

# 检查仓库输入与暂存产物；$1=1 时严格校验 HEAD/干净树，$1=0 时只告警（dry-run）。
check_inputs() {
  local strict="$1" f
  local missing=0
  [ -d "$STAGE" ] || { echo "FAIL: 缺少暂存产物目录: $STAGE（先运行 bash scripts/release.sh）" >&2; return 1; }
  for f in \
    "$STAGE/$PKG_REL" \
    "$STAGE/server/x86_64/crm-server" \
    "$STAGE/server/x86_64/crm-backup" \
    "$STAGE/server/x86_64/crm-dr" \
    "$STAGE/server/x86_64/optional/crm-seed" \
    "$STAGE/server/x86_64/optional/crm-perf" \
    "$STAGE/web/dist/index.html" \
    "$STAGE/$SRC_REL" \
    "$STAGE/$WINDOWS_REL" \
    "$STAGE/$ANDROID_REL" \
    "$STAGE/licenses/LICENSE" \
    "$STAGE/BUILD-INFO" \
    "$STAGE/MANIFEST.md" \
    "$STAGE/SHA256SUMS"; do
    [ -s "$f" ] || { echo "FAIL: 缺少或为空的暂存产物: ${f#$ROOT/}" >&2; missing=1; }
  done
  if ! compgen -G "$STAGE/server/migrations/*.sql" >/dev/null; then
    echo "FAIL: 缺少暂存迁移 SQL: ${STAGE#$ROOT/}/server/migrations/*.sql" >&2
    missing=1
  fi
  for f in "${DOC_FILES[@]}"; do
    [ -s "$ROOT/docs/release/$f" ] || { echo "FAIL: 缺少仓库发行文档: docs/release/$f" >&2; missing=1; }
  done
  [ -s "$ROOT/docs/release/SBOM.json" ] || { echo "FAIL: 缺少 docs/release/SBOM.json" >&2; missing=1; }
  [ -s "$ROOT/CHANGELOG.md" ] || { echo "FAIL: 缺少 CHANGELOG.md" >&2; missing=1; }
  [ -s "$ROOT/LICENSE" ] || { echo "FAIL: 缺少 LICENSE" >&2; missing=1; }
  for f in "${SYSTEMD_FILES[@]}"; do
    [ -s "$ROOT/scripts/systemd/$f" ] || { echo "FAIL: 缺少 scripts/systemd/$f" >&2; missing=1; }
  done
  for f in "${PROXY_FILES[@]}"; do
    [ -s "$ROOT/scripts/proxy/$f" ] || { echo "FAIL: 缺少 scripts/proxy/$f" >&2; missing=1; }
  done
  [ "$missing" -eq 0 ] || return 1

  # 暂存产物自校验（完整性）。
  if ! ( cd "$STAGE" && sha256sum -c --quiet SHA256SUMS ); then
    echo "FAIL: 暂存产物 SHA256SUMS 自校验失败: ${STAGE#$ROOT/}" >&2
    return 1
  fi
  local stage_sum_lines stage_files
  stage_sum_lines="$(wc -l <"$STAGE/SHA256SUMS" | tr -d ' ')"
  stage_files="$(cd "$STAGE" && find . -type f ! -name SHA256SUMS | wc -l | tr -d ' ')"
  if [ "$stage_sum_lines" != "$stage_files" ]; then
    echo "FAIL: 暂存 SHA256SUMS 覆盖数（$stage_sum_lines）与文件数（$stage_files）不一致" >&2
    return 1
  fi
  local bi_version
  bi_version="$(sed -n 's/^version=//p' "$STAGE/BUILD-INFO" | head -1)"
  if [ "$bi_version" != "$VERSION" ]; then
    echo "FAIL: 暂存 BUILD-INFO version=$bi_version 与期望 $VERSION 不一致" >&2
    return 1
  fi

  # 版本一致性与文档一致性（只读）。
  if [ -x "$ROOT/scripts/release/check-versions.sh" ] || [ -f "$ROOT/scripts/release/check-versions.sh" ]; then
    if ! bash "$ROOT/scripts/release/check-versions.sh" >/dev/null; then
      echo "FAIL: 版本一致性检查失败（scripts/release/check-versions.sh）" >&2
      return 1
    fi
  fi
  # 基线一致性：暂存产物必须由当前 HEAD 的干净树构建。
  local stage_head stage_clean head
  stage_head="$(sed -n 's/^head_commit=//p' "$STAGE/BUILD-INFO" | head -1)"
  stage_clean="$(sed -n 's/^worktree_clean=//p' "$STAGE/BUILD-INFO" | head -1)"
  head="$(git rev-parse HEAD 2>/dev/null)" || { echo "FAIL: 无法读取 git HEAD" >&2; return 1; }
  if [ "$stage_head" != "$head" ]; then
    if [ "$ALLOW_STALE_STAGE" = "1" ] && [ "$strict" = "1" ]; then
      say "WARN: 暂存产物基线 HEAD=$stage_head 不等于当前 HEAD=$head（RELEASE_ALLOW_STALE_STAGE=1 受控覆盖，仅用于预览）"
    elif [ "$strict" = "0" ]; then
      say "WARN: 暂存产物基线 HEAD=$stage_head 不等于当前 HEAD=$head（正式组装前必须重新运行 bash scripts/release.sh）"
    else
      echo "FAIL: 暂存产物不是基于当前 HEAD 构建（BUILD-INFO head_commit=$stage_head，当前 HEAD=$head）；请先在干净树重新运行 bash scripts/release.sh" >&2
      return 1
    fi
  fi

  local status_pre dirty_count=0
  status_pre="$(git status --porcelain 2>/dev/null || true)"
  if [ -n "$status_pre" ]; then
    dirty_count="$(printf '%s\n' "$status_pre" | wc -l | tr -d ' ')"
    if [ "$ALLOW_DIRTY" = "1" ]; then
      say "WARN: 工作区不是干净检出（$dirty_count 项；RELEASE_ALLOW_DIRTY=1 受控覆盖）"
    elif [ "$strict" = "1" ]; then
      printf '%s\n' "$status_pre" >&2
      echo "FAIL: 工作区不是干净检出（$dirty_count 项）；请先提交或清理后重试" >&2
      return 1
    else
      say "WARN: 工作区不是干净检出（$dirty_count 项；dry-run 仅告警）"
    fi
  fi
  return 0
}

verify_package() {
  local dir="$1"
  local f miss=0 fail=0
  local pkg="$dir/$PKG_REL"
  if [ ! -d "$dir" ]; then
    echo "FAIL: 发行包目录不存在: $dir"
    return 1
  fi
  echo "== 自校验：布局必需项 =="
  local required=(
    "README.md" "RELEASE-NOTES.md" "CHANGELOG.md" "MANIFEST.md" "SHA256SUMS" "BUILD-INFO"
    "$PKG_REL"
    "$WINDOWS_REL" "$ANDROID_REL"
    "server/x86_64/crm-server" "server/x86_64/crm-backup" "server/x86_64/crm-dr"
    "server/systemd/crm-server.service" "server/systemd/crm-server.env.example"
    "server/systemd/crm-backup.service" "server/systemd/crm-backup.timer"
    "server/proxy/nginx.conf" "server/proxy/caddy.Caddyfile"
    "server/proxy/runtime-config.js" "server/proxy/install-web.sh"
    "web/dist/index.html"
    "$SRC_REL"
    "docs/INSTALL.md" "docs/UPGRADE.md" "docs/ROLLBACK.md" "docs/DEPLOY.md" "docs/RELEASE-NOTES.md"
    "docs/KNOWN-LIMITATIONS.md" "docs/THIRD-PARTY-NOTICES.md" "docs/README.md" "docs/SBOM.json"
    "docs/CHANGELOG.md" "licenses/LICENSE"
    "docs/PLATFORM-CLIENTS.md"
  )
  for f in "${required[@]}"; do
    if [ ! -s "$dir/$f" ]; then
      echo "FAIL: 缺少发行文件: $f"
      miss=1
    fi
  done
  if ! compgen -G "$dir/server/migrations/*.sql" >/dev/null; then
    echo "FAIL: 缺少 server/migrations/*.sql"
    miss=1
  fi
  [ "$miss" -eq 0 ] || return 1

  for f in crm-server crm-backup crm-dr; do
    if [ ! -x "$dir/server/x86_64/$f" ]; then
      echo "FAIL: 服务端二进制不可执行: server/x86_64/$f"
      fail=1
    fi
  done
  if [ "$(head -c 2 "$dir/$WINDOWS_REL" 2>/dev/null)" != "MZ" ]; then
    echo "FAIL: Windows 安装包不是 PE 文件: $WINDOWS_REL"
    fail=1
  fi
  if ! unzip -l "$dir/$ANDROID_REL" >/dev/null 2>&1; then
    echo "FAIL: Android APK 不是合法 ZIP/APK: $ANDROID_REL"
    fail=1
  fi

  echo "== 自校验：文档与仓库一致（逐字节） =="
  local pair src dst
  for pair in \
    "docs/INSTALL.md:docs/release/INSTALL.md" \
    "docs/UPGRADE.md:docs/release/UPGRADE.md" \
    "docs/ROLLBACK.md:docs/release/ROLLBACK.md" \
    "docs/DEPLOY.md:docs/release/DEPLOY.md" \
    "docs/PLATFORM-CLIENTS.md:docs/release/PLATFORM-CLIENTS.md" \
    "docs/RELEASE-NOTES.md:docs/release/RELEASE-NOTES.md" \
    "RELEASE-NOTES.md:docs/release/RELEASE-NOTES.md" \
    "docs/KNOWN-LIMITATIONS.md:docs/release/KNOWN-LIMITATIONS.md" \
    "docs/THIRD-PARTY-NOTICES.md:docs/release/THIRD-PARTY-NOTICES.md" \
    "docs/README.md:docs/release/README.md" \
    "docs/SBOM.json:docs/release/SBOM.json" \
    "docs/CHANGELOG.md:CHANGELOG.md" \
    "CHANGELOG.md:CHANGELOG.md" \
    "licenses/LICENSE:LICENSE"; do
    dst="${pair%%:*}"; src="${pair#*:}"
    if [ ! -f "$ROOT/$src" ]; then
      echo "FAIL: 仓库源文档不存在: $src"
      fail=1
    elif ! cmp -s "$dir/$dst" "$ROOT/$src"; then
      echo "FAIL: 包内 $dst 与仓库 $src 不一致"
      fail=1
    fi
  done

  echo "== 自校验：sha256sum -c SHA256SUMS =="
  local sums_out sums_rc ok_count fail_count
  sums_out="$( cd "$dir" && LC_ALL=C sha256sum -c SHA256SUMS 2>&1 )"; sums_rc=$?
  ok_count="$(printf '%s\n' "$sums_out" | grep -c ': OK$' || true)"
  fail_count="$(printf '%s\n' "$sums_out" | grep -c ': FAILED$' || true)"
  echo "sha256sum_rc=$sums_rc ok=$ok_count failed=$fail_count"
  if [ "$sums_rc" -ne 0 ]; then
    printf '%s\n' "$sums_out" | grep -v ': OK$' | head -20
    echo "FAIL: SHA256SUMS 自校验失败"
    fail=1
  fi

  echo "== 自校验：MANIFEST/SHA256SUMS 覆盖与哈希自洽 =="
  if ! python3 - "$dir" "$VERSION" "$PKG_REL" <<'PY'
import hashlib
import re
import sys
from pathlib import Path

root = Path(sys.argv[1])
version = sys.argv[2]
pkg_rel = sys.argv[3]
failures = []

files = sorted(p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file())
expected_sums = set(files) - {"SHA256SUMS"}
expected_manifest = expected_sums - {"MANIFEST.md"}

sums_path = root / "SHA256SUMS"
parsed = {}
for idx, line in enumerate(sums_path.read_text(encoding="utf-8").splitlines(), start=1):
    m = re.match(r"^([0-9a-f]{64})  (.+)$", line)
    if not m:
        failures.append(f"[sha256sums] 第 {idx} 行格式非法: {line[:100]}")
        continue
    rel = m.group(2)
    if rel in parsed:
        failures.append(f"[sha256sums] 重复条目: {rel}")
    if rel.startswith("/") or ".." in Path(rel).parts:
        failures.append(f"[sha256sums] 非法路径: {rel}")
    parsed[rel] = m.group(1)
if set(parsed) != expected_sums:
    missing = sorted(expected_sums - set(parsed))
    extra = sorted(set(parsed) - expected_sums)
    if missing:
        failures.append(f"[sha256sums] 未覆盖文件: {', '.join(missing[:10])}")
    if extra:
        failures.append(f"[sha256sums] 条目指向不存在的文件: {', '.join(extra[:10])}")
for rel in sorted(expected_sums):
    actual = hashlib.sha256((root / rel).read_bytes()).hexdigest()
    if parsed.get(rel) != actual:
        failures.append(f"[sha256sums] 哈希不匹配: {rel}")

manifest = (root / "MANIFEST.md").read_text(encoding="utf-8")
rows = re.findall(r"^\| `([^`]+)` \| (\d+) \| `([0-9a-f]{64})` \| (.+) \|$", manifest, re.M)
manifest_paths = [r[0] for r in rows]
if len(set(manifest_paths)) != len(manifest_paths):
    failures.append("[manifest] 存在重复行")
if set(manifest_paths) != expected_manifest:
    missing = sorted(expected_manifest - set(manifest_paths))
    extra = sorted(set(manifest_paths) - expected_manifest)
    if missing:
        failures.append(f"[manifest] 未列出文件: {', '.join(missing[:10])}")
    if extra:
        failures.append(f"[manifest] 列出不存在的文件: {', '.join(extra[:10])}")
for rel, size, digest, purpose in rows:
    path = root / rel
    if not path.is_file():
        failures.append(f"[manifest] 文件不存在: {rel}")
        continue
    data = path.read_bytes()
    if len(data) != int(size):
        failures.append(f"[manifest] 大小不一致: {rel}")
    if hashlib.sha256(data).hexdigest() != digest:
        failures.append(f"[manifest] 哈希不一致: {rel}")
    if not purpose.strip():
        failures.append(f"[manifest] 缺少用途: {rel}")
for token in ("版本", "head_commit", "worktree_clean", "组装时间", "SHA256SUMS"):
    if token not in manifest:
        failures.append(f"[manifest] 缺少构建/校验信息字段: {token}")
if pkg_rel not in manifest:
    failures.append(f"[manifest] 未记录 pacman 包: {pkg_rel}")

readme = (root / "README.md").read_text(encoding="utf-8")
for token in (version, "sha256sum -c SHA256SUMS", "KNOWN-LIMITATIONS.md", "INSTALL.md", "发布状态"):
    if token not in readme:
        failures.append(f"[readme] 缺少必要信息: {token}")
build_info = (root / "BUILD-INFO").read_text(encoding="utf-8")
for token in ("version=", "head_commit=", "worktree_clean=", "build_start_utc=", "build_end_utc="):
    if token not in build_info:
        failures.append(f"[build-info] 缺少字段: {token}")
if f"version={version}" not in build_info:
    failures.append(f"[build-info] version 与期望 {version} 不一致")

if failures:
    print("FAIL: MANIFEST/SHA256SUMS 自洽检查")
    for item in failures:
        print(f"  - {item}")
    print(f"failures={len(failures)}")
    sys.exit(1)
print(
    f"manifest_rows={len(rows)} checksums_entries={len(parsed)} files={len(files)} "
    f"sha256sums_coverage={len(parsed)}/{len(expected_sums)} manifest_coverage={len(rows)}/{len(expected_manifest)}"
)
PY
  then
    echo "FAIL: MANIFEST/SHA256SUMS 自洽检查失败"
    fail=1
  fi

  echo "== 自校验：发行包禁带文件名/内容扫描 =="
  local forbid_re='(^|/)(target|node_modules|\.git|__pycache__)(/|$)|\.(db|db-wal|db-shm|sqlite|sqlite3|log|key|pem|p12)$|(^|/)\.env$|(^|/)id_(rsa|ed25519)(\.pub)?$'
  local name_hits priv_hits key_hits
  name_hits="$( cd "$dir" && find . -mindepth 1 | sed 's|^\./||' | grep -E "$forbid_re" || true )"
  echo "package_forbidden_name_hits=$(printf '%s\n' "$name_hits" | grep -c . || true)"
  if [ -n "$name_hits" ]; then
    printf '%s\n' "$name_hits"
    echo "FAIL: 发行包含禁带文件名"
    fail=1
  fi
  priv_hits="$(grep -rIlE 'BEGIN (RSA|OPENSSH|EC|DSA|PGP) PRIVATE KEY' "$dir" 2>/dev/null || true)"
  echo "package_private_key_header_hits=$(printf '%s\n' "$priv_hits" | grep -c . || true)"
  if [ -n "$priv_hits" ]; then
    printf '%s\n' "$priv_hits"
    echo "FAIL: 发行包含私钥特征内容"
    fail=1
  fi
  key_hits="$(grep -rInE 'CRM_KEY_HEX=[0-9a-fA-F]{64}' "$dir" 2>/dev/null || true)"
  echo "package_hex_key_assignments=$(printf '%s\n' "$key_hits" | grep -c . || true)"
  if [ -n "$key_hits" ]; then
    printf '%s\n' "$key_hits" | head -10
    echo "FAIL: 发行包含 64-hex 主密钥赋值"
    fail=1
  fi

  echo "== 自校验：解包 pacman 包 =="
  VERIFY_TMP="$(mktemp -d "${TMPDIR:-/tmp}/crm-car-r6-verify.XXXXXX")" || die "无法创建临时目录"
  local pkgdir="$VERIFY_TMP/pkg" srcdir="$VERIFY_TMP/src"
  mkdir -p "$pkgdir" "$srcdir"
  if ! bsdtar -xf "$pkg" -C "$pkgdir"; then
    echo "FAIL: 解包 pacman 包失败"
    fail=1
  else
    local pkg_files pkg_name_hits pkg_priv pkg_key
    pkg_files="$(find "$pkgdir" -type f | wc -l | tr -d ' ')"
    echo "package_files=$pkg_files"
    grep -q '^pkgname = '"$PKGNAME"'$' "$pkgdir/.PKGINFO" || { echo "FAIL: .PKGINFO pkgname 不是 $PKGNAME"; fail=1; }
    grep -q '^pkgver = '"$VERSION"'-'"$PKGREL"'$' "$pkgdir/.PKGINFO" || { echo "FAIL: .PKGINFO pkgver 不是 $VERSION-$PKGREL"; fail=1; }
    test -x "$pkgdir/usr/bin/crm-desktop" || { echo "FAIL: 包内缺少可执行 /usr/bin/crm-desktop"; fail=1; }
    test -s "$pkgdir/usr/lib/CRM-Car/web-dist/index.html" || { echo "FAIL: 包内缺少 web-dist/index.html"; fail=1; }
    pkg_name_hits="$(cd "$pkgdir" && find . -mindepth 1 | sed 's|^\./||' | grep -E "$forbid_re" || true)"
    echo "package_unpacked_forbidden_name_hits=$(printf '%s\n' "$pkg_name_hits" | grep -c . || true)"
    if [ -n "$pkg_name_hits" ]; then
      printf '%s\n' "$pkg_name_hits"
      echo "FAIL: pacman 包含禁带文件名"
      fail=1
    fi
    pkg_priv="$(grep -rIlE 'BEGIN (RSA|OPENSSH|EC|DSA|PGP) PRIVATE KEY' "$pkgdir" 2>/dev/null || true)"
    pkg_key="$(grep -rIlE 'CRM_KEY_HEX=[0-9a-fA-F]{64}' "$pkgdir" 2>/dev/null || true)"
    echo "package_unpacked_secret_content_hits=$(printf '%s\n' "$pkg_priv" "$pkg_key" | grep -c . || true)"
    if [ -n "$pkg_priv" ] || [ -n "$pkg_key" ]; then
      printf '%s\n' "$pkg_priv" "$pkg_key" | grep -v '^$'
      echo "FAIL: pacman 包含密钥特征内容"
      fail=1
    fi
    if ! diff -r "$dir/web/dist" "$pkgdir/usr/lib/CRM-Car/web-dist" >/dev/null 2>&1; then
      echo "FAIL: pacman 包内 web-dist 与发行包 web/dist 不一致"
      fail=1
    else
      echo "package_web_dist_matches_package=yes"
    fi
  fi

  echo "== 自校验：源码归档 =="
  if [ -f "$dir/$SRC_REL" ]; then
    local src_entries bad_entries src_name_hits src_priv src_keys src_bad
    if ! tar -tzf "$dir/$SRC_REL" >"$VERIFY_TMP/src-entries.txt" 2>/dev/null; then
      echo "FAIL: 源码归档无法列出"
      fail=1
    else
      src_entries="$(wc -l <"$VERIFY_TMP/src-entries.txt" | tr -d ' ')"
      echo "source_entries=$src_entries"
      bad_entries="$(grep -E '(^/|(^|/)\.\.(/|$))' "$VERIFY_TMP/src-entries.txt" || true)"
      if [ -n "$bad_entries" ]; then
        echo "FAIL: 源码归档含绝对路径或 .. 条目"
        fail=1
      fi
      src_name_hits="$(grep -E "$forbid_re" "$VERIFY_TMP/src-entries.txt" || true)"
      echo "source_forbidden_name_hits=$(printf '%s\n' "$src_name_hits" | grep -c . || true)"
      if [ -n "$src_name_hits" ]; then
        printf '%s\n' "$src_name_hits" | head -10
        echo "FAIL: 源码归档含禁带文件名"
        fail=1
      fi
      if ! tar -xzf "$dir/$SRC_REL" -C "$srcdir"; then
        echo "FAIL: 源码归档解包失败"
        fail=1
      else
        src_bad="$(find "$srcdir" -type f \( -name '*.db' -o -name '*.sqlite*' -o -name '*.log' -o -name '*.key' \
          -o -name '*.pem' -o -name '.env' -o -name 'id_rsa*' \) || true)"
        echo "source_db_log_key_files=$(printf '%s\n' "$src_bad" | grep -c . || true)"
        if [ -n "$src_bad" ]; then
          printf '%s\n' "$src_bad" | head -10
          echo "FAIL: 源码归档含临时库/日志/密钥文件"
          fail=1
        fi
        src_priv="$(grep -rIlE 'BEGIN (RSA|OPENSSH|EC|DSA|PGP) PRIVATE KEY' "$srcdir" 2>/dev/null || true)"
        echo "source_private_key_header_hits=$(printf '%s\n' "$src_priv" | grep -c . || true)"
        if [ -n "$src_priv" ]; then
          printf '%s\n' "$src_priv" | head -10
          echo "FAIL: 源码归档含私钥特征内容"
          fail=1
        fi
        src_keys="$(grep -rInE 'CRM_KEY_HEX=[0-9a-fA-F]{64}' "$srcdir" 2>/dev/null || true)"
        echo "source_hex_key_assignments=$(printf '%s\n' "$src_keys" | grep -c . || true)"
        if [ -n "$src_keys" ]; then
          local line relpath
          while IFS= read -r line; do
            relpath="${line%%:*}"
            relpath="${relpath#"${srcdir}"/}"
            # 源码归档带顶层目录前缀（crm-car-<version>/），去掉首个路径分量后再比对白名单。
            relpath="${relpath#*/}"
            # 仅允许仓库既有测试/文档里的固定测试常量（非真实密钥）。
            case "$relpath" in
              docs/STATUS.md|scripts/s8_4_install_test.sh)
                echo "  known-test-constant: $relpath" ;;
              *)
                echo "  unexpected hex key assignment: $relpath"
                fail=1 ;;
            esac
          done <<<"$src_keys"
        fi
      fi
    fi
  fi

  if [ "$fail" -ne 0 ]; then
    echo "RELEASE PACKAGE VERIFY FAIL"
    return 1
  fi
  echo "RELEASE PACKAGE VERIFY PASS"
  return 0
}

if [ "$MODE" = "verify" ]; then
  case "$VERIFY_DIR" in /*) ;; *) VERIFY_DIR="$ROOT/$VERIFY_DIR" ;; esac
  say "校验发行包: ${VERIFY_DIR#$ROOT/}"
  verify_package "$VERIFY_DIR" || exit 1
  exit 0
fi

say "== 前置检查（版本 $VERSION / 包 $PKGNAME-$VERSION-$PKGREL） =="
if [ "$DRY_RUN" = "1" ]; then
  check_inputs 0 || { echo "DRY-RUN FAIL" >&2; exit 1; }
  say "DRY-RUN OK：将组装 ${OUT#$ROOT/}（暂存输入 ${STAGE#$ROOT/}）；未写入/未删除任何文件"
  exit 0
fi
check_inputs 1 || exit 1

HEAD_COMMIT="$(git rev-parse HEAD)"
HEAD_TAGS="$(git tag --points-at HEAD 2>/dev/null | LC_ALL=C sort | tr '\n' ' ' | sed 's/ *$//')"
HEAD_TAGS="${HEAD_TAGS:-none}"
STAGE_HEAD="$(sed -n 's/^head_commit=//p' "$STAGE/BUILD-INFO" | head -1)"
STAGE_CLEAN="$(sed -n 's/^worktree_clean=//p' "$STAGE/BUILD-INFO" | head -1)"
HEAD_MATCH="yes"; [ "$STAGE_HEAD" = "$HEAD_COMMIT" ] || HEAD_MATCH="no"
STATUS_PRE="$(git status --porcelain 2>/dev/null || true)"
if [ -z "$STATUS_PRE" ]; then WORKTREE_CLEAN="yes"; WORKTREE_DIRTY_COUNT="0"; else
  WORKTREE_CLEAN="no"; WORKTREE_DIRTY_COUNT="$(printf '%s\n' "$STATUS_PRE" | wc -l | tr -d ' ')"
fi
ALLOW_DIRTY_OVERRIDE="no"; [ "$ALLOW_DIRTY" = "1" ] && ALLOW_DIRTY_OVERRIDE="yes"
ALLOW_STALE_OVERRIDE="no"; [ "$ALLOW_STALE_STAGE" = "1" ] && ALLOW_STALE_OVERRIDE="yes"

# 清理旧输出（并避免误删仓库根/"/"等危险路径）。
case "$OUT" in
  ""|"/"|"$ROOT"|"$ROOT/") die "拒绝清理危险输出路径: '$OUT'" ;;
esac
if [ -e "$OUT" ]; then
  say "清理旧输出: ${OUT#$ROOT/}"
  rm -rf "$OUT" || die "无法清理旧输出: $OUT"
fi
mkdir -p "$OUT" || die "无法创建输出目录: $OUT"
PARTIAL_OUT="$OUT"

say "== 复制构建产物 =="
install -D -m 0644 "$STAGE/$PKG_REL" "$OUT/$PKG_REL" || die "复制 pacman 包失败"
for b in crm-server crm-backup crm-dr; do
  install -D -m 0755 "$STAGE/server/x86_64/$b" "$OUT/server/x86_64/$b" || die "复制 $b 失败"
done
install -D -m 0755 "$STAGE/server/x86_64/optional/crm-seed" "$OUT/server/x86_64/optional/crm-seed" || die "复制 crm-seed 失败"
install -D -m 0755 "$STAGE/server/x86_64/optional/crm-perf" "$OUT/server/x86_64/optional/crm-perf" || die "复制 crm-perf 失败"
for f in "$STAGE"/server/migrations/*.sql; do
  install -D -m 0644 "$f" "$OUT/server/migrations/$(basename "$f")" || die "复制迁移 SQL 失败: $f"
done
for f in "${SYSTEMD_FILES[@]}"; do
  install -D -m 0644 "$ROOT/scripts/systemd/$f" "$OUT/server/systemd/$f" || die "复制 systemd 文件失败: $f"
done
for f in "${PROXY_FILES[@]}"; do
  proxy_mode=0644
  [ "$f" = "install-web.sh" ] && proxy_mode=0755
  install -D -m "$proxy_mode" "$ROOT/scripts/proxy/$f" "$OUT/server/proxy/$f" || die "复制 proxy 文件失败: $f"
done
mkdir -p "$OUT/web" || die "创建 web 目录失败"
cp -R "$STAGE/web/dist" "$OUT/web/dist" || die "复制 web/dist 失败"
find "$OUT/web/dist" -type d -exec chmod 0755 {} + || die "设置 web/dist 目录权限失败"
find "$OUT/web/dist" -type f -exec chmod 0644 {} + || die "设置 web/dist 文件权限失败"
install -D -m 0644 "$STAGE/$SRC_REL" "$OUT/$SRC_REL" || die "复制源码归档失败"
install -D -m 0644 "$STAGE/$WINDOWS_REL" "$OUT/$WINDOWS_REL" || die "复制 Windows 安装包失败"
install -D -m 0644 "$STAGE/$ANDROID_REL" "$OUT/$ANDROID_REL" || die "复制 Android APK 失败"
install -D -m 0644 "$STAGE/BUILD-INFO" "$OUT/BUILD-INFO" || die "复制 BUILD-INFO 失败"
install -D -m 0644 "$STAGE/licenses/LICENSE" "$OUT/licenses/LICENSE" || die "复制 LICENSE 失败"

say "== 复制发行文档 =="
for f in "${DOC_FILES[@]}"; do
  install -D -m 0644 "$ROOT/docs/release/$f" "$OUT/docs/$f" || die "复制文档失败: $f"
done
install -D -m 0644 "$ROOT/docs/release/SBOM.json" "$OUT/docs/SBOM.json" || die "复制 SBOM.json 失败"
install -D -m 0644 "$ROOT/CHANGELOG.md" "$OUT/CHANGELOG.md" || die "复制 CHANGELOG.md 失败"
install -D -m 0644 "$ROOT/CHANGELOG.md" "$OUT/docs/CHANGELOG.md" || die "复制 docs/CHANGELOG.md 失败"
install -D -m 0644 "$ROOT/docs/release/RELEASE-NOTES.md" "$OUT/RELEASE-NOTES.md" || die "复制根 RELEASE-NOTES.md 失败"

cat >"$OUT/server/x86_64/optional/README.md" <<'EOF'
# 可选开发工具（非生产必需集）

本目录中的 `crm-seed` 与 `crm-perf` 是开发/测试用的可选工具（数据填充与性能压测），
不属于生产必需集，生产部署播放器不需要安装它们。生产必需集为：

- `server/x86_64/crm-server`
- `server/x86_64/crm-backup`
- `server/x86_64/crm-dr`

以及桌面 pacman 包（`arch/x86_64/`）、`web/dist/` 与 `source/` 源码归档。
EOF

say "== 生成 README.md / MANIFEST.md =="
python3 - "$OUT" "$VERSION" "$PKGNAME" "$PKGREL" "$PKG_REL" "$SRC_REL" \
  "$HEAD_COMMIT" "$HEAD_TAGS" "$STAGE_HEAD" "$STAGE_CLEAN" "$HEAD_MATCH" \
  "$WORKTREE_CLEAN" "$WORKTREE_DIRTY_COUNT" "$ALLOW_DIRTY_OVERRIDE" "$ALLOW_STALE_OVERRIDE" \
  "$(date -u +%Y-%m-%dT%H:%M:%SZ)" <<'PY'
import hashlib
import sys
from pathlib import Path

(out, version, pkgname, pkgrel, pkg_rel, src_rel, head_commit, head_tags, stage_head,
 stage_clean, head_match, worktree_clean, dirty_count, allow_dirty, allow_stale,
 assembled_at) = sys.argv[1:]
root = Path(out)

bi = {}
for line in (root / "BUILD-INFO").read_text(encoding="utf-8").splitlines():
    if "=" in line:
        k, v = line.split("=", 1)
        bi[k.strip()] = v.strip()
build_commit = bi.get("head_commit", stage_head)

readme = f"""# CRM-Car {version} 发行包

- **版本**：`{version}`（桌面 pacman 包 `{pkgname}-{version}-{pkgrel}-x86_64`）
- **平台**：Arch Linux x86_64 桌面（Tauri 2 + SQLCipher）+ 自托管同步服务 + 同源 Web +
  Windows x86_64 在线客户端（NSIS）+ Android 在线客户端（universal APK，arm64-v8a/x86_64）
- **构建基线**：HEAD `{build_commit}`（`worktree_clean={bi.get('worktree_clean', 'unknown')}`，
  构建时间 UTC `{bi.get('build_start_utc', 'unknown')}` → `{bi.get('build_end_utc', 'unknown')}`；
  详见 `BUILD-INFO` 与 `MANIFEST.md`）
- **发行 tag**：`v{version}`（annotated，R6 收口提交；本包构建基线为 commit `{build_commit[:12]}`）
- **发布状态**：本地发行包已组装并通过自校验（`SHA256SUMS`/`MANIFEST`/扫描）；远端 tag 与
  GitHub Release 以仓库发布状态为准，组装脚本本身不执行 `git push`。

## 快速校验

在本发行包根目录执行：

```bash
sha256sum -c SHA256SUMS
```

`SHA256SUMS` 覆盖除自身外的全部文件，应全部输出 `OK`；`MANIFEST.md` 列出每个文件的字节数、
SHA256 与用途，并记录版本/构建基线/组装信息。`sha256sum -c` 任一行 `FAILED` 即表示文件被改动或损坏，
不要安装该包。

## 安装入口

1. 先阅读 `docs/INSTALL.md`（桌面 pacman 安装、服务端、Web 同源反代与首次管理员）与
   `docs/DEPLOY.md`（运维、systemd、备份、容灾入口）。
2. 桌面端（Arch Linux x86_64）：

   ```bash
   sudo pacman -U {pkg_rel}
   ```

3. 服务端二进制位于 `server/x86_64/`：`crm-server`、`crm-backup`、`crm-dr`；systemd 单元/环境模板在
   `server/systemd/`；迁移 SQL 参考副本在 `server/migrations/`；同源反代示例与 Web 部署脚本在
   `server/proxy/`；Web 静态构建在 `web/dist/`。
4. Windows 在线客户端为 `windows/x86_64/CRM-Car_{version}_x64-setup.exe`；Android 客户端为
   `android/CRM-Car_{version}_universal.apk`。两者都连接自托管的 `crm-server`，安装与首次配置见
   `docs/PLATFORM-CLIENTS.md` 与 `docs/INSTALL.md`。
5. 升级与回滚见 `docs/UPGRADE.md`、`docs/ROLLBACK.md`。

> 文档路径映射：包内 `docs/` 是仓库 `docs/release/` 的原样副本，文档命令以仓库根为起点
> （`dist/crm-car-v{version}/` 前缀即本发行包根目录）。在发行包内执行时请把
> `scripts/systemd/` 换成 `server/systemd/`、`scripts/proxy/` 换成 `server/proxy/`、
> `migrations/` 视为 `server/migrations/`；指向仓库根/源码树的相对链接
> （如 `../../CHANGELOG.md`）以 `source/crm-car-{version}-src.tar.gz` 解包内容或本包根目录
> `CHANGELOG.md`/`RELEASE-NOTES.md` 为准。

## 已知限制

完整未测边界见 `docs/KNOWN-LIMITATIONS.md`（验收报告 §10.2 的 17 条，原状态保留，不写为 PASS）：
真实 S3/MinIO/SFTP 与 200GB 带宽、真实 systemd `OnFailure`、真实 nginx/Caddy 语法与 TLS、
真实系统根 `/` 的 `pacman -U`（已在隔离 root 用真实 pacman 验证安装/运行/卸载）、
真实桌面 GTK 交互与部分 S9 端到端路径等仍未测；Windows/Android 在线客户端已交付，
但不含离线本地库/DPAPI，也未在真实 Windows 主机上运行验证；deb/rpm/AppImage、自动更新、
代码签名不做。未测不等于通过，部署前请阅读该文件。

## 包内导航

| 路径 | 用途 |
|---|---|
| `README.md` | 本导航（版本/校验/安装入口/已知限制/发布状态） |
| `RELEASE-NOTES.md` | 0.1.0 发行说明（与 `docs/RELEASE-NOTES.md` 一致） |
| `CHANGELOG.md` | 版本变更日志 |
| `BUILD-INFO` | 构建基线/工具链（来自 R2 干净树构建） |
| `MANIFEST.md` | 逐文件用途/字节数/SHA256 与构建/组装信息 |
| `SHA256SUMS` | 校验清单（覆盖除自身外全部文件） |
| `arch/x86_64/` | 桌面 pacman 包 |
| `windows/x86_64/` | Windows x64 在线客户端 NSIS 安装包 |
| `android/` | Android universal APK（arm64-v8a + x86_64，在线客户端） |
| `server/x86_64/` | `crm-server`/`crm-backup`/`crm-dr`；`optional/` 为可选开发工具（非生产必需集） |
| `server/migrations/` | 迁移 SQL 参考副本（运行时已内嵌进二进制） |
| `server/systemd/` | `crm-server`/`crm-backup` 单元与环境模板 |
| `server/proxy/` | nginx/Caddy 同源反代示例、运行期配置与 `install-web.sh` |
| `web/dist/` | Web 生产静态构建 |
| `source/` | 源码归档（git archive HEAD） |
| `docs/` | INSTALL/UPGRADE/ROLLBACK/DEPLOY/PLATFORM-CLIENTS/RELEASE-NOTES/KNOWN-LIMITATIONS/THIRD-PARTY-NOTICES/SBOM/README/CHANGELOG |
| `licenses/LICENSE` | MIT 许可证 |
"""
(root / "README.md").write_text(readme, encoding="utf-8")

purposes = {
    "README.md": "包内导航（版本/安装入口/校验方式/已知限制/发布状态）",
    "RELEASE-NOTES.md": f"{version} 发行说明（与 docs/RELEASE-NOTES.md 一致）",
    "CHANGELOG.md": "版本变更日志",
    "BUILD-INFO": "构建基线、工具链与产物哈希（来自 R2 干净树构建）",
    pkg_rel: f"Arch Linux x86_64 桌面 pacman 包（{pkgname}，crm-desktop + web-dist）",
    "server/x86_64/crm-server": "同步/Web API 服务端二进制",
    "server/x86_64/crm-backup": "备份/校验/恢复/增量备份 CLI",
    "server/x86_64/crm-dr": "容灾/DR CLI",
    "server/x86_64/optional/crm-seed": "可选开发工具：数据填充（非生产必需集）",
    "server/x86_64/optional/crm-perf": "可选开发工具：性能压测（非生产必需集）",
    "server/x86_64/optional/README.md": "可选开发工具说明（非生产必需集）",
    src_rel: "源码归档（git archive HEAD，gzip -n）",
    f"windows/x86_64/CRM-Car_{version}_x64-setup.exe": "Windows x64 在线客户端 NSIS 安装包",
    f"android/CRM-Car_{version}_universal.apk": "Android 在线客户端 universal APK（arm64-v8a + x86_64）",
    "licenses/LICENSE": "项目自身 MIT 许可证",
    "docs/INSTALL.md": "安装指南（桌面/服务端/Web/首次管理员）",
    "docs/UPGRADE.md": "升级指南（备份先行、自动迁移 user_version=6）",
    "docs/ROLLBACK.md": "回滚与恢复指南",
    "docs/DEPLOY.md": "部署与运维（systemd/密钥/反代/备份/容灾/边界）",
    "docs/PLATFORM-CLIENTS.md": "Windows/Android 在线客户端架构、构建、安装与边界",
    "docs/RELEASE-NOTES.md": f"{version} 发行说明（与根 RELEASE-NOTES.md 一致）",
    "docs/KNOWN-LIMITATIONS.md": "已知限制（报告 §10.2 的 17 条未测项与非目标）",
    "docs/THIRD-PARTY-NOTICES.md": "第三方依赖名/版本/许可证清单",
    "docs/SBOM.json": "CycloneDX 1.5 JSON 依赖清单",
    "docs/README.md": "发行文档索引与生成/校验命令",
    "docs/CHANGELOG.md": "版本变更日志（docs 副本）",
}

def purpose(rel: str) -> str:
    if rel in purposes:
        return purposes[rel]
    if rel.startswith("server/migrations/"):
        return "迁移 SQL 参考副本（运行时内嵌于 crm-server）"
    if rel.startswith("server/systemd/"):
        return "systemd 单元/环境模板（crm-server 或 crm-backup）"
    if rel.startswith("server/proxy/"):
        return "同源反向代理示例 / 运行期 API base / Web 部署脚本"
    if rel.startswith("web/dist/"):
        return "Web 生产静态构建"
    return "发行文件"

rows = []
for p in sorted(root.rglob("*")):
    if not p.is_file():
        continue
    rel = p.relative_to(root).as_posix()
    if rel in ("MANIFEST.md", "SHA256SUMS"):
        continue
    data = p.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    rows.append((rel, len(data), digest, purpose(rel)))

lines = [
    f"# CRM-Car {version} 发行包清单（MANIFEST.md）",
    "",
    f"- 版本 / 包名 / pkgrel：{version} / {pkgname} / {pkgrel}",
    f"- 构建基线 HEAD（BUILD-INFO head_commit）：{build_commit}",
    f"- 当前仓库 HEAD：{head_commit}；BUILD-INFO 基线与当前 HEAD 一致：{head_match}",
    f"- BUILD-INFO head_tags：{head_tags}；worktree_clean={stage_clean}；"
    f"build_start_utc={bi.get('build_start_utc', 'unknown')}；build_end_utc={bi.get('build_end_utc', 'unknown')}",
    f"- 组装工作区干净：{worktree_clean}（dirty_count={dirty_count}；RELEASE_ALLOW_DIRTY 覆盖：{allow_dirty}；"
    f"RELEASE_ALLOW_STALE_STAGE 覆盖：{allow_stale}）",
    f"- 组装时间（UTC）：{assembled_at}",
    f"- 组装命令：bash scripts/release/assemble-release.sh（输入暂存目录 dist/r2，由 bash scripts/release.sh 在干净树构建）",
    f"- 平台：{bi.get('platform', 'unknown')}；arch={bi.get('arch', 'unknown')}",
    f"- 工具链（BUILD-INFO）：rustc={bi.get('rustc', 'unknown')}；cargo={bi.get('cargo', 'unknown')}；"
    f"node={bi.get('node', 'unknown')}；pnpm={bi.get('pnpm', 'unknown')}；{bi.get('tauri_cli', 'unknown')}；"
    f"makepkg={bi.get('makepkg', 'unknown')}",
    "- 生产必需集：pacman 包 + `server/x86_64/{crm-server,crm-backup,crm-dr}` + `web/dist` + `source/` 源码归档 + `windows/x86_64/` Windows 安装包 + `android/` Android APK；"
    "`server/x86_64/optional/` 为可选开发工具（crm-seed/crm-perf），不属于生产必需集。",
    "",
    "## 文件清单",
    "",
    "| 路径 | 字节 | SHA256 | 用途 |",
    "|---|---:|---|---|",
]
for rel, size, digest, why in rows:
    lines.append(f"| `{rel}` | {size} | `{digest}` | {why} |")
lines += [
    "",
    "校验：在发行包根目录执行 `sha256sum -c SHA256SUMS`（`SHA256SUMS` 覆盖除自身外的全部文件，含本清单与 BUILD-INFO）。",
    "本清单不列出 `MANIFEST.md` 自身与 `SHA256SUMS`；其余全部文件均逐条列出字节数与 SHA256。",
    "",
]
(root / "MANIFEST.md").write_text("\n".join(lines), encoding="utf-8")
print(f"manifest_generated files_listed={len(rows)}")
PY
[ "$?" -eq 0 ] || die "生成 README/MANIFEST 失败"

say "== 生成 SHA256SUMS =="
(
  cd "$OUT" || exit 1
  find . -type f ! -name SHA256SUMS -printf '%P\0' | LC_ALL=C sort -z | xargs -0 sha256sum >SHA256SUMS
) || die "生成 SHA256SUMS 失败"

say "== 自校验 =="
if [ -f "$ROOT/scripts/release/check-release-docs.py" ]; then
  python3 "$ROOT/scripts/release/check-release-docs.py" || die "发行文档一致性检查失败（scripts/release/check-release-docs.py）"
fi
verify_package "$OUT" || die "发行包自校验失败（${OUT#$ROOT/}）"

PARTIAL_OUT=""
SHA_COUNT="$(wc -l <"$OUT/SHA256SUMS" | tr -d ' ')"
say "== 完成 =="
say "输出目录: ${OUT#$ROOT/}"
say "版本: $VERSION；基线 HEAD: $HEAD_COMMIT；stage head 一致: $HEAD_MATCH；工作区干净: $WORKTREE_CLEAN（覆盖: dirty=$ALLOW_DIRTY_OVERRIDE stale=$ALLOW_STALE_OVERRIDE）"
say "SHA256SUMS: $SHA_COUNT 项，sha256=$(sha256_of "$OUT/SHA256SUMS")"
say "MANIFEST.md sha256=$(sha256_of "$OUT/MANIFEST.md")；README.md sha256=$(sha256_of "$OUT/README.md")"
say "pacman: $PKG_REL sha256=$(sha256_of "$OUT/$PKG_REL")"
say "源码归档: $SRC_REL sha256=$(sha256_of "$OUT/$SRC_REL")"
exit 0
