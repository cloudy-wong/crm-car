#!/usr/bin/env bash
# CRM-Car 可复现发行构建脚本（R2）。
#
# 用法（从仓库任意位置，脚本会定位到仓库根）：
#   bash scripts/release.sh
# 产物输出：git 忽略的 dist/r2/（R6 再组装 dist/crm-car-v<version>/）。
#
# 固定工具：Tauri CLI 通过 npx 固定解析为 @tauri-apps/cli@2.13.1；
# pnpm 通过 corepack prepare pnpm@12.15.0 --activate 固定，COREPACK_HOME=target/corepack；
# npm 缓存、corepack 与 pnpm store 都放在仓库内被忽略的 target/ 下，避免只读 HOME。
# 任一前置检查/构建/校验失败均非 0 退出，并打印可读原因。
# 缺省要求干净工作树；仅受控测试/开发可显式覆盖：
#   MAKEPKG_BIN=<path|name>   默认 makepkg；指向不存在路径时前置检查失败。
#   RELEASE_ALLOW_DIRTY=1     允许非干净工作区继续构建（BUILD-INFO 记录覆盖状态）。
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT" || { echo "ERROR: 无法进入仓库根 $ROOT" >&2; exit 1; }

TAURI_CLI_VERSION="2.13.1"
TAURI_CLI_SPEC="@tauri-apps/cli@${TAURI_CLI_VERSION}"
PNPM_VERSION_PIN="12.15.0"
MAKEPKG_BIN="${MAKEPKG_BIN:-makepkg}"
ALLOW_DIRTY="${RELEASE_ALLOW_DIRTY:-0}"
DIST="$ROOT/dist/r2"
BUNDLE_DIR="$ROOT/desktop/src-tauri/target/release/bundle/pacman"
REQUIRED_BUILD_BINS=(crm-server crm-backup crm-dr crm-seed crm-perf)
PRODUCTION_BINS=(crm-server crm-backup crm-dr)
OPTIONAL_BINS=(crm-seed crm-perf)

say() { printf '[release] %s\n' "$*"; }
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
verify_fresh() {
  local path="$1" mtime
  mtime="$(stat -c %Y "$path" 2>/dev/null)" || die "无法读取产物时间: $path"
  if [ "$mtime" -le "$HEAD_EPOCH" ]; then
    die "产物 mtime 不晚于 HEAD 提交时间: $path (mtime=$mtime, HEAD=$HEAD_EPOCH, ${HEAD_COMMIT_TIME})"
  fi
}

say "== 前置检查 =="
if ! git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  die "当前目录不是 git 仓库: $ROOT"
fi
HEAD_COMMIT="$(git rev-parse HEAD 2>/dev/null)" || die "无法读取 git HEAD"
HEAD_EPOCH="$(git show -s --format=%ct HEAD 2>/dev/null)" || die "无法读取 HEAD 提交时间"
HEAD_COMMIT_TIME="$(git show -s --format=%cI HEAD 2>/dev/null)" || die "无法读取 HEAD 提交时间"
HEAD_TAGS="$(git tag --points-at HEAD 2>/dev/null | LC_ALL=C sort | tr '\n' ' ' | sed 's/ *$//')"
HEAD_TAGS="${HEAD_TAGS:-none}"
HEAD_DESCRIBE="$(git describe --tags --always --dirty 2>/dev/null || printf '%s' "$HEAD_COMMIT")"

STATUS_PRE="$(git status --porcelain 2>/dev/null)" || die "无法读取工作区状态"
if [ -n "$STATUS_PRE" ]; then
  WORKTREE_CLEAN="no"
  WORKTREE_DIRTY_COUNT="$(printf '%s\n' "$STATUS_PRE" | wc -l | tr -d ' ')"
  if [ "$ALLOW_DIRTY" = "1" ]; then
    WORKTREE_ALLOW_DIRTY_OVERRIDE="yes"
    say "WARN: 工作区不是干净检出（$WORKTREE_DIRTY_COUNT 项；RELEASE_ALLOW_DIRTY=1 受控覆盖，继续构建，HEAD=$HEAD_COMMIT）"
    printf '%s\n' "$STATUS_PRE" | sed 's/^/  git: /'
  else
    WORKTREE_ALLOW_DIRTY_OVERRIDE="no"
    printf '%s\n' "$STATUS_PRE" | sed 's/^/  git: /' >&2
    die "工作区不是干净检出（$WORKTREE_DIRTY_COUNT 项）；请先提交或清理后重试；仅受控测试/开发可设 RELEASE_ALLOW_DIRTY=1 覆盖"
  fi
else
  WORKTREE_CLEAN="yes"
  WORKTREE_DIRTY_COUNT="0"
  WORKTREE_ALLOW_DIRTY_OVERRIDE="no"
fi

for cmd in bash git cargo rustc node pnpm npx corepack python3 tar gzip zstd sha256sum stat find sort xargs awk diff cmp install fakeroot; do
  require_cmd "$cmd"
done
if ! command -v "$MAKEPKG_BIN" >/dev/null 2>&1; then
  die "缺少必需命令: makepkg（未找到 '$MAKEPKG_BIN'；需要 Arch pacman 的 makepkg 或设置 MAKEPKG_BIN）"
fi

