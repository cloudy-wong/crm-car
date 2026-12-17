#!/usr/bin/env bash
# 构建 CRM-Car 的 Windows 与 Android 在线客户端（0.2.0 起）。
#
# 用法（仓库根或任意目录）：
#   bash scripts/release-clients.sh [<输出目录>] [all|windows|android]
# 默认输出到 git 忽略的 dist/r2/：
#   windows/x86_64/CRM-Car_<version>_x64-setup.exe
#   android/CRM-Car_<version>_universal.apk
#
# 工具链要求：
# - Windows：cargo-xwin、rustup target x86_64-pc-windows-msvc、makensis、npx/Node；
# - Android：ANDROID_HOME、NDK_HOME（或 ANDROID_NDK_HOME）、JAVA_HOME、npm、npx；
# - Android 签名（发布必需）：
#   CRM_ANDROID_KEYSTORE / CRM_ANDROID_KEY_ALIAS / CRM_ANDROID_KEYSTORE_PASS，
#   可选 CRM_ANDROID_KEY_PASS（默认同 keystore 密码）；
#   本地验证可设 CRM_ANDROID_SKIP_SIGN=1 只生成未签名 APK。
#
# 产物不写入 git；android/src-tauri/gen/android 下的构建缓存与 node_modules 已忽略。
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT" || { echo "ERROR: 无法进入仓库根 $ROOT" >&2; exit 1; }

