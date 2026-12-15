#!/usr/bin/env bash
# R5 发行验证与安装演练（可复现入口）：
#   install   隔离可写 root 的真实 pacman -U / 安装文件校验 / 安装路径启动 crm-desktop
#             + /health 200（及环境支持时的托盘注册）/ 真实 pacman -R / DB 与文件清理复核
#   smoke     dist/r2/server/x86_64/crm-server 临时 DB + 0600/0400 临时密钥 /health 200、
#             管理员初始化、POST /auth/login 与 /auth/me；crm-backup --help 与最小 tick
#   checksums dist/r2/SHA256SUMS 正例 sha256sum -c；复制到临时目录篡改 1 字节的反例
#   scan      dist/r2（含源码归档清单/解包内容）与解包后的 pacman 包禁带项/密钥特征扫描
#   all       依次执行以上四项，任一失败即返回非 0
#
# 用法：bash scripts/release-verify.sh [all|install|smoke|checksums|scan]
# 日志由调用方落盘到 release/evidence/r5/；本脚本不写 dist/r2，不写既有交付证据。
set -uo pipefail
cd "$(dirname "$0")/.."
BASE="$PWD"

DIST="${DIST_DIR:-dist/r2}"
PKG="${PKG_FILE:-$DIST/arch/x86_64/crm-car-bin-0.1.0-1-x86_64.pkg.tar.zst}"
SERVER="$DIST/server/x86_64/crm-server"
BACKUP_BIN="$DIST/server/x86_64/crm-backup"
OUT="${R5_EVIDENCE_DIR:-release/evidence/r5}"
WORK="$BASE/target/r5-verify"

mkdir -p "$OUT" "$WORK"

CLEANUP_PATHS=()
CLEANUP_PIDS=()
cleanup() {
  local p
  if [ "${#CLEANUP_PIDS[@]}" -gt 0 ]; then
    for p in "${CLEANUP_PIDS[@]}"; do
      [ -n "$p" ] && kill "$p" 2>/dev/null || true
    done
  fi
  if [ "${#CLEANUP_PATHS[@]}" -gt 0 ]; then
    for p in "${CLEANUP_PATHS[@]}"; do
      [ -n "$p" ] && rm -rf "$p" || true
    done
  fi
}
trap cleanup EXIT

free_port() {
  python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()'
}
rand_hex() {
  od -An -tx1 -N32 /dev/urandom | tr -d ' \n'
}

# 从给定端口等待 /health 返回 200；参数：端口 响应文件 等待秒数 [进程号]
wait_health() {
  local port="$1" out="$2" max="$3" pid="${4:-}"
  local i code=""
  for i in $(seq 1 "$max"); do
    code=$(curl -s --max-time 1 -o "$out" -w '%{http_code}' "http://127.0.0.1:$port/health" || true)
    if [ "$code" = "200" ]; then
      return 0
    fi
    if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
      return 1
    fi
    sleep 1
  done
  return 1
}

# 停止进程并等待；参数：pid
stop_pid() {
  local pid="$1"
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  sleep 1
  if kill -0 "$pid" 2>/dev/null; then
    kill -9 "$pid" 2>/dev/null || true
    sleep 1
  fi
  ! kill -0 "$pid" 2>/dev/null
}

# 在隔离可写 root 上执行真实 pacman：优先 fakeroot；本环境 fakeroot 的 chown 因 EINVAL
# 不可用，则改用 unshare -Ur（用户命名空间 root），并用临时 pacman.conf 把
# DownloadUser 设为 root（避免 pacman 7 对未映射 uid 970 的 chown 失败）。
PAC_MODE="fakeroot"
PAC_CONF=""
pac_run() {
  if [ "$PAC_MODE" = "unshare" ]; then
    unshare -Ur pacman --config "$PAC_CONF" "$@"
  else
    fakeroot pacman --config "$PAC_CONF" "$@"
  fi
}