mkdir -p "$ROOT/target/tmp" "$ROOT/target/run" "$ROOT/target/cache" \
  "$ROOT/target/corepack" "$ROOT/target/npm-cache" "$ROOT/target/pnpm-store" \
  "$ROOT/target/pnpm-state" "$ROOT/target/pnpm-data" "$ROOT/target/tauri-cache" \
  "$ROOT/target/logs"
chmod 700 "$ROOT/target/tmp" "$ROOT/target/run"
export TMPDIR="$ROOT/target/tmp"
export COREPACK_HOME="$ROOT/target/corepack"
export COREPACK_ENABLE_DOWNLOAD_PROMPT=0
COREPACK_PREPARE_LOG="$ROOT/target/logs/corepack-prepare.log"
env COREPACK_HOME="$COREPACK_HOME" corepack prepare "pnpm@${PNPM_VERSION_PIN}" --activate >"$COREPACK_PREPARE_LOG" 2>&1
rc=$?
if [ "$rc" -ne 0 ]; then
  cat "$COREPACK_PREPARE_LOG"
  die "pnpm 版本固定失败：corepack prepare pnpm@${PNPM_VERSION_PIN} --activate 失败（exit=$rc；需要网络或本地 corepack 缓存，COREPACK_HOME=target/corepack）"
fi
COREPACK_VERSION="$(corepack --version 2>&1)" || die "corepack --version 失败"
say "pnpm 固定：corepack prepare pnpm@${PNPM_VERSION_PIN} --activate 成功（COREPACK_HOME=target/corepack，corepack ${COREPACK_VERSION}）"

[ -f "$ROOT/scripts/release/check-versions.sh" ] || die "缺少版本断言脚本: scripts/release/check-versions.sh"
if ! bash "$ROOT/scripts/release/check-versions.sh"; then
  die "版本一致性检查失败（scripts/release/check-versions.sh）"
fi

read -r VERSION PKGNAME PKGREL < <(python3 - "$ROOT/desktop/src-tauri/tauri.conf.json" <<'PY'
import json
import sys
from pathlib import Path

conf = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
targets = conf.get("bundle", {}).get("targets", [])
if "pacman" not in targets:
    raise SystemExit("ERROR: tauri.conf.json bundle.targets 未包含 pacman")
pacman = conf.get("bundle", {}).get("linux", {}).get("pacman", {})
version = conf["version"]
pkgname = pacman.get("pkgname", "crm-car-bin")
pkgrel = str(pacman.get("pkgrel", "1"))
print(version, pkgname, pkgrel)
PY
) || die "解析 desktop/src-tauri/tauri.conf.json 失败"
[ -n "${VERSION:-}" ] && [ -n "${PKGNAME:-}" ] && [ -n "${PKGREL:-}" ] || die "tauri.conf.json 缺少 version/pkgname/pkgrel"

ARCH="$(uname -m)"
PLATFORM="$(uname -srm)"
[ "$ARCH" = "x86_64" ] || die "仅支持 x86_64 构建产物（当前架构: $ARCH）"
OS_PRETTY="$(. /etc/os-release 2>/dev/null && printf '%s' "${PRETTY_NAME:-unknown}")"
OS_PRETTY="${OS_PRETTY:-unknown}"

RUSTC_VERSION="$(rustc --version 2>&1)" || die "rustc --version 失败"
CARGO_VERSION="$(cargo --version 2>&1)" || die "cargo --version 失败"
NODE_VERSION="$(node --version 2>&1)" || die "node --version 失败"
PNPM_VERSION_LOG="$ROOT/target/logs/pnpm-version.log"
env COREPACK_HOME="$COREPACK_HOME" XDG_CACHE_HOME="$ROOT/target/cache" \
  XDG_RUNTIME_DIR="$ROOT/target/run" pnpm --version >"$PNPM_VERSION_LOG" 2>&1
rc=$?
if [ "$rc" -ne 0 ]; then
  cat "$PNPM_VERSION_LOG"
  die "固定版本的 pnpm --version 失败（COREPACK_HOME=target/corepack，期望 ${PNPM_VERSION_PIN}，exit=$rc）"
fi
PNPM_VERSION="$(grep -E '^[0-9]+\.[0-9]+\.[0-9]+$' "$PNPM_VERSION_LOG" | tail -n1 || true)"
if [ -z "$PNPM_VERSION" ] || [ "$PNPM_VERSION" != "$PNPM_VERSION_PIN" ]; then
  cat "$PNPM_VERSION_LOG"
  die "pnpm 实际版本与固定版本不一致：期望 ${PNPM_VERSION_PIN}，实际 '${PNPM_VERSION:-<未解析到语义版本>}'（请检查 corepack 缓存/网络）"
fi
NPM_VERSION="$(npm --version 2>&1 || true)"
NPX_VERSION="$(npx --version 2>&1)" || die "npx --version 失败"
MAKEPKG_VERSION_RAW="$("$MAKEPKG_BIN" --version 2>&1)" || die "$MAKEPKG_BIN --version 失败"
MAKEPKG_VERSION="${MAKEPKG_VERSION_RAW%%$'\n'*}"
FAKEROOT_VERSION_RAW="$(fakeroot --version 2>&1)" || die "fakeroot --version 失败"
FAKEROOT_VERSION="${FAKEROOT_VERSION_RAW%%$'\n'*}"
ZSTD_VERSION_RAW="$(zstd --version 2>&1)" || die "zstd --version 失败"
ZSTD_VERSION="${ZSTD_VERSION_RAW%%$'\n'*}"
PACMAN_VERSION_RAW="$(pacman --version 2>&1)" || die "pacman --version 失败"
PACMAN_VERSION="$(awk 'NF {sub(/^ +/, ""); print; exit}' <<<"$PACMAN_VERSION_RAW")"
GIT_VERSION="$(git --version 2>&1)" || die "git --version 失败"
PYTHON_VERSION="$(python3 --version 2>&1)" || die "python3 --version 失败"