DIST="${1:-$ROOT/dist/r2}"
TARGETS="${2:-${CRM_CLIENT_TARGET:-all}}"
case "$DIST" in /*) ;; *) DIST="$ROOT/$DIST" ;; esac

TAURI_CLI_VERSION="2.13.1"
TAURI_CLI_SPEC="@tauri-apps/cli@${TAURI_CLI_VERSION}"
TAURI_VERSION="$(python3 - "$ROOT/windows/src-tauri/tauri.conf.json" <<'PY'
import json
import sys
print(json.load(open(sys.argv[1], encoding="utf-8"))["version"])
PY
)" || { echo "ERROR: 无法读取客户端版本" >&2; exit 1; }

WINDOWS_SETUP="windows/x86_64/CRM-Car_${TAURI_VERSION}_x64-setup.exe"
ANDROID_APK="android/CRM-Car_${TAURI_VERSION}_universal.apk"

say() { printf '[clients] %s\n' "$*"; }
die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }
require_cmd() {
  local name="$1" hint="${2:-}" resolved
  if ! resolved="$(command -v "$name" 2>/dev/null)" || [ -z "$resolved" ]; then
    die "缺少必需命令: $name${hint:+（$hint）}"
  fi
}

mkdir -p "$ROOT/target/tmp" "$ROOT/target/logs" "$ROOT/target/npm-cache" "$ROOT/target/gradle-home"
export TMPDIR="$ROOT/target/tmp"
export npm_config_cache="$ROOT/target/npm-cache"

build_windows() {
  say "Windows 客户端：cargo-xwin + Tauri NSIS"
  require_cmd cargo "Windows 交叉编译需要 Rust"
  require_cmd npx "需要 Node.js"
  require_cmd makensis "需要 NSIS（同时可设置 PATH 指向本机 NSIS）"
  if ! cargo xwin --version >/dev/null 2>&1; then
    die "缺少 cargo-xwin（cargo install --locked cargo-xwin）"
  fi
  if ! rustup target list --installed | grep -qx 'x86_64-pc-windows-msvc'; then
    die "缺少 Rust 目标 x86_64-pc-windows-msvc（rustup target add x86_64-pc-windows-msvc）"
  fi
  rm -rf "$ROOT/windows/src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis"
  (
    cd "$ROOT/windows/src-tauri" || exit 1
    env PATH="$PATH" \
      npx --yes --prefer-offline "$TAURI_CLI_SPEC" build \
        --runner cargo-xwin \
        --target x86_64-pc-windows-msvc \
        --bundles nsis --ci
  ) >"$ROOT/target/logs/windows-client-release.log" 2>&1
  local rc=$?
  if [ "$rc" -ne 0 ]; then
    tail -50 "$ROOT/target/logs/windows-client-release.log" >&2
    die "Windows 客户端构建失败（exit=$rc；日志 target/logs/windows-client-release.log）"
  fi
  local setup="$ROOT/windows/src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/CRM-Car_${TAURI_VERSION}_x64-setup.exe"
  [ -s "$setup" ] || die "Windows 安装包未生成: $setup"
  install -D -m 0644 "$setup" "$DIST/$WINDOWS_SETUP"
  say "Windows 安装包: ${DIST#$ROOT/}/$WINDOWS_SETUP"
}

build_android() {
  say "Android 客户端：Tauri mobile（aarch64 + x86_64）"
  require_cmd npm "需要 Node.js/npm"
  require_cmd npx "需要 Node.js"
  [ -n "${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}" ] || die "缺少 ANDROID_HOME/ANDROID_SDK_ROOT"
  local sdk="${ANDROID_HOME:-$ANDROID_SDK_ROOT}"
  [ -d "$sdk" ] || die "Android SDK 目录不存在: $sdk"
  [ -n "${NDK_HOME:-${ANDROID_NDK_HOME:-}}" ] || die "缺少 NDK_HOME/ANDROID_NDK_HOME"
  local ndk="${NDK_HOME:-$ANDROID_NDK_HOME}"
  [ -d "$ndk" ] || die "Android NDK 目录不存在: $ndk"
  [ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/java" ] || die "缺少可用的 JAVA_HOME"

  local build_tools="$sdk/build-tools"
  local zipalign apksigner
  zipalign="$(find "$build_tools" -maxdepth 2 -name zipalign -type f 2>/dev/null | sort | tail -1)"
  apksigner="$(find "$build_tools" -maxdepth 2 -name apksigner -type f 2>/dev/null | sort | tail -1)"
  [ -n "$zipalign" ] && [ -x "$zipalign" ] || die "未找到 Android build-tools zipalign"
  [ -n "$apksigner" ] && [ -x "$apksigner" ] || die "未找到 Android build-tools apksigner"

  ( cd "$ROOT/android/src-tauri" && npm ci --no-audit --no-fund --prefer-offline ) \
    >"$ROOT/target/logs/android-npm-ci.log" 2>&1
  local rc=$?
  if [ "$rc" -ne 0 ]; then
    tail -30 "$ROOT/target/logs/android-npm-ci.log" >&2
    die "Android npm ci 失败（exit=$rc）"
  fi

  rm -rf "$ROOT/android/src-tauri/gen/android/app/build/outputs/apk"
  (
    cd "$ROOT/android" || exit 1
    env \
      ANDROID_HOME="$sdk" ANDROID_SDK_ROOT="$sdk" \
      NDK_HOME="$ndk" ANDROID_NDK_HOME="$ndk" \
      JAVA_HOME="$JAVA_HOME" \
      GRADLE_USER_HOME="$ROOT/target/gradle-home" \
      npx --yes --prefer-offline "$TAURI_CLI_SPEC" android build \
        --apk --target aarch64 x86_64 --ci
  ) >"$ROOT/target/logs/android-client-release.log" 2>&1
  rc=$?
  if [ "$rc" -ne 0 ]; then
    tail -50 "$ROOT/target/logs/android-client-release.log" >&2
    die "Android 客户端构建失败（exit=$rc；日志 target/logs/android-client-release.log）"
  fi

  local unsigned="$ROOT/android/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk"
  [ -s "$unsigned" ] || die "Android 未签名 APK 未生成: $unsigned"
  mkdir -p "$DIST/android" "$ROOT/target/android-signing"
  if [ "${CRM_ANDROID_SKIP_SIGN:-0}" = "1" ]; then
    install -D -m 0644 "$unsigned" "$DIST/android/CRM-Car_${TAURI_VERSION}_universal-unsigned.apk"
    say "Android 未签名 APK（CRM_ANDROID_SKIP_SIGN=1）: ${DIST#$ROOT/}/android/CRM-Car_${TAURI_VERSION}_universal-unsigned.apk"
    return 0
  fi

  [ -n "${CRM_ANDROID_KEYSTORE:-}" ] || die "缺少 CRM_ANDROID_KEYSTORE（Android 发布签名密钥库路径）"
  [ -s "$CRM_ANDROID_KEYSTORE" ] || die "Android 签名密钥库不存在: $CRM_ANDROID_KEYSTORE"
  [ -n "${CRM_ANDROID_KEYSTORE_PASS:-}" ] || die "缺少 CRM_ANDROID_KEYSTORE_PASS"
  local alias="${CRM_ANDROID_KEY_ALIAS:-crmcar}"
  local keypass="${CRM_ANDROID_KEY_PASS:-$CRM_ANDROID_KEYSTORE_PASS}"
  local aligned="$ROOT/target/android-signing/aligned.apk"
  local passfile="$ROOT/target/android-signing/.pass"
  printf '%s\n' "$CRM_ANDROID_KEYSTORE_PASS" >"$passfile"
  chmod 600 "$passfile"
  local keypassfile="$ROOT/target/android-signing/.keypass"
  printf '%s\n' "$keypass" >"$keypassfile"
  chmod 600 "$keypassfile"
  "$zipalign" -f -p 4 "$unsigned" "$aligned" || die "zipalign 失败"
  "$apksigner" sign \
    --ks "$CRM_ANDROID_KEYSTORE" \
    --ks-key-alias "$alias" \
    --ks-pass "file:$passfile" \
    --key-pass "file:$keypassfile" \
    --out "$DIST/$ANDROID_APK" "$aligned" \
    >"$ROOT/target/logs/android-apksigner.log" 2>&1 || {
      tail -30 "$ROOT/target/logs/android-apksigner.log" >&2
      rm -f "$passfile" "$keypassfile"
      die "APK 签名失败"
    }
  rm -f "$passfile" "$keypassfile"
  "$apksigner" verify --verbose "$DIST/$ANDROID_APK" \
    >"$ROOT/target/logs/android-apksigner-verify.log" 2>&1 || die "APK 签名校验失败"
  say "Android APK: ${DIST#$ROOT/}/$ANDROID_APK"
}

mkdir -p "$DIST/windows/x86_64" "$DIST/android"

case "$TARGETS" in
  windows) build_windows ;;
  android) build_android ;;
  all)
    build_windows
    build_android
    ;;
  *) die "未知平台: $TARGETS（可选 all|windows|android）" ;;
esac

say "客户端产物已写入 ${DIST#$ROOT/}"