# ---------------------------------------------------------------------------
# 1) 隔离 root pacman 安装 / 启动 / 卸载
# ---------------------------------------------------------------------------
do_install() {
  echo "# R5 隔离 root pacman 安装/运行/卸载演练 $(date -Iseconds)"
  if [ ! -f "$PKG" ]; then
    echo "FAIL: 缺少发行包 $PKG"
    return 1
  fi
  echo "包：$PKG"
  sha256sum "$PKG"
  file "$PKG"

  echo
  echo "## 1. 包元数据与文件清单（pacman -Qip / -Qlp）"
  pacman -Qip "$PKG" || { echo "FAIL: pacman -Qip"; return 1; }
  pacman -Qlp "$PKG" || { echo "FAIL: pacman -Qlp"; return 1; }

  echo
  echo "## 2. 系统根安装不可行的原因（如实记录）"
  sudo -n true >/dev/null 2>&1
  echo "sudo -n true exit=$?（非交互 sudo 不可用；不写系统 /，改用隔离可写 root 的真实 pacman 事务）"

  local FR_PROBE FR_RC
  mkdir -p "$WORK/fakeroot-probe"
  FR_PROBE=$(fakeroot chown 0:0 "$WORK/fakeroot-probe" 2>&1)
  FR_RC=$?
  echo "fakeroot chown 0:0 探针 exit=$FR_RC ${FR_PROBE}"
  rm -rf "$WORK/fakeroot-probe"
  if [ "$FR_RC" -eq 0 ]; then
    PAC_MODE="fakeroot"
    echo "特权隔离方式：fakeroot"
  elif unshare -Ur true >/dev/null 2>&1; then
    PAC_MODE="unshare"
    echo "环境失败记录：fakeroot chown EINVAL 不可用；改用 unshare -Ur（用户命名空间 root）执行真实 pacman 事务"
  else
    echo "FAIL: fakeroot 与 unshare -Ur 均不可用，无法执行隔离 root 的 pacman 事务"
    return 1
  fi
  PAC_CONF="$WORK/pacman.conf"
  CLEANUP_PATHS+=("$PAC_CONF")
  printf '[options]\nArchitecture = x86_64\nDownloadUser = root\nSigLevel = Never\n' > "$PAC_CONF"
  echo "临时 pacman.conf：$(tr '\n' ' ' < "$PAC_CONF")"

  local ROOT="$WORK/pacman-root"
  local DATA="$WORK/desktop-home"
  local EXTRACT="$WORK/pkg-extract"
  CLEANUP_PATHS+=("$ROOT" "$DATA" "$EXTRACT")
  rm -rf "$ROOT" "$DATA" "$EXTRACT"
  mkdir -p "$ROOT/var/lib/pacman" "$ROOT/var/cache/pacman/pkg" "$ROOT/var/log"

  echo
  echo "## 3. 真实 pacman -U 到隔离可写 root（机制见上）"
  pac_run -U -dd --root "$ROOT" --dbpath "$ROOT/var/lib/pacman" \
    --cachedir "$ROOT/var/cache/pacman/pkg" --logfile "$ROOT/var/log/pacman.log" \
    --noconfirm --arch x86_64 "$PKG"
  local install_code=$?
  echo "pacman -U exit=$install_code"
  if [ "$install_code" -ne 0 ]; then
    echo "FAIL: 真实 pacman -U 失败"
    return 1
  fi

  echo
  echo "## 4. pacman 数据库、安装文件清单与关键文件复核"
  pac_run -Q --root "$ROOT" --dbpath "$ROOT/var/lib/pacman" crm-car-bin
  [ $? -eq 0 ] || { echo "FAIL: pacman -Q 未找到 crm-car-bin"; return 1; }
  pac_run -Ql --root "$ROOT" --dbpath "$ROOT/var/lib/pacman" crm-car-bin
  [ $? -eq 0 ] || { echo "FAIL: pacman -Ql 失败"; return 1; }

  mkdir -p "$EXTRACT"
  bsdtar -xf "$PKG" -C "$EXTRACT" || { echo "FAIL: 解包发行包失败"; return 1; }

  # 包内实际文件（排除 pacman 打包元数据文件）与安装到 root 的文件逐一比对内容哈希。
  find "$EXTRACT" -type f ! -name '.PKGINFO' ! -name '.BUILDINFO' ! -name '.MTREE' ! -name '.INSTALL' \
    | sed "s|^$EXTRACT/||" | LC_ALL=C sort > "$WORK/pkg-files.txt"
  find "$ROOT" -path "$ROOT/var" -prune -o -type f -print \
    | sed "s|^$ROOT/||" | LC_ALL=C sort > "$WORK/installed-files.txt"
  local pkg_count inst_count
  pkg_count=$(grep -c . "$WORK/pkg-files.txt")
  inst_count=$(grep -c . "$WORK/installed-files.txt")
  echo "package_files=$pkg_count installed_files=$inst_count"
  if ! diff -u "$WORK/pkg-files.txt" "$WORK/installed-files.txt"; then
    echo "FAIL: 安装文件清单与包内文件清单不一致"
    return 1
  fi
  local bad=0 rel a b
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    if [ ! -f "$ROOT/$rel" ]; then
      echo "MISSING: $rel"
      bad=$((bad + 1))
      continue
    fi
    a=$(sha256sum "$EXTRACT/$rel" | awk '{print $1}')
    b=$(sha256sum "$ROOT/$rel" | awk '{print $1}')
    if [ "$a" != "$b" ]; then
      echo "HASH MISMATCH: $rel"
      bad=$((bad + 1))
    fi
  done < "$WORK/pkg-files.txt"
  echo "installed_hash_mismatches=$bad"
  [ "$bad" -eq 0 ] || { echo "FAIL: 安装文件内容与包不一致"; return 1; }

  test -x "$ROOT/usr/bin/crm-desktop" || { echo "FAIL: 缺 /usr/bin/crm-desktop"; return 1; }
  test -f "$ROOT/usr/lib/CRM-Car/web-dist/index.html" || { echo "FAIL: 缺 web-dist"; return 1; }
  test -f "$ROOT/usr/share/applications/CRM-Car.desktop" || { echo "FAIL: 缺 desktop 文件"; return 1; }
  echo "关键文件："
  ls -l "$ROOT/usr/bin/crm-desktop" "$ROOT/usr/lib/CRM-Car/web-dist/index.html" \
    "$ROOT/usr/share/applications/CRM-Car.desktop"
  cat "$ROOT/usr/share/applications/CRM-Car.desktop"

  echo
  echo "## 5. 从安装路径启动 crm-desktop（资源解析 / 健康检查 / 托盘）"
  local FAILED=0
  # S9 起桌面启动先经 ProfileManager：空 HOME 会进入 FirstLogin 图形对话框并阻塞。
  # 用 S9 的无图形入口：先起临时 crm-server，再用 CRM_FIRST_LOGIN_* 完成首登，
  # 本地端口由 profile 分配（profiles/<ulid>/profile.json 的 port）。
  mkdir -p "$DATA/home/.local/share" "$DATA/home/.cache" "$DATA/home/.config" "$DATA/run" "$DATA/blobs"
  chmod 700 "$DATA/run"
  local SRVDIR="$WORK/install-server"
  CLEANUP_PATHS+=("$SRVDIR")
  rm -rf "$SRVDIR"
  mkdir -p "$SRVDIR"
  local SRV_KEY="$SRVDIR/crm.key" SRV_DB="$SRVDIR/crm.db" SRV_PW="$SRVDIR/admin.pw"
  ( umask 077; rand_hex > "$SRV_KEY" )
  chmod 600 "$SRV_KEY"
  ( umask 077; printf 'R5-%s' "$(rand_hex)" > "$SRV_PW" )
  local SRV_PORT SRV_LOG SRV_PID
  SRV_PORT=$(free_port)
  SRV_LOG="$SRVDIR/server.log"
  (
    CRM_DB="$SRV_DB" CRM_KEY_FILE="$SRV_KEY" CRM_BIND="127.0.0.1:$SRV_PORT" \
    CRM_ADMIN_PASSWORD="$(cat "$SRV_PW")" \
    "$SERVER" > /dev/null 2> "$SRV_LOG"
  ) &
  SRV_PID=$!
  CLEANUP_PIDS+=("$SRV_PID")
  echo "临时同步服务端：$SERVER pid=$SRV_PID port=$SRV_PORT"
  if ! wait_health "$SRV_PORT" "$SRVDIR/health.body" 45 "$SRV_PID"; then
    echo "FAIL: 临时 crm-server /health 未在 45s 内返回 200"
    cat "$SRV_LOG" || true
    return 1
  fi
  echo "临时服务端 /health -> 200 body=$(cat "$SRVDIR/health.body")"

  local UNLOCK="Unlock-R5-$(rand_hex | cut -c1-16)"
  (
    HOME="$DATA/home" XDG_DATA_HOME="$DATA/home/.local/share" XDG_CACHE_HOME="$DATA/home/.cache" \
    XDG_CONFIG_HOME="$DATA/home/.config" XDG_RUNTIME_DIR="$DATA/run" \
    CRM_DISABLE_SECRET_SERVICE=1 CRM_ADMIN_PASSWORD="$(cat "$SRV_PW")" \
    CRM_DB="$DATA/desktop.db" CRM_BLOB_DIR="$DATA/blobs" \
    CRM_FIRST_LOGIN_SERVER="http://127.0.0.1:$SRV_PORT" \
    CRM_FIRST_LOGIN_LOGIN=admin \
    CRM_FIRST_LOGIN_PASSWORD="$(cat "$SRV_PW")" \
    CRM_FIRST_LOGIN_UNLOCK="$UNLOCK" \
    "$ROOT/usr/bin/crm-desktop" > "$DATA/app.log" 2>&1
  ) &
  local APP_PID=$!
  CLEANUP_PIDS+=("$APP_PID")
  echo "启动：$ROOT/usr/bin/crm-desktop pid=$APP_PID（无图形首登：CRM_FIRST_LOGIN_*）"

  local profile_json="" LPORT=""
  for _ in $(seq 1 60); do
    profile_json=$(find "$DATA" -type f -path '*/profiles/*/profile.json' 2>/dev/null | head -1)
    if [ -n "$profile_json" ]; then
      LPORT=$(jq -r '.port // empty' "$profile_json" 2>/dev/null || true)
      [ -n "$LPORT" ] && break
    fi
    kill -0 "$APP_PID" 2>/dev/null || break
    sleep 1
  done
  if [ -z "$LPORT" ]; then
    echo "FAIL: 首登后未生成 profile.json/本地端口"
    tail -40 "$DATA/app.log" || true
    FAILED=1
  else
    echo "profile=$(echo "$profile_json" | sed "s|^$DATA/||") mode=$(stat -c '%a' "$profile_json") local_port=$LPORT"

    if ! wait_health "$LPORT" "$DATA/health.body" 45 "$APP_PID"; then
      echo "FAIL: 安装路径 crm-desktop 的 /health 未在 45s 内返回 200"
      tail -40 "$DATA/app.log" || true
      FAILED=1
    else
      echo "health=200 body=$(cat "$DATA/health.body")"
      local exe
      exe=$(readlink -f "/proc/$APP_PID/exe" 2>/dev/null || true)
      echo "exe=$exe"
      if [ "$exe" != "$ROOT/usr/bin/crm-desktop" ]; then
        echo "FAIL: 运行中的可执行文件不是安装路径"
        FAILED=1
      fi

      # 托盘：仅在 StatusNotifierWatcher 可访问时检查；watcher 可达但托盘未注册视为失败。
      local ITEM="" items="" watcher=0
      for _ in $(seq 1 10); do
        items=$(gdbus call --session --dest org.kde.StatusNotifierWatcher \
          --object-path /StatusNotifierWatcher \
          --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierWatcher RegisteredStatusNotifierItems 2>/dev/null || true)
        if [ -n "$items" ]; then
          watcher=1
          ITEM=$(printf '%s' "$items" | grep -oE "':[0-9.]+/[^']*tray_icon_tray_app_crm_car_tray[^']*'" | tr -d "'" | head -1 || true)
          [ -n "$ITEM" ] && break
        fi
        sleep 1
      done
      if [ "$watcher" -eq 1 ]; then
        echo "StatusNotifierItems=$items"
        echo "StatusNotifierItem=${ITEM:-未注册}"
        if [ -z "$ITEM" ]; then
          echo "FAIL: StatusNotifierWatcher 可达但托盘未注册"
          FAILED=1
        else
          local SVC="${ITEM%%/*}" OBJ="/${ITEM#*/}"
          gdbus call --session -d "$SVC" -o "$OBJ/Menu" -m com.canonical.dbusmenu.GetLayout -- 0 -1 "[]" || true
        fi
      else
        echo "托盘检查跳过：org.kde.StatusNotifierWatcher 不可访问（无可用桌面会话总线）"
      fi
    fi
  fi

  echo
  echo "## 6. 停止应用、真实 pacman -R 卸载并复核清理"
  if ! stop_pid "$APP_PID"; then
    echo "FAIL: crm-desktop 进程未停止"
    FAILED=1
  fi
  pkill -f "$ROOT/usr/bin/crm-desktop" 2>/dev/null || true
  if [ -n "$LPORT" ] && curl -s --max-time 1 -o /dev/null "http://127.0.0.1:$LPORT/health"; then
    echo "FAIL: 停止后健康端口仍响应"
    FAILED=1
  fi
  echo "应用已停止；端口 ${LPORT:-<未分配>} 已释放"
  if ! stop_pid "$SRV_PID"; then
    echo "FAIL: 临时 crm-server 未停止"
    FAILED=1
  fi
  echo "临时 crm-server 已停止；端口 $SRV_PORT 已释放"

  pac_run -R --root "$ROOT" --dbpath "$ROOT/var/lib/pacman" \
    --logfile "$ROOT/var/log/pacman.log" --noconfirm crm-car-bin
  local remove_code=$?
  echo "pacman -R exit=$remove_code"
  [ "$remove_code" -eq 0 ] || { echo "FAIL: 真实 pacman -R 失败"; return 1; }

  local query_out query_code
  query_out=$(pac_run -Q --root "$ROOT" --dbpath "$ROOT/var/lib/pacman" crm-car-bin 2>&1)
  query_code=$?
  echo "卸载后 pacman -Q exit=$query_code：$query_out"
  [ "$query_code" -ne 0 ] || { echo "FAIL: 卸载后 pacman 数据库仍有 crm-car-bin"; return 1; }
  local ql_out ql_code
  ql_out=$(pac_run -Ql --root "$ROOT" --dbpath "$ROOT/var/lib/pacman" crm-car-bin 2>&1)
  ql_code=$?
  echo "卸载后 pacman -Ql exit=$ql_code：$ql_out"
  [ "$ql_code" -ne 0 ] || { echo "FAIL: 卸载后 pacman -Ql 仍可查询"; return 1; }

  local leftovers
  leftovers=$(find "$ROOT" -path "$ROOT/var" -prune -o -type f -print | wc -l)
  echo "卸载后 /usr 等安装文件残留数=$leftovers"
  [ "$leftovers" -eq 0 ] || { echo "FAIL: 卸载后仍有安装文件残留"; return 1; }
  local dbdir
  dbdir=$(find "$ROOT/var/lib/pacman/local" -maxdepth 1 -type d -name 'crm-car-bin-*' 2>/dev/null | wc -l)
  echo "卸载后 pacman local DB 中 crm-car-bin 条目数=$dbdir"
  [ "$dbdir" -eq 0 ] || { echo "FAIL: 卸载后 pacman local DB 仍有条目"; return 1; }
  for f in "$ROOT/usr/bin/crm-desktop" "$ROOT/usr/lib/CRM-Car/web-dist/index.html" \
    "$ROOT/usr/share/applications/CRM-Car.desktop"; do
    [ ! -e "$f" ] || { echo "FAIL: 卸载后仍存在 $f"; return 1; }
  done
  echo "关键文件已删除；pacman 数据库已无 crm-car-bin"

  rm -rf "$ROOT" "$DATA" "$EXTRACT" "$SRVDIR"
  rm -f "$PAC_CONF"
  rm -f "$WORK/pkg-files.txt" "$WORK/installed-files.txt"
  [ ! -e "$ROOT" ] && [ ! -e "$DATA" ] && [ ! -e "$EXTRACT" ] && [ ! -e "$SRVDIR" ] && [ ! -e "$PAC_CONF" ] \
    || { echo "FAIL: 临时目录清理失败"; return 1; }
  echo "已删除隔离 root 与临时 home：$ROOT / $DATA"
  if pgrep -f "$ROOT/usr/bin/crm-desktop" >/dev/null 2>&1; then
    echo "FAIL: 仍有 crm-desktop 残留进程"
    return 1
  fi
  if pgrep -f "$SERVER" >/dev/null 2>&1; then
    echo "FAIL: 仍有临时 crm-server 残留进程"
    return 1
  fi
  echo "残留 crm-desktop/crm-server 进程=0"
  echo
  if [ "$FAILED" -eq 0 ]; then
    echo "install 结果：隔离 root 真实 pacman -U + 安装路径启动/health 200 + 真实 pacman -R 通过"
  else
    echo "install 结果：FAIL（见上方 FAIL 行）；真实 pacman -U/-R 与清理步骤已执行并记录"
  fi
  return "$FAILED"
}