if [ -n "$(git ls-files -- dist 2>/dev/null)" ]; then
  die "dist/ 下存在受跟踪文件，拒绝覆盖（不得覆盖已跟踪文件）"
fi
if ! git check-ignore -q "$DIST"; then
  die "输出目录 $DIST 未被 .gitignore 忽略（需要根 .gitignore 的 /dist/）"
fi

NPM_CACHE="$ROOT/target/npm-cache"
TAURI_CHECK_LOG="$ROOT/target/logs/tauri-cli-check.log"
env TMPDIR="$TMPDIR" XDG_RUNTIME_DIR="$ROOT/target/run" npm_config_cache="$NPM_CACHE" \
  npx --yes --prefer-offline "$TAURI_CLI_SPEC" --version >"$TAURI_CHECK_LOG" 2>&1
rc=$?
if [ "$rc" -ne 0 ]; then
  cat "$TAURI_CHECK_LOG"
  die "tauri CLI 不可用：npx --yes --prefer-offline $TAURI_CLI_SPEC --version 失败（exit=$rc）。请修复网络/npm 缓存或安装 Tauri CLI 2.13.1 后重试。"
fi
TAURI_CLI_CHECK_OUT="$(<"$TAURI_CHECK_LOG")"
case "$TAURI_CLI_CHECK_OUT" in
  *"tauri-cli ${TAURI_CLI_VERSION}"*) ;;
  *)
    cat "$TAURI_CHECK_LOG"
    die "tauri CLI 版本不符：期望 ${TAURI_CLI_VERSION}，实际输出未包含 'tauri-cli ${TAURI_CLI_VERSION}'"
    ;;
esac
TAURI_CLI_VERSION_LINE="$(grep -m1 'tauri-cli' "$TAURI_CHECK_LOG" || true)"
[ -n "$TAURI_CLI_VERSION_LINE" ] || die "tauri CLI 版本输出无法解析"
say "tauri CLI: $TAURI_CLI_VERSION_LINE（npx 固定解析 $TAURI_CLI_SPEC；npm cache=target/npm-cache）"

BUILD_START_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
BUILD_START_EPOCH="$(date +%s)"
say "HEAD=$HEAD_COMMIT ($HEAD_COMMIT_TIME) tags=${HEAD_TAGS} version=$VERSION clean=$WORKTREE_CLEAN allow_dirty=$WORKTREE_ALLOW_DIRTY_OVERRIDE"

rm -rf "$DIST"
mkdir -p "$DIST" || die "无法创建输出目录 $DIST"

say "== 1/8 web 依赖安装（frozen lockfile） =="
env TMPDIR="$TMPDIR" XDG_RUNTIME_DIR="$ROOT/target/run" \
  XDG_CACHE_HOME="$ROOT/target/cache" XDG_STATE_HOME="$ROOT/target/pnpm-state" \
  XDG_DATA_HOME="$ROOT/target/pnpm-data" \
  pnpm --dir web install --frozen-lockfile --store-dir "$ROOT/target/pnpm-store"
rc=$?
[ "$rc" -eq 0 ] || die "web 依赖安装失败（pnpm --dir web install --frozen-lockfile，exit=$rc）"

say "== 2/8 web 构建 =="
rm -rf "$ROOT/web/dist"
env TMPDIR="$TMPDIR" XDG_RUNTIME_DIR="$ROOT/target/run" \
  XDG_CACHE_HOME="$ROOT/target/cache" XDG_STATE_HOME="$ROOT/target/pnpm-state" \
  XDG_DATA_HOME="$ROOT/target/pnpm-data" \
  pnpm --dir web build
rc=$?
[ "$rc" -eq 0 ] || die "web 构建失败（pnpm --dir web build，exit=$rc）"
if [ ! -s "$ROOT/web/dist/index.html" ]; then
  die "前端构建后缺少 web/dist/index.html（前端 dist 缺失；pnpm build 未产生产物）"
fi
WEB_FILE_COUNT="$(find "$ROOT/web/dist" -type f | wc -l | tr -d ' ')"
[ "$WEB_FILE_COUNT" -gt 0 ] || die "前端构建后 web/dist 为空（前端 dist 缺失）"
say "web/dist 文件数: $WEB_FILE_COUNT"

say "== 3/8 server release 二进制构建 =="
cargo clean --release -p crm-core -p crm-server
rc=$?
[ "$rc" -eq 0 ] || die "清理旧 server release 产物失败（cargo clean --release -p crm-core -p crm-server，exit=$rc）"
rm -f "$ROOT/target/release/crm-server" "$ROOT/target/release/crm-backup" \
  "$ROOT/target/release/crm-dr" "$ROOT/target/release/crm-seed" "$ROOT/target/release/crm-perf"
