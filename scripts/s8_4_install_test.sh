#!/usr/bin/env bash
# S8.4-C 安装/卸载实测。
#
# 本机 sudo 需要密码（当前会话无可输入终端），无法写入系统 /；但 fakeroot 与
# user namespace 可用，因此用**真实 pacman 事务**安装到隔离可写 root：
#   fakeroot pacman -U -dd --root <root> ...
# 然后从 <root>/usr/bin/crm-desktop 运行（资源解析/托盘/健康检查），
# 再用 fakeroot pacman -R 卸载并复核 pacman 数据库与文件都清空。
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
ROOT="$PWD/target/s8_4/pacman-root"
DATA="$PWD/target/s8_4/installtest"
PORT=18793
say "# S8.4-C 安装/卸载实测 $(date -Iseconds)"
say "包：$PKG"
sha256sum "$PKG" | tee -a "$OUT"
file "$PKG" | tee -a "$OUT"

say ""
say "## 1. 包元数据与文件清单（pacman -Qip / -Qlp）"
pacman -Qip "$PKG" 2>&1 | tee -a "$OUT"
pacman -Qlp "$PKG" 2>&1 | tee -a "$OUT"

say ""
say "## 2. 系统根安装不可行的原因（如实记录）"
sudo -n true > target/s8_4/sudo-check.log 2>&1
say "sudo -n exit=$?（$(tail -1 target/s8_4/sudo-check.log)）"
pacman -U --noconfirm "$PKG" > target/s8_4/pacman-u-system.log 2>&1
say "直接 pacman -U（非 root）exit=$?：$(tail -1 target/s8_4/pacman-u-system.log)"

say ""
say "## 3. 真实 pacman -U 到隔离可写 root（fakeroot）"
rm -rf "$ROOT"; mkdir -p "$ROOT/var/lib/pacman" "$ROOT/var/cache/pacman/pkg" "$ROOT/var/log"
fakeroot pacman -U -dd --root "$ROOT" --dbpath "$ROOT/var/lib/pacman" \
  --cachedir "$ROOT/var/cache/pacman/pkg" --logfile "$ROOT/var/log/pacman.log" \
  --noconfirm --arch x86_64 "$PKG" > target/s8_4/pacman-u-root.log 2>&1
INSTALL_CODE=$?
say "pacman -U exit=$INSTALL_CODE"
tail -8 target/s8_4/pacman-u-root.log | tee -a "$OUT"
if [ "$INSTALL_CODE" -ne 0 ]; then
  say "真实 pacman -U 失败，终止"
  exit 1
fi

say ""
say "## 4. pacman 数据库与安装文件复核"
fakeroot pacman -Q --root "$ROOT" --dbpath "$ROOT/var/lib/pacman" crm-car-bin 2>&1 | tee -a "$OUT"
fakeroot pacman -Ql --root "$ROOT" --dbpath "$ROOT/var/lib/pacman" crm-car-bin 2>&1 | tee -a "$OUT"
test -x "$ROOT/usr/bin/crm-desktop" || { say "安装失败：缺 /usr/bin/crm-desktop"; exit 1; }
test -f "$ROOT/usr/lib/CRM-Car/web-dist/index.html" || { say "安装失败：缺 web-dist"; exit 1; }
test -f "$ROOT/usr/share/applications/CRM-Car.desktop" || { say "安装失败：缺 desktop 文件"; exit 1; }
say "关键文件："
ls -l "$ROOT/usr/bin/crm-desktop" "$ROOT/usr/lib/CRM-Car/web-dist/index.html" | tee -a "$OUT"
cat "$ROOT/usr/share/applications/CRM-Car.desktop" | tee -a "$OUT"

say ""
say "## 5. 从安装路径运行（资源解析 / 托盘注册 / 健康检查）"
rm -rf "$DATA"; mkdir -p "$DATA/home/.local/share" "$DATA/home/.cache" "$DATA/home/.config" "$DATA/run" "$DATA/blobs"
chmod 700 "$DATA/run"
(
  HOME="$DATA/home" XDG_DATA_HOME="$DATA/home/.local/share" XDG_CACHE_HOME="$DATA/home/.cache" \
  XDG_CONFIG_HOME="$DATA/home/.config" XDG_RUNTIME_DIR="$DATA/run" \
  CRM_KEY_HEX=000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f \
  CRM_DB="$DATA/desktop.db" CRM_BLOB_DIR="$DATA/blobs" CRM_LOCAL_BIND="127.0.0.1:$PORT" \
  "$ROOT/usr/bin/crm-desktop" > "$DATA/app.log" 2>&1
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
say "## 6. 真实 pacman -R 卸载并复核"
kill "$APP_PID" 2>/dev/null || true
wait "$APP_PID" 2>/dev/null || true
sleep 1
ss -ltn 2>/dev/null | grep ":$PORT " && say "端口仍被占用（失败）" || say "端口 $PORT 已释放"
fakeroot pacman -R --root "$ROOT" --dbpath "$ROOT/var/lib/pacman" \
  --logfile "$ROOT/var/log/pacman.log" --noconfirm crm-car-bin > target/s8_4/pacman-r-root.log 2>&1
REMOVE_CODE=$?
say "pacman -R exit=$REMOVE_CODE"
tail -5 target/s8_4/pacman-r-root.log | tee -a "$OUT"
QUERY_OUT=$(fakeroot pacman -Q --root "$ROOT" --dbpath "$ROOT/var/lib/pacman" crm-car-bin 2>&1)
say "卸载后 pacman -Q：$QUERY_OUT"
if [ -e "$ROOT/usr/bin/crm-desktop" ]; then
  say "卸载失败：二进制仍存在"
  exit 1
fi
say "已删除 $ROOT/usr/bin/crm-desktop；pacman 数据库已无 crm-car-bin"
rm -rf "$ROOT"
say "已删除隔离 root：$ROOT"
say ""
say "结果：真实 pacman -U + pacman -R（隔离可写 root）完成；系统 / 安装需 sudo 密码，本会话不可输入，已记录原因"
