# CRM-Car 0.2.0 安装指南（INSTALL）

> 适用版本：`0.2.0`；平台范围：Arch Linux x86_64 桌面（pacman）+ 自托管同步服务端 + 同源 Web +
> Windows x64 在线客户端 + Android 在线客户端。
> 本文面向首次安装、不读源码的部署者；部署运维细节、备份与容灾见 [`DEPLOY.md`](./DEPLOY.md)，
> 升级与回滚见 [`UPGRADE.md`](./UPGRADE.md)、[`ROLLBACK.md`](./ROLLBACK.md)，未测边界见
> [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md)。
>
> 最终发行包位于仓库内 git 忽略的 `dist/crm-car-v0.2.0/`（由干净树构建的 `dist/r2/` 经
> `bash scripts/release/assemble-release.sh` 组装并自校验；布局见 `release/design/RELEASE-LAYOUT.md`）。
> 本文命令以仓库根为起点；若在解包后的发行包内执行，把命令中的 `dist/crm-car-v0.2.0/` 前缀去掉即为包内
> 相对路径。仓库路径 `scripts/systemd/`、`scripts/proxy/`、`migrations/` 在包内分别对应 `server` 目录下的
> `systemd`、`proxy`、`migrations` 子目录（迁移 SQL 仅为核对副本）。

## 1. 交付物与校验

最终发行包交付物（`dist/crm-car-v0.2.0/`）：

| 产物 | 仓库内路径 | 用途 |
|---|---|---|
| 桌面 pacman 包 | `dist/crm-car-v0.2.0/arch/x86_64/crm-car-bin-0.2.0-1-x86_64.pkg.tar.zst` | `crm-desktop` 与静态 `web-dist` 资源 |
| 同步服务端 | `dist/crm-car-v0.2.0/server/x86_64/crm-server` | HTTP API、认证、同步、附件 |
| 备份/恢复 CLI | `dist/crm-car-v0.2.0/server/x86_64/crm-backup` | 备份、校验、恢复、增量备份 |
| 容灾 CLI | `dist/crm-car-v0.2.0/server/x86_64/crm-dr` | 异地加密快照、恢复、演练 |
| Web 静态资源 | `dist/crm-car-v0.2.0/web/dist/index.html` | 同源 Web（`assets/` 同目录） |
| 源码归档 | `dist/crm-car-v0.2.0/source/crm-car-0.2.0-src.tar.gz` | 源码快照（git archive） |
| Windows 安装包 | `dist/crm-car-v0.2.0/windows/x86_64/CRM-Car_0.2.0_x64-setup.exe` | Windows x64 在线客户端（NSIS） |
| Android APK | `dist/crm-car-v0.2.0/android/CRM-Car_0.2.0_universal.apk` | Android 在线客户端（arm64-v8a + x86_64） |
| 校验清单 | `dist/crm-car-v0.2.0/SHA256SUMS` | 覆盖除自身外的全部文件（用法见 `MANIFEST.md`） |

校验（应输出全部 `OK`；文件数以 `MANIFEST.md` 为准）：

```bash
cd dist/crm-car-v0.2.0
sha256sum -c SHA256SUMS
```

如需从源码重新构建并组装（需要 Rust、Node.js/pnpm、makepkg/fakeroot、Tauri CLI 2.13.1、
cargo-xwin + NSIS、Android SDK/NDK + Java + npm，以及网络或缓存）：

```bash
bash scripts/release.sh
bash scripts/release/assemble-release.sh
```

`scripts/release.sh` 默认要求干净工作树，构建产物写入 `dist/r2/`；`scripts/release/assemble-release.sh`
校验暂存产物基于当前 HEAD、工作树干净后组装 `dist/crm-car-v0.2.0/` 并做 `SHA256SUMS`/`MANIFEST` 自校验与
禁带项扫描；`--verify <目录>` 可对发行包只读复检，`--dry-run` 只检查输入。`RELEASE_ALLOW_DIRTY=1` 仅用于
受控测试并会记入 `BUILD-INFO`/`MANIFEST.md`（详见 `release/design/RELEASE-LAYOUT.md` §6）。

## 2. 桌面端（Arch Linux x86_64）

### 2.1 安装 pacman 包

