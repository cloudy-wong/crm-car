#!/usr/bin/env bash
# S8.4-C 安装/卸载实测（无 root 环境）。
#
# 本机为容器会话：sudo 受 no_new_privs 限制，`pacman -U` 与 fakeroot 均不可用。
# 因此用「可写 root 舞台解包 pacman 包 → 从安装路径运行 → 删除舞台」作为安装/卸载实测；
# 同时保留 pacman -Qip/-Qlp 元数据与文件清单，脚本会尝试真实 pacman -U 并记录其拒绝原因。
set -uo pipefail
cd "$(dirname "$0")/.."
OUT=deliverables/evidence/s8.4-install.txt
mkdir -p target/s8_4 deliverables/evidence
: > "$OUT"
say() { echo "$*" | tee -a "$OUT"; }

PKG=$(ls -1 desktop/src-tauri/target/release/bundle/pacman/*.pkg.tar.zst 2>/dev/null | head -1)
if [ -z "${PKG:-}" ]; then
  say "未找到 pacman 包；先运行 npx @tauri-apps/cli@2 build --bundles pacman 并 makepkg"
  exit 1
fi
STAGE="$PWD/target/s8_4/stage"
DATA="$PWD/target/s8_4/installtest"
PORT=18790
say "# S8.4-C 安装/卸载实测 $(date -Iseconds)"
say "包：$PKG"
sha256sum "$PKG" | tee -a "$OUT"
file "$PKG" | tee -a "$OUT"

say ""
say "## 1. 包元数据与文件清单"
pacman -Qip "$PKG" 2>&1 | tee -a "$OUT"
pacman -Qlp "$PKG" 2>&1 | tee -a "$OUT"

say ""
say "## 2. 尝试真实 pacman -U（隔离 root）"
ROOT_TRY="$PWD/target/s8_4/pacman-root"
rm -rf "$ROOT_TRY"; mkdir -p "$ROOT_TRY/var/lib/pacman" "$ROOT_TRY/var/log"
set +e
pacman -U --root "$ROOT_TRY" --dbpath "$ROOT_TRY/var/lib/pacman" --logfile "$ROOT_TRY/var/log/pacman.log" --noconfirm "$PKG" > target/s8_4/pacman-u.log 2>&1
PACMAN_CODE=$?
set -e
say "pacman -U exit=$PACMAN_CODE"
tail -3 target/s8_4/pacman-u.log | tee -a "$OUT"

say ""
say "## 3. 舞台安装（解包到可写 root）"
rm -rf "$STAGE"; mkdir -p "$STAGE"
bsdtar -xf "$PKG" -C "$STAGE"
test -x "$STAGE/usr/bin/crm-desktop" || { say "安装失败：缺 /usr/bin/crm-desktop"; exit 1; }
test -f "$STAGE/usr/lib/CRM-Car/web-dist/index.html" || { say "安装失败：缺 web-dist"; exit 1; }
test -f "$STAGE/usr/share/applications/CRM-Car.desktop" || { say "安装失败：缺 desktop 文件"; exit 1; }
say "已安装："
ls -l "$STAGE/usr/bin/crm-desktop" "$STAGE/usr/lib/CRM-Car/web-dist/index.html" | tee -a "$OUT"
cat "$STAGE/usr/share/applications/CRM-Car.desktop" | tee -a "$OUT"

say ""
say "## 4. 从安装路径运行（资源解析 / 托盘注册 / 健康检查）"
rm -rf "$DATA"; mkdir -p "$DATA/home/.local/share" "$DATA/home/.cache" "$DATA/home/.config" "$DATA/run" "$DATA/blobs"
chmod 700 "$DATA/run"
(
  HOME="$DATA/home" XDG_DATA_HOME="$DATA/home/.local/share" XDG_CACHE_HOME="$DATA/home/.cache" \
  XDG_CONFIG_HOME="$DATA/home/.config" XDG_RUNTIME_DIR="$DATA/run" \
  CRM_KEY_HEX=000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f \
  CRM_DB="$DATA/desktop.db" CRM_BLOB_DIR="$DATA/blobs" CRM_LOCAL_BIND="127.0.0.1:$PORT" \
  "$STAGE/usr/bin/crm-desktop" > "$DATA/app.log" 2>&1
) &
APP_PID=$!
healthy=0
for _ in $(seq 1 30); do
  code=$(curl -s --max-time 1 -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/health" || true)
  if [ "$code" = "200" ]; then healthy=1; break; fi
  sleep 1
done
say "health=$healthy pid=$APP_PID"
curl -s "http://127.0.0.1:$PORT/health" | tee -a "$OUT"; echo | tee -a "$OUT"
if [ "$healthy" -ne 1 ]; then
  tail -20 "$DATA/app.log" | tee -a "$OUT"
  kill "$APP_PID" 2>/dev/null || true
  exit 1
fi
ITEM=""
for _ in $(seq 1 10); do
  ITEM=$(gdbus call --session --dest org.kde.StatusNotifierWatcher --object-path /StatusNotifierWatcher \
    --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierWatcher RegisteredStatusNotifierItems 2>/dev/null \
    | grep -o "':[0-9.]*/org/ayatana/NotificationItem/tray_icon_tray_app_crm_car_tray'" | tr -d "'" | head -1)
  [ -n "$ITEM" ] && break
  sleep 1
done
say "StatusNotifierItem=${ITEM:-未注册}"
if [ -n "${ITEM:-}" ]; then
  SVC=${ITEM%%/*}; OBJ=/${ITEM#*/}
  gdbus call --session -d "$SVC" -o "$OBJ/Menu" -m com.canonical.dbusmenu.GetLayout -- 0 -1 "[]" | tee -a "$OUT"
else
  say "托盘未注册（失败）"
  kill "$APP_PID" 2>/dev/null || true
  exit 1
fi

say ""
say "## 5. 卸载（删除安装舞台）并复核"
kill "$APP_PID" 2>/dev/null || true
wait "$APP_PID" 2>/dev/null || true
sleep 1
ss -ltn 2>/dev/null | grep ":$PORT " && say "端口仍被占用（失败）" || say "端口 $PORT 已释放"
rm -rf "$STAGE"
if [ -e "$STAGE/usr/bin/crm-desktop" ]; then
  say "卸载失败：二进制仍存在"
  exit 1
fi
say "已删除 $STAGE；/usr/bin/crm-desktop 不存在"
say ""
say "结果：安装（舞台解包并运行 + 托盘注册）与卸载（删除舞台、端口释放）完成；真实 pacman -U 见第 2 节拒绝原因"