cargo build --release --workspace --bins --locked
rc=$?
[ "$rc" -eq 0 ] || die "server release 构建失败（cargo build --release --workspace --bins --locked，exit=$rc）"
missing_bins=()
for b in "${REQUIRED_BUILD_BINS[@]}"; do
  if [ ! -x "$ROOT/target/release/$b" ] || [ ! -s "$ROOT/target/release/$b" ]; then
    missing_bins+=("$b")
  fi
done
if [ "${#missing_bins[@]}" -gt 0 ]; then
  die "release 二进制缺失: ${missing_bins[*]}（cargo build 未产出；生产必需集为 crm-server/crm-backup/crm-dr，缺 crm-dr 即失败）"
fi
for b in "${REQUIRED_BUILD_BINS[@]}"; do
  verify_fresh "$ROOT/target/release/$b"
done
say "server 二进制已产出: ${REQUIRED_BUILD_BINS[*]}"

say "== 4/8 桌面构建与 pacman 打包（tauri CLI $TAURI_CLI_VERSION + makepkg） =="
cargo clean --release --manifest-path "$ROOT/desktop/src-tauri/Cargo.toml" -p crm-desktop
rc=$?
[ "$rc" -eq 0 ] || die "清理旧 desktop release 产物失败（cargo clean，exit=$rc）"
rm -rf "$BUNDLE_DIR"
rm -f "$ROOT/desktop/src-tauri/target/release/crm-desktop"
(
  cd "$ROOT/desktop/src-tauri" || exit 1
  env TMPDIR="$TMPDIR" XDG_RUNTIME_DIR="$ROOT/target/run" \
    XDG_CACHE_HOME="$ROOT/target/tauri-cache" npm_config_cache="$NPM_CACHE" \
    npx --yes --prefer-offline "$TAURI_CLI_SPEC" build --bundles pacman --ci
)
rc=$?
[ "$rc" -eq 0 ] || die "tauri build --bundles pacman --ci 失败（exit=$rc；CLI $TAURI_CLI_SPEC）"
DESKTOP_BIN="$ROOT/desktop/src-tauri/target/release/crm-desktop"
if [ ! -x "$DESKTOP_BIN" ]; then
  die "tauri build 未产出桌面二进制: $DESKTOP_BIN"
fi
verify_fresh "$DESKTOP_BIN"
if [ ! -f "$BUNDLE_DIR/PKGBUILD" ]; then
  die "tauri build 未生成 PKGBUILD: $BUNDLE_DIR/PKGBUILD"
fi

say "PKGBUILD 所有权参数修正（fakeroot/沙箱下 cp -a 需 --no-preserve=ownership）"
if ! python3 - "$BUNDLE_DIR/PKGBUILD" <<'PY'
import pathlib
import re
import sys

path = pathlib.Path(sys.argv[1])
text = path.read_text(encoding="utf-8")
pattern = re.compile(r"cp -a(?! --no-preserve=ownership)")
patched, count = pattern.subn("cp -a --no-preserve=ownership", text)
if count == 0:
    if "cp -a --no-preserve=ownership" in text:
        print("PKGBUILD 已包含 --no-preserve=ownership（0 处改动）")
        sys.exit(0)
    print("ERROR: PKGBUILD 中未找到 cp -a 行，无法应用所有权修正", file=sys.stderr)
    sys.exit(2)
path.write_text(patched, encoding="utf-8")
print(f"PKGBUILD 已修正 {count} 处: cp -a -> cp -a --no-preserve=ownership")
PY
then
  die "修正 PKGBUILD 所有权参数失败: $BUNDLE_DIR/PKGBUILD"
fi
grep -q 'cp -a --no-preserve=ownership' "$BUNDLE_DIR/PKGBUILD" \
  || die "PKGBUILD 未包含 cp -a --no-preserve=ownership（修正未生效）"

( cd "$BUNDLE_DIR" && env TMPDIR="$TMPDIR" "$MAKEPKG_BIN" -f --noconfirm )
rc=$?
[ "$rc" -eq 0 ] || die "makepkg -f --noconfirm 失败（exit=$rc；PKGBUILD=$BUNDLE_DIR/PKGBUILD）"
BUILT_PKG="$BUNDLE_DIR/${PKGNAME}-${VERSION}-${PKGREL}-x86_64.pkg.tar.zst"
if [ ! -s "$BUILT_PKG" ]; then
  die "makepkg 后未找到预期的 pacman 包: $BUILT_PKG"
fi
verify_fresh "$BUILT_PKG"
say "pacman 包已生成: $BUILT_PKG"

say "== 5/8 Windows 与 6/8 Android 在线客户端构建 =="
[ -f "$ROOT/scripts/release-clients.sh" ] || die "缺少客户端构建脚本: scripts/release-clients.sh"
bash "$ROOT/scripts/release-clients.sh" "$DIST" all
rc=$?
[ "$rc" -eq 0 ] || die "平台客户端构建失败（exit=$rc；日志 target/logs/{windows,android}-client-release.log）"
WINDOWS_SETUP="$DIST/windows/x86_64/CRM-Car_${VERSION}_x64-setup.exe"
ANDROID_APK="$DIST/android/CRM-Car_${VERSION}_universal.apk"
[ -s "$WINDOWS_SETUP" ] || die "缺少 Windows 安装包: $WINDOWS_SETUP"
[ -s "$ANDROID_APK" ] || die "缺少 Android APK: $ANDROID_APK"
verify_fresh "$WINDOWS_SETUP"
verify_fresh "$ANDROID_APK"
say "Windows 安装包与 Android APK 已生成"