```bash
sudo pacman -U dist/crm-car-v0.2.0/arch/x86_64/crm-car-bin-0.2.0-1-x86_64.pkg.tar.zst
```

- 包名 `crm-car-bin`，声明依赖 `libsecret`、`libayatana-appindicator`、`webkit2gtk-4.1`、`gtk3`
  （由 pacman 解析安装）。
- 安装后位置：可执行文件 `/usr/bin/crm-desktop`；Web 资源 `/usr/lib/CRM-Car/web-dist/`；
  桌面入口 `/usr/share/applications/CRM-Car.desktop`。
- 系统根 `/` 上的真实 `pacman -U` 未在交付环境执行（sudo 需密码，见已知限制第 12 条）；
  隔离 root 的真实 pacman 安装/运行/卸载已在 R5 验证（见 `release/evidence/r5/SUMMARY.md`）。

### 2.2 启动前准备

1. 先按本文第 3 节部署并启动 `crm-server`；桌面首次登录必须联网访问服务端。
2. 在服务端创建/改好管理员口令（第 3.5 节），并确认能从桌面机器访问服务端基地址：
   - 经同源反向代理：`https://<域名>/api`（代理会剥离 `/api` 前缀，见第 4 节与 `DEPLOY.md`）；
   - 仅受控内网直连：`http://127.0.0.1:8787` 或内网地址（后端默认只绑定回环，不要直接暴露公网）。
3. 准备桌面本地管理员口令的环境变量 `CRM_ADMIN_PASSWORD`（≥12 字符强随机口令，只用于首次启动；
   未设置时本地内嵌服务会回退到代码内置开发默认口令，生产/日常使用前必须显式设置并改密）。

### 2.3 首次启动与首次登录

- 从应用菜单启动 CRM-Car，或在图形会话中运行 `crm-desktop`。
- 首次启动没有本地 profile，会弹出「首次登录 CRM-Car」对话框，依次填写：
  1. **服务器地址**：如 `https://<域名>/api` 或受控内网中的服务端基地址；
  2. **登录名**：服务端账号（首次为空库时是 `admin`）；
  3. **服务器密码**：服务端账号口令（首登可能要求强制改密，按服务端/界面提示完成）；
  4. **本地解锁密码**（≥8 位）：用于之后离线/本地解锁该 profile，独立于服务器密码。
- 首次登录会在 `$XDG_DATA_HOME/crm-car/profiles/<ulid>`（默认 `~/.local/share/crm-car/profiles/<ulid>`）
  下建立该用户的独立 profile：`profile.json`（0600，含 `server_url`/`login`/`device_id` 等）、
  `crm.db`（SQLCipher 加密库）、可选的 `master.key`（0600）；目录权限 0700。
- 首次登录成功后会注册设备、拉取身份并打开本地内嵌服务（默认 `127.0.0.1:18787`，可用
  `CRM_LOCAL_BIND` 修改），窗口加载 `http://127.0.0.1:18787/`。本地内嵌服务使用本地 SQLCipher 库，
  本地管理员初始口令来自启动环境的 `CRM_ADMIN_PASSWORD`；首次进入界面时按提示登录并完成强制改密。
- 无图形环境/自动化时可用环境变量提供首次登录输入（不要把口令留在 shell 历史/日志）：
  `CRM_FIRST_LOGIN_SERVER`、`CRM_FIRST_LOGIN_LOGIN`、`CRM_FIRST_LOGIN_PASSWORD`、
  `CRM_FIRST_LOGIN_UNLOCK`；后续解锁可用 `CRM_PROFILE_UNLOCK`（每次启动都需要）。

### 2.4 后续启动、解锁与同步

- 再次启动时使用「本地解锁密码」解锁已有 profile；没有网络时以**只读**模式打开本地库
  （连接级 `query_only`），直到能联网刷新。同一进程只允许一个活动 profile；切换账号需先退出应用。
  第二实例会因进程锁以退出码 3 结束（`E_PROFILE_LOCKED`）。