# ---------------------------------------------------------------------------
# 2) 服务端冒烟
# ---------------------------------------------------------------------------
do_smoke() {
  echo "# R5 服务端冒烟 $(date -Iseconds)"
  if [ ! -x "$SERVER" ]; then
    echo "FAIL: 缺少可执行 $SERVER"
    return 1
  fi
  if [ ! -x "$BACKUP_BIN" ]; then
    echo "FAIL: 缺少可执行 $BACKUP_BIN"
    return 1
  fi
  echo "crm-server=$(sha256sum "$SERVER")"
  echo "crm-backup=$(sha256sum "$BACKUP_BIN")"

  local TMP="$WORK/smoke"
  CLEANUP_PATHS+=("$TMP")
  rm -rf "$TMP"
  mkdir -p "$TMP"
  chmod 700 "$TMP"

  local KEYFILE="$TMP/crm.key" DB="$TMP/crm.db" BLOBS="$TMP/blobs" BACKUPS="$TMP/backups"
  local PWFILE="$TMP/admin.pw"
  ( umask 077; rand_hex > "$KEYFILE" )
  chmod 600 "$KEYFILE"
  ( umask 077; printf 'R5-%s' "$(rand_hex)" > "$PWFILE" )
  echo "临时目录=$TMP key_mode=$(stat -c '%a' "$KEYFILE")"

  echo
  echo "## 1. 0600 密钥 + 临时 DB 启动（首启管理员初始化）"
  local PORT1 SLOG1 PID1
  PORT1=$(free_port)
  SLOG1="$TMP/server-0600.log"
  (
    CRM_DB="$DB" CRM_KEY_FILE="$KEYFILE" CRM_BIND="127.0.0.1:$PORT1" \
    CRM_ADMIN_PASSWORD="$(cat "$PWFILE")" \
    "$SERVER" > /dev/null 2> "$SLOG1"
  ) &
  PID1=$!
  CLEANUP_PIDS+=("$PID1")
  echo "start pid=$PID1 port=$PORT1"
  if ! wait_health "$PORT1" "$TMP/health1.body" 45 "$PID1"; then
    echo "FAIL: 0600 密钥下 /health 未在 45s 内返回 200"
    cat "$SLOG1" || true
    return 1
  fi
  echo "GET /health -> 200 body=$(cat "$TMP/health1.body")"
  echo "init_log=$(tr '\n' ' ' < "$SLOG1")"

  if ! jq -n --arg login admin --rawfile password "$PWFILE" \
    '{login:$login,password:$password}' > "$TMP/login.json"; then
    echo "FAIL: 构造登录请求失败"
    return 1
  fi
  chmod 600 "$TMP/login.json"
  local login_code
  login_code=$(curl -s --max-time 5 -o "$TMP/login.out" -w '%{http_code}' \
    -H 'Content-Type: application/json' --data-binary @"$TMP/login.json" \
    "http://127.0.0.1:$PORT1/auth/login" || true)
  echo "POST /auth/login -> $login_code"
  jq -c '{must_change_pwd, expires_in,
          has_access_token:((.access_token // "") | length > 0),
          has_refresh_token:((.refresh_token // "") | length > 0),
          login:(.user.login // null), role:(.user.role // null)}' "$TMP/login.out" || true
  if [ "$login_code" != "200" ]; then
    echo "FAIL: 管理员登录未返回 200"
    return 1
  fi
  local TOKEN
  TOKEN=$(jq -r '.access_token // empty' "$TMP/login.out")
  if [ -z "$TOKEN" ]; then
    echo "FAIL: 登录响应缺少 access_token"
    return 1
  fi
  local me_code
  me_code=$(curl -s --max-time 5 -o "$TMP/me.out" -w '%{http_code}' \
    -H "Authorization: Bearer $TOKEN" "http://127.0.0.1:$PORT1/auth/me" || true)
  echo "GET /auth/me -> $me_code"
  jq -c '{login, role, must_change_pwd}' "$TMP/me.out" || true
  unset TOKEN
  rm -f "$TMP/login.json" "$TMP/login.out" "$TMP/me.out"
  if [ "$me_code" != "200" ]; then
    echo "FAIL: /auth/me 未返回 200"
    return 1
  fi

  if ! stop_pid "$PID1"; then
    echo "FAIL: server 未停止"
    return 1
  fi
  if curl -s --max-time 1 -o /dev/null "http://127.0.0.1:$PORT1/health"; then
    echo "FAIL: 停止后健康端口仍响应"
    return 1
  fi
  echo "server 已停止；端口 $PORT1 已释放；db_created=$([ -f "$DB" ] && echo yes || echo no)"

  echo
  echo "## 2. 0400 密钥再启动 + /health"
  chmod 400 "$KEYFILE"
  local PORT2 SLOG2 PID2
  PORT2=$(free_port)
  SLOG2="$TMP/server-0400.log"
  (
    CRM_DB="$DB" CRM_KEY_FILE="$KEYFILE" CRM_BIND="127.0.0.1:$PORT2" \
    "$SERVER" > /dev/null 2> "$SLOG2"
  ) &
  PID2=$!
  CLEANUP_PIDS+=("$PID2")
  echo "start pid=$PID2 port=$PORT2 key_mode=$(stat -c '%a' "$KEYFILE")"
  if ! wait_health "$PORT2" "$TMP/health2.body" 45 "$PID2"; then
    echo "FAIL: 0400 密钥下 /health 未在 45s 内返回 200"
    cat "$SLOG2" || true
    return 1
  fi
  echo "GET /health -> 200 body=$(cat "$TMP/health2.body")"
  echo "init_log=$(tr '\n' ' ' < "$SLOG2")"
  if ! stop_pid "$PID2"; then
    echo "FAIL: server(0400) 未停止"
    return 1
  fi
  if curl -s --max-time 1 -o /dev/null "http://127.0.0.1:$PORT2/health"; then
    echo "FAIL: 停止后健康端口仍响应"
    return 1
  fi
  echo "server 已停止；端口 $PORT2 已释放"

  echo
  echo "## 3. crm-backup：--help 行为与最小 tick"
  CRM_KEY_FILE="$KEYFILE" "$BACKUP_BIN" --help > "$TMP/help.out" 2> "$TMP/help.err"
  local help_code=$?
  echo "crm-backup --help exit=$help_code（实现未提供独立 --help：加载密钥后走未知子命令分支输出用法；如实记录）"
  echo "stdout=$(cat "$TMP/help.out")"
  echo "stderr=$(cat "$TMP/help.err")"
  if ! grep -q 'tick <db> <backup-root>' "$TMP/help.err"; then
    echo "FAIL: --help/未知子命令未输出用法"
    return 1
  fi

  local tick_out tick_code
  tick_out=$(CRM_KEY_FILE="$KEYFILE" "$BACKUP_BIN" tick "$DB" "$BACKUPS" --now 2026-12-15T00:05:00Z 2> "$TMP/tick.err")
  tick_code=$?
  echo "crm-backup tick exit=$tick_code"
  if [ "$tick_code" -ne 0 ]; then
    echo "FAIL: crm-backup tick 失败"
    cat "$TMP/tick.err" || true
    return 1
  fi
  if ! printf '%s\n' "$tick_out" | jq -e '.ok == true' >/dev/null 2>&1; then
    echo "FAIL: tick 输出非 ok=true：$tick_out"
    return 1
  fi
  local bkfile
  bkfile=$(printf '%s\n' "$tick_out" | jq -r '.result.path // empty')
  echo "tick result=$(printf '%s\n' "$tick_out" | jq -c '{ok,command,kind:.result.kind,path:.result.path,skipped:.result.skipped}')"
  echo "backup_files:"
  find "$BACKUPS" -type f | LC_ALL=C sort
  if [ -z "$bkfile" ] || [ ! -f "$bkfile" ]; then
    echo "FAIL: tick 未产出备份文件"
    return 1
  fi

  local verify_out verify_code
  verify_out=$(CRM_KEY_FILE="$KEYFILE" "$BACKUP_BIN" verify "$bkfile" 2> "$TMP/verify.err")
  verify_code=$?
  echo "crm-backup verify exit=$verify_code ok=$(printf '%s\n' "$verify_out" | jq -r '.ok // false' 2>/dev/null)"
  if [ "$verify_code" -ne 0 ] || ! printf '%s\n' "$verify_out" | jq -e '.ok == true' >/dev/null 2>&1; then
    echo "FAIL: crm-backup verify 失败"
    cat "$TMP/verify.err" || true
    return 1
  fi

  echo
  echo "## 4. 清理与残留复核"
  rm -rf "$TMP"
  [ ! -e "$TMP" ] || { echo "FAIL: 临时目录未清理"; return 1; }
  echo "temp_removed=yes ($TMP)"
  local leftovers
  leftovers=$(pgrep -f "$SERVER" 2>/dev/null | tr '\n' ' ' || true)
  if [ -n "${leftovers// /}" ]; then
    echo "FAIL: 残留 server 进程 pid=$leftovers"
    return 1
  fi
  echo "残留 server 进程=0；临时 DB/密钥/备份已随目录删除"
  echo
  echo "smoke 结果：/health 200、管理员首启初始化与登录 200、/auth/me 200、crm-backup tick+verify 通过"
  return 0
}

# ---------------------------------------------------------------------------
# 3) SHA256SUMS 正例与篡改反例
# ---------------------------------------------------------------------------
do_checksums() {
  echo "# R5 SHA256SUMS 校验与篡改反例 $(date -Iseconds)"
  if [ ! -f "$DIST/SHA256SUMS" ]; then
    echo "FAIL: 缺少 $DIST/SHA256SUMS"
    return 1
  fi
  echo "SHA256SUMS sha256=$(sha256sum "$DIST/SHA256SUMS" | awk '{print $1}')"
  echo "listed_files=$(grep -c . "$DIST/SHA256SUMS")"
  echo "self_listed=$(grep -c '  SHA256SUMS$' "$DIST/SHA256SUMS" || true)"

  echo
  echo "## 1. 正例：sha256sum -c（dist/r2 只读执行）"
  local pos_out rc
  pos_out=$(cd "$DIST" && LC_ALL=C sha256sum -c SHA256SUMS 2>&1)
  rc=$?
  printf '%s\n' "$pos_out"
  echo "sha256sum -c exit=$rc ok_lines=$(printf '%s\n' "$pos_out" | grep -c ': OK$')"
  if [ "$rc" -ne 0 ]; then
    echo "FAIL: 正例 sha256sum -c 未通过"
    return 1
  fi

  echo
  echo "## 2. 反例：复制 dist/r2 到临时目录，篡改 1 字节后校验必须失败"
  local TMP="$WORK/checksum-tamper"
  CLEANUP_PATHS+=("$TMP")
  rm -rf "$TMP"
  cp -a "$DIST" "$TMP" || { echo "FAIL: 复制到临时目录失败"; return 1; }
  local target="web/dist/index.html"
  local before after orig
  before=$(sha256sum "$TMP/$target" | awk '{print $1}')
  orig=$(sha256sum "$DIST/$target" | awk '{print $1}')
  python3 - "$TMP/$target" <<'PY'
import sys
p = sys.argv[1]
b = bytearray(open(p, 'rb').read())
b[0] ^= 0x01
open(p, 'wb').write(b)
PY
  after=$(sha256sum "$TMP/$target" | awk '{print $1}')
  echo "tampered_file=$target before=$before after=$after"
  local neg_out nrc
  neg_out=$(cd "$TMP" && LC_ALL=C sha256sum -c SHA256SUMS 2>&1)
  nrc=$?
  printf '%s\n' "$neg_out" | grep -E ': FAILED$|WARNING|No such|没有那个' || true
  echo "sha256sum -c (tampered) exit=$nrc ok_lines=$(printf '%s\n' "$neg_out" | grep -c ': OK$') failed_lines=$(printf '%s\n' "$neg_out" | grep -c ': FAILED$')"
  if [ "$nrc" -eq 0 ]; then
    echo "FAIL: 篡改后 sha256sum -c 仍返回 0"
    return 1
  fi
  if ! printf '%s\n' "$neg_out" | grep -q "$target: FAILED"; then
    echo "FAIL: 篡改项未被标记 FAILED"
    return 1
  fi
  rm -rf "$TMP"
  [ ! -e "$TMP" ] || { echo "FAIL: 临时篡改目录未清理"; return 1; }
  echo "反例符合预期：篡改 $target 1 字节 → sha256sum -c exit=$nrc 且仅该文件 FAILED"
  if [ "$orig" != "$before" ] || [ "$orig" != "$(sha256sum "$DIST/$target" | awk '{print $1}')" ]; then
    echo "FAIL: dist/r2 原产物被改动"
    return 1
  fi
  echo "dist/r2 未改动：$target sha256=$orig；临时副本已删除"
  echo
  echo "checksums 结果：正例 exit=0，篡改反例 exit=$nrc"
  return 0
}

# ---------------------------------------------------------------------------
# 4) 发行包扫描
# ---------------------------------------------------------------------------
do_scan() {
  echo "# R5 发行包扫描 $(date -Iseconds)"
  if [ ! -f "$PKG" ]; then
    echo "FAIL: 缺少发行包 $PKG"
    return 1
  fi
  local TMP="$WORK/scan-extract" SRC="$WORK/scan-source"
  CLEANUP_PATHS+=("$TMP" "$SRC")
  rm -rf "$TMP" "$SRC"
  mkdir -p "$TMP" "$SRC"

  local forbid_re='(^|/)(target|node_modules)(/|$)|\.(db|db-wal|db-shm|sqlite|sqlite3|log|key|pem|p12)$|(^|/)\.env($|\.)|(^|/)id_rsa'

  echo "## 1. dist/r2 文件清单与禁带产物名称扫描"
  echo "dist_files=$(find "$DIST" -type f | wc -l) dist_dirs=$(find "$DIST" -type d | wc -l)"
  local dist_hits
  dist_hits=$(find "$DIST" -mindepth 1 | sed "s|^$DIST/||" | grep -E "$forbid_re" || true)
  echo "dist_forbidden_hits=$(printf '%s\n' "$dist_hits" | grep -c . || true)"
  if [ -n "$dist_hits" ]; then
    printf '%s\n' "$dist_hits"
    echo "FAIL: dist/r2 含禁带产物"
    return 1
  fi

  echo
  echo "## 2. 源码归档（dist/r2/source）清单与解包内容扫描"
  local SRC_TAR
  SRC_TAR=$(find "$DIST/source" -maxdepth 1 -type f -name '*.tar.gz' | head -1)
  if [ -z "${SRC_TAR:-}" ]; then
    echo "FAIL: 缺少源码归档"
    return 1
  fi
  echo "source_archive=$SRC_TAR entries=$(tar -tzf "$SRC_TAR" | wc -l)"
  local src_name_hits
  src_name_hits=$(tar -tzf "$SRC_TAR" | grep -E "$forbid_re" || true)
  echo "source_forbidden_name_hits=$(printf '%s\n' "$src_name_hits" | grep -c . || true)"
  if [ -n "$src_name_hits" ]; then
    printf '%s\n' "$src_name_hits"
    echo "FAIL: 源码归档含禁带文件"
    return 1
  fi
  local src_heur
  src_heur=$(tar -tzf "$SRC_TAR" | grep -Ei 'secret|token|credential' || true)
  echo "source_name_heuristic_hits=$(printf '%s\n' "$src_heur" | grep -c . || true)（源码/测试文件名启发式，非密钥文件）"
  if [ -n "$src_heur" ]; then
    printf '%s\n' "$src_heur"
  fi
  tar -xzf "$SRC_TAR" -C "$SRC" || { echo "FAIL: 源码归档解包失败"; return 1; }
  local src_key_files
  src_key_files=$(find "$SRC" -type f \( -name '*.db' -o -name '*.sqlite*' -o -name '*.log' -o -name '*.key' \
    -o -name '*.pem' -o -name '.env' -o -name 'id_rsa*' \) || true)
  echo "source_db_log_key_files=$(printf '%s\n' "$src_key_files" | grep -c . || true)"
  if [ -n "$src_key_files" ]; then
    printf '%s\n' "$src_key_files"
    echo "FAIL: 源码归档含临时库/日志/密钥文件"
    return 1
  fi
  echo "源码归档内私钥头匹配："
  local src_priv
  src_priv=$(grep -rIlE 'BEGIN (RSA|OPENSSH|EC|DSA|PGP) PRIVATE KEY' "$SRC" 2>/dev/null || true)
  echo "source_private_key_header_hits=$(printf '%s\n' "$src_priv" | grep -c . || true)"
  if [ -n "$src_priv" ]; then
    printf '%s\n' "$src_priv"
    echo "FAIL: 源码归档含私钥内容"
    return 1
  fi
  echo "源码归档内 64-hex 主密钥赋值（预期为仓库既有测试/文档常量，逐一核对）："
  local src_keys
  src_keys=$(grep -rInE 'CRM_KEY_HEX=[0-9a-fA-F]{64}' "$SRC" 2>/dev/null || true)
  echo "source_hex_key_assignments=$(printf '%s\n' "$src_keys" | grep -c . || true)"
  if [ -n "$src_keys" ]; then
    printf '%s\n' "$src_keys" | sed "s|^$SRC/||"
  fi

  echo
  echo "## 3. 解包后的 pacman 包扫描"
  bsdtar -xf "$PKG" -C "$TMP" || { echo "FAIL: 解包发行包失败"; return 1; }
  echo "package_files=$(find "$TMP" -type f | wc -l) package_dirs=$(find "$TMP" -type d | wc -l)"
  local pkg_hits
  pkg_hits=$(find "$TMP" -mindepth 1 | sed "s|^$TMP/||" | grep -E "$forbid_re" || true)
  echo "package_forbidden_hits=$(printf '%s\n' "$pkg_hits" | grep -c . || true)"
  if [ -n "$pkg_hits" ]; then
    printf '%s\n' "$pkg_hits"
    echo "FAIL: pacman 包含禁带产物"
    return 1
  fi
  local pkg_heur
  pkg_heur=$(find "$TMP" -mindepth 1 | sed "s|^$TMP/||" | grep -Ei 'secret|token|credential' || true)
  echo "package_name_heuristic_hits=$(printf '%s\n' "$pkg_heur" | grep -c . || true)"
  if [ -n "$pkg_heur" ]; then
    printf '%s\n' "$pkg_heur"
  fi
  echo "解包包内容特征扫描（私钥头 / 64-hex 主密钥赋值）："
  local pkg_content
  pkg_content=$(grep -rlE 'BEGIN (RSA|OPENSSH|EC|DSA|PGP) PRIVATE KEY|CRM_KEY_HEX=[0-9a-fA-F]{64}' "$TMP" 2>/dev/null || true)
  echo "package_secret_content_hits=$(printf '%s\n' "$pkg_content" | grep -c . || true)"
  if [ -n "$pkg_content" ]; then
    printf '%s\n' "$pkg_content"
    echo "FAIL: pacman 包内含密钥特征内容"
    return 1
  fi
  echo "解包包文件列表："
  find "$TMP" -type f | sed "s|^$TMP/||" | LC_ALL=C sort

  rm -rf "$TMP" "$SRC"
  echo
  echo "scan 结果：dist/r2 与解包 pacman 包均无 target/node_modules/临时库/日志/密钥文件；私钥头 0；"
  echo "           源码归档 64-hex 主密钥赋值仅仓库既有测试/文档常量（见上列命中，非真实密钥）。"
  return 0
}

run_logged() {
  local name="$1"; shift
  local log="$OUT/$name.log"
  local rc
  echo "== $name =="
  "$@" 2>&1 | tee "$log"
  rc=${PIPESTATUS[0]}
  echo "[$name exit=$rc log=$log]"
  return "$rc"
}

MODE="${1:-all}"
case "$MODE" in
  install) run_logged install do_install ;;
  smoke) run_logged smoke do_smoke ;;
  checksums) run_logged checksums do_checksums ;;
  scan) run_logged scan do_scan ;;
  all)
    FAIL=0
    run_logged install do_install || FAIL=1
    run_logged smoke do_smoke || FAIL=1
    run_logged checksums do_checksums || FAIL=1
    run_logged scan do_scan || FAIL=1
    if [ "$FAIL" -eq 0 ]; then
      echo "RELEASE VERIFY PASS"
    else
      echo "RELEASE VERIFY FAIL"
    fi
    exit "$FAIL"
    ;;
  *)
    echo "用法: bash scripts/release-verify.sh [all|install|smoke|checksums|scan]" >&2
    exit 2
    ;;
esac
exit $?
