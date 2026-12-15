#!/usr/bin/env bash
# 安装同源 Web 静态站点并注入运行期 API base（不修改 web/ 源码，不写内联脚本）。
# 用法：scripts/proxy/install-web.sh <web-dist-dir> <static-root>
# 示例：sudo scripts/proxy/install-web.sh dist/r2/web/dist /usr/share/crm-car/web
set -euo pipefail

if [ "$#" -ne 2 ]; then
  echo "用法：$0 <web-dist-dir> <static-root>" >&2
  exit 2
fi
SRC="$1"
DEST="$2"
HERE="$(cd "$(dirname "$0")" && pwd)"

if [ ! -f "$SRC/index.html" ]; then
  echo "ERROR: 缺少 $SRC/index.html（先构建 web/dist）" >&2
  exit 1
fi
if [ ! -f "$HERE/runtime-config.js" ]; then
  echo "ERROR: 缺少 $HERE/runtime-config.js" >&2
  exit 1
fi
case "$DEST" in
  /*) ;;
  *) echo "ERROR: static-root 必须是绝对路径：$DEST" >&2; exit 1 ;;
esac
if [ "$DEST" = "/" ]; then
  echo "ERROR: static-root 不能是 /" >&2
  exit 1
fi

install -d -m 0755 "$DEST"
# 以 root 运行时不要把仓库属主带进静态根；保留源文件权限/时间。
cp -a --no-preserve=ownership "$SRC/." "$DEST/"
install -m 0644 "$HERE/runtime-config.js" "$DEST/crm-runtime-config.js"

python3 - "$DEST/index.html" <<'PY'
import sys

path = sys.argv[1]
with open(path, encoding="utf-8") as fh:
    html = fh.read()
tag = '<script src="/crm-runtime-config.js"></script>'
if tag in html:
    print("crm-runtime-config.js already injected")
    raise SystemExit(0)
marker = '<script type="module"'
idx = html.find(marker)
if idx < 0:
    raise SystemExit(
        "ERROR: index.html 中未找到 module script，无法注入运行期配置"
    )
html = html[:idx] + tag + "\n    " + html[idx:]
with open(path, "w", encoding="utf-8") as fh:
    fh.write(html)
print("injected crm-runtime-config.js before module script")
PY