- **同步服务器地址**：首次登录填写的地址保存在 `profile.json` 的 `server_url`，用于解锁时刷新会话；
  后台同步循环读取 `CRM_SYNC_SERVER` + `CRM_SYNC_TOKEN`（设备 token），或本地加密库 `sync_state`
  中已保存的远端配置；间隔由 `CRM_SYNC_INTERVAL_SECS` 控制（默认 30 秒，0 关闭）。
  设备 token 由服务端设备注册返回（64 字符），首次登录已存入 Secret Service/回退文件；
  如需在启动环境中显式配置后台同步，设置上述两个变量，不要写入命令行历史或日志。
  托盘「立即同步」与本地 `POST /sync/run` 可手动触发一次同步。
- 同步协议与字段级合并语义见 `docs/S8.4-B-同步协议映射.md`。

### 2.5 桌面密钥与恢复材料

- 加密密钥优先保存在 Secret Service（libsecret，service `crm-car`，account `profile:<ulid>`，
  经 PAM 解锁的 login collection）；不可用时回退到 `profiles/<ulid>/master.key`（0600）。
  设备 token/refresh token 同样优先 Secret Service，回退到数据根下 `secrets/` 文件（0600）。
  可用 `CRM_DISABLE_SECRET_SERVICE=1` 强制走 0600 文件回退（受限环境）。
- 显式密钥来源（按优先级）：`CRM_KEY_HEX`（仅开发/测试）→ `CRM_KEY_FILE`（0600/0400）→
  `$CREDENTIALS_DIRECTORY/crm_key`（systemd 凭据）；会覆盖 Secret Service 路径。
- 换机/重装材料：保留数据目录下的 `recovery.json`（0600）与一次性显示的恢复码；
  用 `CRM_RECOVERY_CODE`（或把恢复码写入 0600 文件后设 `CRM_RECOVERY_FILE`）解锁原库。
  恢复码/恢复文件丢失或两者与密钥同时丢失时无法解密原库。恢复码展示路径当前未做回归测试
  （见已知限制第 11 条）；profile 启动路径以 Secret Service/`master.key` 为主。
- 旧版（pre-S9）单用户库：把 `CRM_DB` 指向旧库首次启动会触发一次 `LegacyMigrate` 迁入 `admin`
  profile；迁移前先备份旧库与主密钥（`DEPLOY.md` §3.1/§4 的密钥保管同样适用）。
- 不要手工修改 `profiles/<ulid>/` 下的 `profile.json`、`master.key`、`crm.db`；备份时在应用退出后
  整体复制 profile 目录，并保持 0600/0700 权限与属主。

### 2.6 桌面未测边界

