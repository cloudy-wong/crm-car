#!/usr/bin/env bash
# R-013 证据：在隔离 dbus 会话里启动 Secret Service（gnome-keyring），验证 libsecret 存取主密钥。
# 依赖：secret-tool（libsecret）、dbus-run-session。gnome-keyring 若未安装，脚本从 Arch 镜像取到 /tmp 并解包（不改系统）。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

KR_ROOT="${KR_ROOT:-/tmp/crm-keyring}"
if ! command -v gnome-keyring-daemon >/dev/null 2>&1; then
  if [ ! -x "$KR_ROOT/usr/bin/gnome-keyring-daemon" ]; then
    mkdir -p "$KR_ROOT/pkgs"
    MIRROR="${ARCH_MIRROR:-https://mirrors.tuna.tsinghua.edu.cn/archlinux}"
    for f in "gnome-keyring-1:51.1-1-x86_64.pkg.tar.zst" "gcr-3.41.2-2-x86_64.pkg.tar.zst"; do
      [ -f "$KR_ROOT/pkgs/$f" ] || curl -sS -L -o "$KR_ROOT/pkgs/$f" "$MIRROR/extra/os/x86_64/$f"
    done
    for f in "$KR_ROOT"/pkgs/*.zst; do bsdtar -xf "$f" -C "$KR_ROOT"; done
  fi
  export LD_LIBRARY_PATH="$KR_ROOT/usr/lib:${LD_LIBRARY_PATH:-}"
  KEYRING_BIN="$KR_ROOT/usr/bin/gnome-keyring-daemon"
else
  KEYRING_BIN="$(command -v gnome-keyring-daemon)"
fi

export KEYRING_BIN
export CRM_ALLOW_SESSION_COLLECTION=1
dbus-run-session -- bash -c '
  set -euo pipefail
  export XDG_RUNTIME_DIR=/tmp/crm-keyring-run
  mkdir -p "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
  printf "crm-car-local-keyring" | "$KEYRING_BIN" --unlock --components=secrets --daemonize >/dev/null 2>&1
  sleep 1
  cargo run -q -p crm-core --example secret_roundtrip
'