say "== 7/8 源码归档（git archive HEAD） =="
mkdir -p "$DIST/source"
SRC_ARCHIVE="$DIST/source/crm-car-${VERSION}-src.tar.gz"
git archive --format=tar --prefix="crm-car-${VERSION}/" HEAD | gzip -n -9 >"$SRC_ARCHIVE"
rc=$?
[ "$rc" -eq 0 ] || die "git archive 源码归档失败（exit=$rc）"
[ -s "$SRC_ARCHIVE" ] || die "源码归档为空: $SRC_ARCHIVE"
if ! tar -tzf "$SRC_ARCHIVE" >"$ROOT/target/logs/source-archive-files.txt" 2>"$ROOT/target/logs/source-archive-list.err"; then
  cat "$ROOT/target/logs/source-archive-list.err"
  die "源码归档无法读取: $SRC_ARCHIVE"
fi
if grep -Eq '(^|/)(target|node_modules|dist)/' "$ROOT/target/logs/source-archive-files.txt"; then
  die "源码归档包含禁止目录（target/node_modules/dist）"
fi
if grep -Eq '(^|/)(\.env($|\.)|id_rsa|credentials)|\.(db|sqlite|sqlite3|key|pem|p12)$' "$ROOT/target/logs/source-archive-files.txt"; then
  die "源码归档疑似包含密钥/数据库文件"
fi
grep -q "^crm-car-${VERSION}/LICENSE$" "$ROOT/target/logs/source-archive-files.txt" \
  || die "源码归档缺少 LICENSE"
grep -q "^crm-car-${VERSION}/Cargo.lock$" "$ROOT/target/logs/source-archive-files.txt" \
  || die "源码归档缺少 Cargo.lock"
grep -q "^crm-car-${VERSION}/web/pnpm-lock.yaml$" "$ROOT/target/logs/source-archive-files.txt" \
  || die "源码归档缺少 web/pnpm-lock.yaml"
SRC_FILE_COUNT="$(wc -l <"$ROOT/target/logs/source-archive-files.txt" | tr -d ' ')"
say "源码归档文件数: $SRC_FILE_COUNT"

say "== 8/8 组装 dist/r2 并校验 =="
mkdir -p "$DIST/arch/x86_64" "$DIST/server/x86_64/optional" \
  "$DIST/server/migrations" "$DIST/web/dist" "$DIST/licenses"
install -m 0644 "$BUILT_PKG" "$DIST/arch/x86_64/"
for b in "${PRODUCTION_BINS[@]}"; do
  install -m 0755 "$ROOT/target/release/$b" "$DIST/server/x86_64/$b"
done
for b in "${OPTIONAL_BINS[@]}"; do
  install -m 0755 "$ROOT/target/release/$b" "$DIST/server/x86_64/optional/$b"