GTK 解锁/首登对话框、第二实例的界面交互、`LegacyMigrate` 后的恢复码展示未做真实显示环境自动化
（已知限制第 6、11 条）；系统根 `/` 的真实 `pacman -U` 未执行（第 12 条）。其余边界见
[`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md)。

## 3. 服务端安装（crm-server）

以下命令需要 root（`sudo`）；服务以非 root 系统用户 `crm` 运行。也可直接参考
[`DEPLOY.md`](./DEPLOY.md) §2–§8；本节给出首次安装的最小可执行路径。

### 3.1 用户、目录与二进制

```bash
sudo useradd --system --home-dir /var/lib/crm --shell /usr/bin/nologin crm
sudo install -d -m 0750 -o root -g crm /etc/crm
sudo install -d -m 0750 -o crm -g crm /var/lib/crm /var/lib/crm/blobs /var/lib/crm/backups
sudo install -m 0755 -o root -g root dist/crm-car-v0.2.0/server/x86_64/crm-server /usr/local/bin/crm-server
sudo install -m 0755 -o root -g root dist/crm-car-v0.2.0/server/x86_64/crm-backup /usr/local/bin/crm-backup
sudo install -m 0755 -o root -g root dist/crm-car-v0.2.0/server/x86_64/crm-dr /usr/local/bin/crm-dr
```

`crm-server` 的 systemd 单元设置 `ProtectSystem=strict`、`ProtectHome=true`、
`ReadWritePaths=/var/lib/crm`。如果把 `CRM_DB`、`CRM_BLOB_DIR` 或 DR 运行目录改到 `/var/lib/crm`
之外，必须同步修改单元与 `scripts/systemd/crm-backup.service` 中的库路径，否则写入会被拒绝。

### 3.2 主密钥

主密钥是 32 字节（64 个 hex 字符）。避免明文进入 shell 历史：

```bash
umask 077
openssl rand -hex 32 | sudo install -m 0400 -o crm -g crm /dev/stdin /etc/crm/crm.key
```

- 不要覆盖已有 `/etc/crm/crm.key`；丢失主密钥后现有库与备份无法解密。
- 离线另存一份主密钥副本，与数据库备份分开保管，不放入仓库、日志或工单。
- 服务通过 systemd `LoadCredential=crm_key:/etc/crm/crm.key` 读取；手工以 `CRM_KEY_FILE` 运行时，
  文件权限必须是 0600 或 0400（0644 会被拒绝，服务退出码 2 且不建库）。

### 3.3 环境文件

```bash
sudo install -m 600 -o root -g root dist/crm-car-v0.2.0/server/systemd/crm-server.env.example /etc/crm/crm-server.env
sudoedit /etc/crm/crm-server.env
```

模板变量（与 `server/src/main.rs`、`server/src/bootstrap.rs`、`server/src/state.rs` 一致）：

| 变量 | 必填 | 值/说明 |
|---|---|---|
| `CRM_DB` | 是（生产） | 主库路径 `/var/lib/crm/crm.db`；代码默认 `data/crm-server.db`（相对当前目录，不用于生产） |
| `CRM_BIND` | 是（生产） | 监听地址 `127.0.0.1:8787`；代码默认同为 `127.0.0.1:8787` |
| `CRM_BLOB_DIR` | 否 | 附件根目录 `/var/lib/crm/blobs`；未设置时回退到库文件同目录 `blobs/` |
| `CRM_KEY_FILE` | 否 | 显式密钥文件路径；生产保持注释，使用 systemd 凭据；优先级高于凭据 |
| `CRM_ADMIN_PASSWORD` | 仅首次空库启动 | 管理员初始口令（≥12 字符强随机）；未设置时代码回退开发默认口令，生产必须显式设置；改密后删除该行并重启 |

不要写入 `CRM_KEY_HEX`（仅开发/测试）；不要写 `CRM_ADMIN_PASSWORD=` 空值（空字符串会被当作口令）。

### 3.4 安装并启动 systemd 单元

```bash
sudo install -m 644 dist/crm-car-v0.2.0/server/systemd/crm-server.service /etc/systemd/system/crm-server.service
sudo systemctl daemon-reload
sudo systemctl enable --now crm-server
systemctl status crm-server --no-pager
journalctl -u crm-server -n 50 --no-pager
```

首次空库启动时 `journalctl` 应出现 `初始化：<admin_id>`；已有用户时出现 `初始化：exists`。
启动失败（缺密钥、密钥权限过宽、库打开/迁移失败等）会以退出码 2 输出 `启动失败：<原因>`，
并按 `Restart=on-failure`、`RestartSec=5` 重试；先看 journal 再处理。

### 3.5 首次管理员初始化与改密

1. 在 `/etc/crm/crm-server.env` 显式设置 `CRM_ADMIN_PASSWORD` 为强随机口令（≥12 字符），重启服务。
2. 健康检查与登录冒烟（把 `<临时口令>` 替换为实际值）：

```bash
curl -fsS http://127.0.0.1:8787/health
curl -sS -X POST http://127.0.0.1:8787/auth/login \
  -H 'Content-Type: application/json' \
  -d '{"login":"admin","password":"<临时口令>"}'
```

健康响应为 `{"ok":true,"protocol":"sync-v1","service":"crm-server"}`（HTTP 200）。首次登录应返回
`access_token`、`must_change_pwd: true`；用 Web 界面或
`POST /auth/change-password`（Bearer access token，请求体 `old_password`/`new_password`）完成改密。
3. 改密成功后，从 `/etc/crm/crm-server.env` 删除 `CRM_ADMIN_PASSWORD` 行并
   `sudo systemctl restart crm-server`。

若在空库上误用未设置/空口令启动，在尚未写入业务数据时停服务、删除新建的
`/var/lib/crm/crm.db`（含 `-wal`/`-shm`）与 `/var/lib/crm/blobs` 内容，显式设置强口令后重新首启；
若已产生数据，立即登录改密并审计日志，不要保留默认口令。

### 3.6 数据库迁移与健康检查

- 迁移 SQL（`migrations/` 下 `0001_init.sql` … `0006_perf_indexes.sql`，含配套 `.down.sql`）已通过
  `include_str!` 内嵌进 `crm-server` 二进制；启动时 `bootstrap::open_from_env()` 自动执行
  `db.migrate()`，没有独立的在线迁移命令。当前目标 `PRAGMA user_version = 6`（44 张表）。
- 升级前先备份；升级/回滚步骤见 [`UPGRADE.md`](./UPGRADE.md) 与 [`ROLLBACK.md`](./ROLLBACK.md)。
- 健康检查：`curl -fsS http://127.0.0.1:8787/health` 返回 200 固定 JSON（不访问数据库）；
  更深的检查做一次登录/API 调用，或运行 `crm-backup verify` 校验备份。
- 参考 `dist/crm-car-v0.2.0/server/migrations/` 内的迁移 SQL 仅作核对；运行时不读取该目录。

### 3.7 本地备份定时器（建议立即安装）

```bash
sudo install -m 644 dist/crm-car-v0.2.0/server/systemd/crm-backup.service /etc/systemd/system/crm-backup.service
sudo install -m 644 dist/crm-car-v0.2.0/server/systemd/crm-backup.timer /etc/systemd/system/crm-backup.timer
sudo systemctl daemon-reload
sudo systemctl enable --now crm-backup.timer
systemctl list-timers crm-backup.timer --no-pager
```

备份单元以 `crm` 用户运行，`LoadCredential=crm_key:/etc/crm/crm.key`，每 15 分钟执行
`crm-backup incremental-tick /var/lib/crm/crm.db /var/lib/crm/backups --chains-keep 7 --slots-keep 96 --slot-minutes 15`。
库路径在单元中固定为 `/var/lib/crm/crm.db`；修改 `CRM_DB` 时需同步调整单元。RPO 口径、增量/全量语义、
恢复与容灾见 [`DEPLOY.md`](./DEPLOY.md) §6–§7。

## 4. Web 同源部署（反向代理 + HTTPS）

### 4.1 安装静态资源并注入运行期 API base

```bash
sudo dist/crm-car-v0.2.0/server/proxy/install-web.sh dist/crm-car-v0.2.0/web/dist /usr/share/crm-car/web
```

脚本把 `web/dist` 复制到 `/usr/share/crm-car/web`，并把 `dist/crm-car-v0.2.0/server/proxy/runtime-config.js` 安装为
`/usr/share/crm-car/web/crm-runtime-config.js`（内容 `window.__CRM_API_BASE__ = "/api";`），
在已部署 `index.html` 的 module script 前插入同源外部脚本标签（幂等，保留 CSP meta）。
浏览器因此用同源 `/api` 访问 API，不需要 CORS。需要 Python 3（脚本内嵌 Python 片段）。
每次升级 Web 构建后重新执行该脚本；脚本不会清理旧 assets，需要时在停机窗口人工清理。

### 4.2 反向代理（nginx 或 Caddy）

示例配置已提供，按现场替换 `server_name`/证书路径；两者均要求**同源**：
`/` 提供静态资源，`/api/*` 剥离 `/api` 前缀后转发到 `127.0.0.1:8787`，请求体上限 200 MiB。

nginx（示例 `dist/crm-car-v0.2.0/server/proxy/nginx.conf`，包含 80→443 跳转与 443 TLS 两个 `server` 块）：

```bash
sudo cp dist/crm-car-v0.2.0/server/proxy/nginx.conf /etc/nginx/conf.d/crm-car.conf
sudo nginx -t
sudo systemctl reload nginx
```

Caddy（示例 `dist/crm-car-v0.2.0/server/proxy/caddy.Caddyfile`）：

```bash
sudo cp dist/crm-car-v0.2.0/server/proxy/caddy.Caddyfile /etc/caddy/Caddyfile
sudo caddy validate --config /etc/caddy/Caddyfile
sudo systemctl reload caddy
```

要点（与代码/R2 产物一致）：

- `crm-server` **不提供静态资源**，所有路由无 `/api` 前缀；反代的 `/api/` 规则必须剥离前缀
  （nginx `proxy_pass http://127.0.0.1:8787/;` 末尾 `/`；Caddy `handle_path /api/*`）。
- 服务端 CORS 默认允许 Vite 开发源与 Tauri WebView 来源（Windows/Android 在线客户端）；其他来源用
  `CRM_CORS_ORIGINS` 追加。生产 Web 同源访问不需要 CORS，不要在反代添加冲突的
  `Access-Control-Allow-Origin`。
- 非回环访问必须经反代终止 TLS；`crm-server` 只提供明文 HTTP 并绑定 `127.0.0.1:8787`。
- 上传上限：反代 `client_max_body_size 200m` / Caddy `request_body { max_size 200MiB }`；
  后端附件上限 `BLOB_MAX_BYTES = 200 MiB`、分块 `4 MiB`（`core/src/crypto.rs`）。
- 本机没有 nginx/caddy，示例配置的真实语法校验、TLS 握手与真实 systemd 主机运行未测试
  （见 `DEPLOY.md` §9 与已知限制）；上线前在目标主机执行 `nginx -t` / `caddy validate`。

### 4.3 访问与登录

浏览器打开 `https://<域名>/`，用服务端账号登录（首次空库为 `admin` + 第 3.5 节的临时口令），
按提示完成强制改密。Web 端不持久化 access/refresh token（仅内存），刷新页面需重新登录。

## 5. Windows / Android 在线客户端

两个客户端复用 `web/dist` 与自托管 `crm-server`，没有本地数据库；详细架构、CORS、构建与边界见
[`PLATFORM-CLIENTS.md`](./PLATFORM-CLIENTS.md)。

1. 先部署并验证 `crm-server` 可从客户端机器访问（如 `curl -fsS https://<域名>/api/health`）。
2. **Windows**：运行 `CRM-Car_0.2.0_x64-setup.exe` 完成安装，启动后在登录页填写服务器地址
   （如 `https://<域名>/api` 或内网 `http://192.168.1.10:8787`）、账号与密码。安装器未签名；
   系统需安装 WebView2 Runtime。
3. **Android**：安装 `CRM-Car_0.2.0_universal.apk`（arm64-v8a 真机或 x86_64 模拟器），首次启动允许
   “本地网络”权限，然后在登录页填写服务器地址、账号与密码。
4. 如登录失败，检查客户端到服务端的网络、HTTPS 证书以及服务端 CORS 是否包含客户端来源；
   服务端可用逗号分隔的 `CRM_CORS_ORIGINS` 追加允许来源。
5. 两个客户端都不提供离线本地库、Windows DPAPI、后台同步或自动更新；离线能力只在 Linux 桌面端提供。

## 6. 安装后检查清单

```bash
cd dist/crm-car-v0.2.0 && sha256sum -c SHA256SUMS
curl -fsS http://127.0.0.1:8787/health
systemctl is-active crm-server
systemctl is-active crm-backup.timer
systemctl list-timers crm-backup.timer --no-pager
journalctl -u crm-server -n 30 --no-pager
```

- 浏览器能打开 `https://<域名>/` 并完成管理员登录/改密。
- 桌面端在图形会话能启动、完成首次登录并写入本地 profile；`crm-server` 日志无未授权/迁移错误。
- 备份目录 `/var/lib/crm/backups` 出现定时任务产物后，按 [`DEPLOY.md`](./DEPLOY.md) §6 做一次
  `crm-backup` 校验/恢复演练。
- 若任一检查失败，参见 [`DEPLOY.md`](./DEPLOY.md) §8 的故障处理；不要把未通过检查的实例对外暴露。

## 7. 未测与已知限制

安装与部署的未测边界以 [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md)（报告 §10.2 的 17 条）和
[`DEPLOY.md`](./DEPLOY.md) §9 为准；本文件不将未测项写成 PASS。典型边界包括：真实 nginx/Caddy
语法与 TLS、真实 systemd 主机启动、真实 S3/SFTP 容灾往返与 200GB 带宽、Windows 客户端未在真实
Windows 主机运行、Android 仅模拟器验证、deb/rpm/AppImage 不做。

文档与产物一致性校验（可复制执行）：

```bash
python3 scripts/release/check-release-docs.py
bash scripts/release/check-versions.sh
```