done
for f in "$ROOT"/migrations/*.sql; do
  [ -f "$f" ] || die "migrations/*.sql 缺失"
  install -m 0644 "$f" "$DIST/server/migrations/"
done
cp -a "$ROOT/web/dist/." "$DIST/web/dist/"
install -m 0644 "$ROOT/LICENSE" "$DIST/licenses/LICENSE"

DIST_PKG="$DIST/arch/x86_64/${PKGNAME}-${VERSION}-${PKGREL}-x86_64.pkg.tar.zst"
[ -s "$DIST_PKG" ] || die "组装后缺少 pacman 包: $DIST_PKG"

PKG_TMP="$ROOT/target/r2-verify/package"
rm -rf "$ROOT/target/r2-verify"
mkdir -p "$PKG_TMP"
tar --zstd -xf "$DIST_PKG" -C "$PKG_TMP" || die "无法解包 pacman 包: $DIST_PKG"
[ -x "$PKG_TMP/usr/bin/crm-desktop" ] || die "pacman 包缺少 usr/bin/crm-desktop"
[ -f "$PKG_TMP/usr/lib/CRM-Car/web-dist/index.html" ] || die "pacman 包缺少 web-dist 资源（usr/lib/CRM-Car/web-dist/index.html）"
if ! diff -r "$PKG_TMP/usr/lib/CRM-Car/web-dist" "$ROOT/web/dist" >"$ROOT/target/logs/pkg-web-diff.txt" 2>&1; then
  cat "$ROOT/target/logs/pkg-web-diff.txt"
  die "pacman 包内 web-dist 与仓库 web/dist 不一致"
fi
PKG_DESKTOP_SHA="$(sha256_of "$PKG_TMP/usr/bin/crm-desktop")"
DESKTOP_SHA="$(sha256_of "$DESKTOP_BIN")"
if ! python3 - "$DESKTOP_BIN" "$PKG_TMP/usr/bin/crm-desktop" >"$ROOT/target/logs/pkg-desktop-compare.txt" 2>&1 <<'PY'
import pathlib
import sys

built = pathlib.Path(sys.argv[1]).read_bytes()
packaged = pathlib.Path(sys.argv[2]).read_bytes()
if built == packaged:
    print("match=exact")
    sys.exit(0)
# Tauri 2 在打包副本上把 __TAURI_BUNDLE_TYPE_VAR_UNK 就地改写为 _PAC；
# 归一化这一处已知的 bundle type 标记后再比较，确认其余字节与本次构建完全一致。
if b"__TAURI_BUNDLE_TYPE_VAR_UNK" not in built:
    print("ERROR: fresh desktop binary has no Tauri bundle type placeholder", file=sys.stderr)
    sys.exit(2)
normalized = packaged.replace(b"__TAURI_BUNDLE_TYPE_VAR_PAC", b"__TAURI_BUNDLE_TYPE_VAR_UNK")
if normalized == built:
    print("match=tauri-bundle-type-patch (UNK -> PAC)")
    sys.exit(0)
print("ERROR: packaged crm-desktop differs from fresh build beyond Tauri bundle type patch", file=sys.stderr)
sys.exit(2)
PY
then
  cat "$ROOT/target/logs/pkg-desktop-compare.txt"
  die "pacman 包内 crm-desktop 与本次桌面构建二进制不一致（pkg=$PKG_DESKTOP_SHA built=$DESKTOP_SHA）"
fi
PKG_DESKTOP_COMPARE="$(<"$ROOT/target/logs/pkg-desktop-compare.txt")"
PKG_FILE_COUNT="$(tar --zstd -tf "$DIST_PKG" | wc -l | tr -d ' ')"
PKG_WEB_FILE_COUNT="$(find "$PKG_TMP/usr/lib/CRM-Car/web-dist" -type f | wc -l | tr -d ' ')"
if tar --zstd -tf "$DIST_PKG" | grep -Eq '(^|/)(target|node_modules)(/|$)'; then
  die "pacman 包内包含禁止目录（target/node_modules）"
fi

while IFS= read -r -d '' f; do
  verify_fresh "$f"
done < <(find "$DIST" -type f -print0 | LC_ALL=C sort -z)

WEB_TREE_SHA="$(cd "$ROOT/web/dist" && find . -type f -printf '%P\0' | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | awk '{print $1}')"
PKG_SHA="$(sha256_of "$DIST_PKG")"
SRC_SHA="$(sha256_of "$SRC_ARCHIVE")"
SRV_SHA="$(sha256_of "$DIST/server/x86_64/crm-server")"
BAK_SHA="$(sha256_of "$DIST/server/x86_64/crm-backup")"
DR_SHA="$(sha256_of "$DIST/server/x86_64/crm-dr")"
SEED_SHA="$(sha256_of "$DIST/server/x86_64/optional/crm-seed")"
PERF_SHA="$(sha256_of "$DIST/server/x86_64/optional/crm-perf")"
WINDOWS_SHA="$(sha256_of "$DIST/windows/x86_64/CRM-Car_${VERSION}_x64-setup.exe")"
ANDROID_SHA="$(sha256_of "$DIST/android/CRM-Car_${VERSION}_universal.apk")"
BUILD_END_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
BUILD_END_EPOCH="$(date +%s)"
BUILD_DURATION="$((BUILD_END_EPOCH - BUILD_START_EPOCH))"

cat >"$DIST/BUILD-INFO" <<EOF
format=1
product=CRM-Car
version=${VERSION}
pkgname=${PKGNAME}
pkgrel=${PKGREL}
head_commit=${HEAD_COMMIT}
head_commit_time=${HEAD_COMMIT_TIME}
head_tags=${HEAD_TAGS}
head_describe=${HEAD_DESCRIBE}
worktree_clean=${WORKTREE_CLEAN}
worktree_dirty_count=${WORKTREE_DIRTY_COUNT}
worktree_allow_dirty_override=${WORKTREE_ALLOW_DIRTY_OVERRIDE}
build_start_utc=${BUILD_START_UTC}
build_end_utc=${BUILD_END_UTC}
build_duration_seconds=${BUILD_DURATION}
platform=${PLATFORM}
os_pretty=${OS_PRETTY}
arch=${ARCH}
rustc=${RUSTC_VERSION}
cargo=${CARGO_VERSION}
node=${NODE_VERSION}
pnpm=${PNPM_VERSION}
pnpm_pinned=${PNPM_VERSION_PIN}
pnpm_resolution=corepack prepare pnpm@${PNPM_VERSION_PIN} --activate (COREPACK_HOME=target/corepack)
corepack=${COREPACK_VERSION}
npm=${NPM_VERSION}
npx=${NPX_VERSION}
tauri_cli=${TAURI_CLI_VERSION_LINE}
tauri_cli_version=${TAURI_CLI_VERSION}
tauri_cli_resolution=npx --yes --prefer-offline ${TAURI_CLI_SPEC} (tauri not required in PATH; npm_config_cache=target/npm-cache)
makepkg=${MAKEPKG_VERSION}
fakeroot=${FAKEROOT_VERSION}
zstd=${ZSTD_VERSION}
pacman=${PACMAN_VERSION}
git=${GIT_VERSION}
python3=${PYTHON_VERSION}
web_build=pnpm --dir web install --frozen-lockfile --store-dir target/pnpm-store && pnpm --dir web build
server_build=cargo build --release --workspace --bins --locked
desktop_build=npx --yes --prefer-offline ${TAURI_CLI_SPEC} build --bundles pacman --ci
pkg_build=makepkg -f --noconfirm (PKGBUILD patched: cp -a -> cp -a --no-preserve=ownership)
source_archive=git archive --format=tar --prefix=crm-car-${VERSION}/ HEAD | gzip -n -9
production_server_bins=crm-server crm-backup crm-dr
optional_dev_bins=crm-seed crm-perf (not in production required set)
web_dist_files=${WEB_FILE_COUNT}
web_dist_tree_sha256=${WEB_TREE_SHA}
source_archive_files=${SRC_FILE_COUNT}
package_files=${PKG_FILE_COUNT}
package_web_dist_files=${PKG_WEB_FILE_COUNT}
package_web_dist_matches_repo_web_dist=yes
package_desktop_matches_fresh_build=yes (${PKG_DESKTOP_COMPARE})
package_desktop_sha256=${PKG_DESKTOP_SHA}
built_desktop_sha256=${DESKTOP_SHA}
artifact_pacman_sha256=${PKG_SHA}
artifact_crm_server_sha256=${SRV_SHA}
artifact_crm_backup_sha256=${BAK_SHA}
artifact_crm_dr_sha256=${DR_SHA}
artifact_crm_seed_sha256=${SEED_SHA}
artifact_crm_perf_sha256=${PERF_SHA}
artifact_source_archive_sha256=${SRC_SHA}
artifact_windows_setup_sha256=${WINDOWS_SHA}
artifact_android_apk_sha256=${ANDROID_SHA}
windows_client_build=cargo-xwin + npx tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis --ci
android_client_build=npm ci (android/src-tauri) + npx tauri android build --apk --target aarch64 x86_64 --ci + zipalign/apksigner sign
EOF

python3 - "$DIST" "$VERSION" "$PKGNAME" "$PKGREL" "$HEAD_COMMIT" "$HEAD_COMMIT_TIME" \
  "$HEAD_TAGS" "$HEAD_DESCRIBE" "$WORKTREE_CLEAN" "$WORKTREE_ALLOW_DIRTY_OVERRIDE" \
  "$BUILD_START_UTC" "$BUILD_END_UTC" \
  "$RUSTC_VERSION" "$CARGO_VERSION" "$NODE_VERSION" "$PNPM_VERSION" "$COREPACK_VERSION" \
  "$TAURI_CLI_VERSION_LINE" "$MAKEPKG_VERSION" "$PLATFORM" <<'PY' || die "生成 MANIFEST.md 失败"
import hashlib
import sys
from pathlib import Path

(dist_s, version, pkgname, pkgrel, head, head_time, tags, describe,
 worktree_clean, allow_dirty, start, end, rustc, cargo, node, pnpm, corepack,
 tauri, makepkg,
 platform) = sys.argv[1:]
dist = Path(dist_s)


def purpose(rel: str) -> str:
    if rel.startswith("arch/x86_64/") and rel.endswith(".pkg.tar.zst"):
        return "Arch Linux x86_64 桌面 pacman 包（含 crm-desktop 与 web-dist 资源）"
    if rel == "server/x86_64/crm-server":
        return "同步/Web API 服务端二进制（生产必需）"
    if rel == "server/x86_64/crm-backup":
        return "备份/恢复/增量 CLI 二进制（生产必需）"
    if rel == "server/x86_64/crm-dr":
        return "容灾/DR CLI 二进制（生产必需）"
    if rel.startswith("server/x86_64/optional/"):
        return "可选开发工具二进制（非生产必需集）"
    if rel.startswith("server/migrations/"):
        return "SQL 迁移参考（二进制已内嵌迁移）"
    if rel.startswith("web/dist/"):
        return "生产 Web 静态资源副本（已与 pacman 包内 web-dist 比对一致）"
    if rel.startswith("source/"):
        return "源码归档（git archive HEAD，不含 target/node_modules/dist）"
    if rel.startswith("windows/x86_64/") and rel.endswith("-setup.exe"):
        return "Windows x86_64 在线客户端 NSIS 安装包"
    if rel.startswith("android/") and rel.endswith(".apk"):
        return "Android 在线客户端 universal APK（arm64-v8a + x86_64，已签名）"
    if rel == "licenses/LICENSE":
        return "MIT 许可证"
    if rel == "BUILD-INFO":
        return "构建元数据（HEAD/tag、工具链、平台、命令、耗时）"
    return "其他产物"


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


rows = []
for path in sorted(dist.rglob("*")):
    if not path.is_file():
        continue
    rel = path.relative_to(dist).as_posix()
    if rel in ("MANIFEST.md", "SHA256SUMS"):
        continue
    rows.append((rel, path.stat().st_size, sha256(path), purpose(rel)))

lines = [
    "# CRM-Car R2 产物清单（MANIFEST.md）",
    "",
    f"- 版本 / 包名 / pkgrel：{version} / {pkgname} / {pkgrel}",
    f"- 基线 HEAD：{head}（提交时间 {head_time}）",
    f"- HEAD tags：{tags}；describe：{describe}",
    f"- 工作区干净：{worktree_clean}（RELEASE_ALLOW_DIRTY 覆盖：{allow_dirty}）",
    f"- 构建时间（UTC）：{start} → {end}",
    f"- 平台：{platform}",
    f"- 工具链：rustc={rustc}；cargo={cargo}；node={node}；pnpm={pnpm}（corepack {corepack} 固定）；{tauri}；makepkg={makepkg}",
    f"- pnpm 固定：`corepack prepare pnpm@{pnpm} --activate`（`COREPACK_HOME=target/corepack`，实际版本与固定版本不一致即失败）",
    "",
    "## 构建命令",
    "",
    "- web：`pnpm --dir web install --frozen-lockfile` → `pnpm --dir web build`",
    "- server：`cargo build --release --workspace --bins --locked`",
    "- desktop：`npx --yes --prefer-offline @tauri-apps/cli@2.13.1 build --bundles pacman --ci` → `makepkg -f --noconfirm`（PKGBUILD `cp -a` 已确定性改为 `cp -a --no-preserve=ownership`）",
    "- windows client：`npx --yes --prefer-offline @tauri-apps/cli@2.13.1 build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis --ci`",
    "- android client：`npm ci`（android/src-tauri）→ `npx --yes --prefer-offline @tauri-apps/cli@2.13.1 android build --apk --target aarch64 x86_64 --ci` → `zipalign -p 4` → `apksigner sign`（签名密钥由环境变量提供，不入库）",
    "- source：`git archive HEAD`（`gzip -n`）",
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
    "校验：在产物目录执行 `sha256sum -c SHA256SUMS`（`SHA256SUMS` 覆盖除自身外的全部文件，含本清单与 BUILD-INFO）。",
    "生产必需集为 pacman 包 + `server/x86_64/{crm-server,crm-backup,crm-dr}` + `web/dist` + 源码归档 + `windows/x86_64/` Windows 安装包 + `android/` Android APK；`crm-seed`/`crm-perf` 位于 `server/x86_64/optional/`，不进入生产必需集。",
    "",
]
(dist / "MANIFEST.md").write_text("\n".join(lines), encoding="utf-8")
PY

(
  cd "$DIST" || exit 1
  find . -type f ! -name SHA256SUMS -printf '%P\0' | LC_ALL=C sort -z | xargs -0 sha256sum >SHA256SUMS
)
rc=$?
[ "$rc" -eq 0 ] || die "生成 SHA256SUMS 失败（exit=$rc）"
(
  cd "$DIST" || exit 1
  sha256sum -c --quiet SHA256SUMS
)
rc=$?
[ "$rc" -eq 0 ] || die "SHA256SUMS 自校验失败（sha256sum -c，exit=$rc）"
SHA256SUMS_COUNT="$(wc -l <"$DIST/SHA256SUMS" | tr -d ' ')"
SHA256SUMS_SHA="$(sha256_of "$DIST/SHA256SUMS")"
MANIFEST_SHA="$(sha256_of "$DIST/MANIFEST.md")"
BUILD_INFO_SHA="$(sha256_of "$DIST/BUILD-INFO")"

while IFS= read -r -d '' f; do
  mtime="$(stat -c %Y "$f")" || die "无法读取产物时间: $f"
  [ "$mtime" -gt "$HEAD_EPOCH" ] || die "产物 mtime 不晚于 HEAD 提交时间: $f"
done < <(find "$DIST" -type f -print0 | LC_ALL=C sort -z)

STATUS_POST="$(git status --porcelain 2>/dev/null)" || die "无法读取构建后工作区状态"
if [ "$STATUS_POST" != "$STATUS_PRE" ]; then
  printf '%s\n' "$STATUS_POST" >&2
  die "构建过程改变了受跟踪文件或产生了未忽略文件（git status 前后不一致），拒绝声明成功"
fi

say "== 完成 =="
say "输出目录: $DIST"
say "HEAD: $HEAD_COMMIT (${HEAD_COMMIT_TIME}) tags=${HEAD_TAGS} clean=${WORKTREE_CLEAN}"
say "工具: ${RUSTC_VERSION} | ${CARGO_VERSION} | node ${NODE_VERSION} | pnpm ${PNPM_VERSION} | ${TAURI_CLI_VERSION_LINE} | ${MAKEPKG_VERSION}"
say "pacman: dist/r2/arch/x86_64/${PKGNAME}-${VERSION}-${PKGREL}-x86_64.pkg.tar.zst sha256=${PKG_SHA}"
say "server: dist/r2/server/x86_64/{crm-server,crm-backup,crm-dr} sha256=${SRV_SHA},${BAK_SHA},${DR_SHA}"
say "windows: dist/r2/windows/x86_64/CRM-Car_${VERSION}_x64-setup.exe sha256=${WINDOWS_SHA}"
say "android: dist/r2/android/CRM-Car_${VERSION}_universal.apk sha256=${ANDROID_SHA}"
say "source: dist/r2/source/crm-car-${VERSION}-src.tar.gz sha256=${SRC_SHA}"
say "web-dist: dist/r2/web/dist (${WEB_FILE_COUNT} files, tree sha256=${WEB_TREE_SHA}; package matches=yes)"
say "MANIFEST.md sha256=${MANIFEST_SHA}"
say "BUILD-INFO sha256=${BUILD_INFO_SHA}"
say "SHA256SUMS (${SHA256SUMS_COUNT} files) sha256=${SHA256SUMS_SHA} (sha256sum -c PASS)"
say "耗时: ${BUILD_DURATION}s"
