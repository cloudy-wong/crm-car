# CRM-Car 服务端部署与运维（DEPLOY）

> 适用：CRM-Car `0.2.0`，Arch Linux x86_64 自托管同步服务端 + 同源 Web。
> 本文覆盖 R3 范围并经 R4 统稿：部署拓扑、服务端/systemd、密钥与环境、首次管理员、同源 Web 与反向代理、备份、容灾入口、日志与边界。
> 首次安装见 [`INSTALL.md`](./INSTALL.md)，升级见 [`UPGRADE.md`](./UPGRADE.md)，回滚与恢复见 [`ROLLBACK.md`](./ROLLBACK.md)；R3 实测证据见 `release/evidence/r3/SUMMARY.md`。
> 最终发行包位于 git 忽略的 `dist/crm-car-v0.2.0/`（由干净树构建的 `dist/r2/` 经 `scripts/release/assemble-release.sh` 组装）；在包内执行时把命令中的 `dist/crm-car-v0.2.0/` 前缀视为包根，并把 `scripts/systemd/`、`scripts/proxy/`、`migrations/` 分别理解为包内 `server` 目录下的 `systemd`、`proxy`、`migrations` 子目录。

## 1 拓扑与职责

```text
浏览器 ──TLS──▶ 反向代理（nginx / Caddy，同源）
                ├─ /            → /usr/share/crm-car/web（Web 构建静态文件）
                ├─ /crm-runtime-config.js → 同源运行期脚本（__CRM_API_BASE__="/api"）
                └─ /api/*       → 剥离 /api 后转发 ──▶ 127.0.0.1:8787（crm-server）
桌面 crm-desktop（Tauri 内嵌本地库）── HTTPS 同步 ──▶ 反向代理 /api/*（或受控内网直达）

crm-server（systemd，用户 crm）
  ├─ SQLCipher 主库：/var/lib/crm/crm.db（CRM_DB）
  ├─ 附件 blob：/var/lib/crm/blobs（CRM_BLOB_DIR）
  └─ DR 运行时目录（可选）：/var/lib/crm/data（CRM_DR_DATA_DIR）
crm-backup + crm-backup.timer → /var/lib/crm/backups（15 分钟增量；全量回退用 tick）
crm-dr（CLI，按需配置）→ 异地对象存储（S3/MinIO 或 SFTP，仅密文归档）
```

关键事实（与代码一致）：

- `crm-server` **不提供 Web 静态资源**，路由没有 `/api` 前缀（`server/src/http.rs`）；健康检查为 `GET /health`。
- `web/src/api.ts` 的 API base 默认是 `http://127.0.0.1:8787`，运行期读取 `globalThis.__CRM_API_BASE__`；`web/index.html` 的 CSP 为 `script-src 'self'; connect-src 'self' http://127.0.0.1:8787 https://127.0.0.1:8787`。因此生产 Web 必须同源托管，并由同源外部脚本把运行期 base 设为 `/api`（见 §4）。
- 服务端 CORS 默认允许 Vite 开发源与 Tauri WebView 来源（Windows/Android 在线客户端）；其他部署来源通过
  `CRM_CORS_ORIGINS` 显式追加。生产 Web 仍走同源反向代理，不依赖 CORS。
- 后端默认/推荐只监听 `127.0.0.1:8787`，不直接对外暴露；浏览器经同源代理访问，不触发 CORS。

## 2 安装位置、用户与目录

安装前需要 root 权限；服务本身以非 root 用户 `crm` 运行。

| 对象 | 路径 / 值 | 权限 / 属主 | 说明 |
|---|---|---|---|
| 服务端二进制 | `/usr/local/bin/crm-server` | `0755 root:root` | systemd 单元 `ExecStart` |
| 备份/容灾 CLI | `/usr/local/bin/crm-backup`、`/usr/local/bin/crm-dr` | `0755 root:root` | 发行包 `dist/crm-car-v0.2.0/server/x86_64/` |
| 运行用户 | 系统用户/组 `crm` | 无登录 shell | `useradd --system --home-dir /var/lib/crm --shell /usr/bin/nologin crm` |
| 配置与密钥 | `/etc/crm` | `0750 root:crm` | env、主密钥、可选 DR 配置 |
| 环境文件 | `/etc/crm/crm-server.env` | `0600 root:root` | 由 systemd root 读取；含首次启动口令时务必保持 0600 |
| 主密钥 | `/etc/crm/crm.key` | `0400` 或 `0600`，`crm:crm` | 64 位 hex（32 字节）；`LoadCredential=crm_key:/etc/crm/crm.key` |
| 数据目录 | `/var/lib/crm` | `0750 crm:crm` | systemd `StateDirectory=crm`；单元只对该目录开放写权限 |
| 数据库 / 附件 | `/var/lib/crm/crm.db`、`/var/lib/crm/blobs` | `crm:crm` | 需在 `/var/lib/crm` 下；数据库启动时自动迁移（迁移 SQL 内嵌于二进制） |
| 备份目录 | `/var/lib/crm/backups` | `0750 crm:crm` | `crm-backup` 写入；`/var/lib/crm` 已在可写范围内 |
| Web 静态根 | `/usr/share/crm-car/web` | `0755 root:root`（文件 0644） | 由 `scripts/proxy/install-web.sh` 部署 |

> 路径边界：单元设置了 `ProtectSystem=strict`、`ProtectHome=true`、`ReadWritePaths=/var/lib/crm`。如果把 `CRM_DB` 或 `CRM_BLOB_DIR` 改到 `/var/lib/crm` 之外，必须同步修改 unit 的 `StateDirectory`/`ReadWritePaths` 以及 `crm-backup.service` 的库路径参数，否则服务将无法写入或被加固阻止。不要把库、密钥或附件放在 `/root`、`/home` 下。

安装（使用最终发行包 `dist/crm-car-v0.2.0/server/x86_64/`，布局见 `release/design/RELEASE-LAYOUT.md`）：

```bash
sudo useradd --system --home-dir /var/lib/crm --shell /usr/bin/nologin crm
sudo install -d -m 0750 -o root -g crm /etc/crm
sudo install -d -m 0750 -o crm -g crm /var/lib/crm /var/lib/crm/blobs /var/lib/crm/backups
sudo install -m 0755 -o root -g root dist/crm-car-v0.2.0/server/x86_64/crm-server /usr/local/bin/crm-server
sudo install -m 0755 -o root -g root dist/crm-car-v0.2.0/server/x86_64/crm-backup /usr/local/bin/crm-backup
sudo install -m 0755 -o root -g root dist/crm-car-v0.2.0/server/x86_64/crm-dr /usr/local/bin/crm-dr
```

## 3 主密钥、环境文件与 systemd

### 3.1 生成并保管主密钥

主密钥必须是 **32 字节 = 64 个 hex 字符**（`core/src/crypto.rs` `MasterKey::from_hex`）。生成时避免明文进入 shell 历史：

```bash
umask 077
openssl rand -hex 32 | sudo install -m 0400 -o crm -g crm /dev/stdin /etc/crm/crm.key
```

- 不要重新生成 `/etc/crm/crm.key` 覆盖已有库；丢失主密钥后现有库/备份无法解密。
- `crm-server` 与 `crm-backup` 通过 systemd `LoadCredential=crm_key:/etc/crm/crm.key` 读取；`server/src/bootstrap.rs` 的读取优先级为 `CRM_KEY_HEX`（仅开发/测试）→ `CRM_KEY_FILE` → `$CREDENTIALS_DIRECTORY/crm_key`。
- 如手工以 `CRM_KEY_FILE` 方式运行，文件权限必须是 `0600` 或 `0400`（组/其他可读会被拒绝）；直接指定时运行用户需能读取，如 `crm` 用户。
- 至少离线保留一份主密钥副本（例如受控加密介质/密码管理器），与数据库备份分开保管；不放入仓库或日志。

### 3.2 环境文件

`scripts/systemd/crm-server.env.example` 是唯一模板，复制后编辑（不得把真实密钥/口令提交进仓库）：

```bash
sudo install -m 600 -o root -g root dist/crm-car-v0.2.0/server/systemd/crm-server.env.example /etc/crm/crm-server.env
sudoedit /etc/crm/crm-server.env
```

模板中的真实变量（与代码一致）：

| 变量 | 必填 | 说明 |
|---|---|---|
| `CRM_DB` | 是（生产） | 主库路径；模板与生产使用 `/var/lib/crm/crm.db`，代码默认 `data/crm-server.db`（相对当前目录，不用于生产） |
| `CRM_BIND` | 是（生产） | 监听地址，模板/生产 `127.0.0.1:8787`；代码默认 `127.0.0.1:8787` |
| `CRM_BLOB_DIR` | 否 | 附件根；代码回退到库文件同目录 `blobs/`；建议显式 `/var/lib/crm/blobs` |
| `CRM_KEY_FILE` | 否 | 显式密钥文件路径；与 systemd 凭据二选一，优先级高于凭据；生产推荐保持注释，走 `LoadCredential` |
| `CRM_ADMIN_PASSWORD` | 仅首次空库启动 | 管理员初始口令；**未设置时代码回退到开发默认口令（`server/src/main.rs`）**，生产禁止在未设置时首次启动；初始化和改密后删除该行并重启 |

`CRM_KEY_HEX` 只用于开发/测试，生产环境不要写进 `/etc/crm/crm-server.env`。不要在该文件中写 `CRM_ADMIN_PASSWORD=` 空值：空字符串不等于“未设置”，会以空口令初始化管理员。

### 3.3 安装并启动 systemd 单元

`scripts/systemd/crm-server.service` 的关键约定：

- `User=crm`、`Group=crm`；`WorkingDirectory=/var/lib/crm`；
- `EnvironmentFile=/etc/crm/crm-server.env`；
- `LoadCredential=crm_key:/etc/crm/crm.key`（对应 `$CREDENTIALS_DIRECTORY/crm_key`）；
- `ExecStart=/usr/local/bin/crm-server`；`After=network.target`；`Restart=on-failure`、`RestartSec=5`；
- `StateDirectory=crm`（`/var/lib/crm`，0750）；最小加固 `NoNewPrivileges`、`PrivateTmp`、`ProtectSystem=strict`、`ProtectHome`、`ProtectKernelTunables/Modules`、`ProtectControlGroups`、`RestrictSUIDSGID`、`LockPersonality`、`ReadWritePaths=/var/lib/crm`。这些加固不屏蔽 `/etc` 只读访问、凭据目录、SQLite 写入或 blob 写入。

```bash
sudo install -m 644 dist/crm-car-v0.2.0/server/systemd/crm-server.service /etc/systemd/system/crm-server.service
sudo systemctl daemon-reload
sudo systemctl enable --now crm-server
systemctl status crm-server --no-pager
journalctl -u crm-server -n 50 --no-pager
curl -fsS http://127.0.0.1:8787/health
```

健康响应（本机 R3 冒烟实测）：`{"ok":true,"protocol":"sync-v1","service":"crm-server"}`（HTTP 200）。`/health` 只返回固定 JSON，不访问数据库；更深的可用性检查应做一次登录/API 调用，或运行 `crm-backup verify`。

数据库迁移在 `crm-server` 启动时由 `bootstrap::open_from_env()` 调用 `db.migrate()` 自动执行（迁移 SQL 由 `include_str!` 编入二进制）；没有独立的在线迁移命令。升级前先备份，步骤见 [`UPGRADE.md`](./UPGRADE.md)。

## 4 首次管理员初始化与改密

1. 首次启动前，在 `/etc/crm/crm-server.env` 中把 `CRM_ADMIN_PASSWORD` 设为 **≥12 字符的强随机口令**（变量必须显式存在；不要依赖代码缺省值）。
2. 启动服务，`journalctl -u crm-server` 应看到 `初始化：<admin_id>`（空库首启）或 `初始化：exists`（已有用户）。
3. 用 `admin` + 上述临时口令登录（`POST /auth/login`，或 Web/桌面登录页）；返回 `must_change_pwd: true`，按客户端提示完成强制改密（新密码长度 ≥12，受 `auth::validate_password_policy` 约束）。
4. 改密成功后，从 `/etc/crm/crm-server.env` 删除 `CRM_ADMIN_PASSWORD` 行并 `sudo systemctl restart crm-server`。之后启动不会再使用该变量（用户表非空）。

若在空库上误用未设置/空 `CRM_ADMIN_PASSWORD` 启动（代码会使用开发默认口令创建管理员），在尚未写入业务数据时停止服务、删除新建的 `/var/lib/crm/crm.db*` 及 `/var/lib/crm/blobs` 内容，显式设置强口令后重新首启；若已产生数据，则立即登录改密并审计，不要保留默认口令。

R3 冒烟已验证：临时随机口令首启输出初始化、`admin` 登录返回 200、`must_change_pwd=true`、`/auth/me` 返回 200；未在 R3 重放完整改密流程。

## 5 同源 Web 部署与反向代理

### 5.1 为什么必须同源 + 运行期 base 注入

- Web 构建的 `index.html` 不引用任何外部 API 配置脚本；`web/src/api.ts` 只有在 `globalThis.__CRM_API_BASE__` 存在时才改变 API 地址，否则默认 `http://127.0.0.1:8787`。生产浏览器无法直接访问服务器的回环地址。
- `index.html` 的 CSP `script-src 'self'` 禁止内联脚本；只能加载同源外部脚本。
- 服务端没有静态资源路由且 API 路由无 `/api` 前缀；反代必须把 `/api/` 剥离后再转发到 `127.0.0.1:8787`。

本仓库的部署方案（不改 `web/` 源码）：

1. `scripts/proxy/runtime-config.js` 经 `scripts/proxy/install-web.sh` 复制为 `<static-root>/crm-runtime-config.js`，内容为 `window.__CRM_API_BASE__ = "/api";`。
2. `install-web.sh` 把 `web/dist` 复制到静态根，并在已部署的 `index.html` 的 module script 前插入 `<script src="/crm-runtime-config.js"></script>`（幂等；同时保留 CSP meta）。
3. 反向代理把 `/api/*` 剥离 `/api` 后转发到 `127.0.0.1:8787`；浏览器对 `/api` 的请求是同源的，CSP `connect-src 'self'` 允许，不依赖 CORS。

部署 Web（使用最终发行包内的 `web/dist`）：

```bash
sudo dist/crm-car-v0.2.0/server/proxy/install-web.sh dist/crm-car-v0.2.0/web/dist /usr/share/crm-car/web
```

每次升级 Web 构建后都要重新执行该脚本（覆盖 `index.html` 并重新注入）；`install-web.sh` 不删除目标目录中旧的 assets 文件，需要时由运维在停机窗口人工清理。

R3 实测：对 `dist/r2/web/dist` 执行 `install-web.sh` 后，部署目录 4 个文件、`crm-runtime-config.js` 标签 1 个、位于 module script 之前、CSP meta 保留、重复执行不重复插入；用临时 Python 同源反代模拟 `/`、`/crm-runtime-config.js`、`/api/health`、`/api/auth/login` 均返回 200。**本机没有 nginx/caddy，nginx/Caddyfile 的真实语法与运行未测试**（配置已逐项人工/静态核对）。

### 5.2 nginx

示例：`scripts/proxy/nginx.conf`。把其中的**两个 `server` 块**（80→443 跳转与 443 TLS）一起放到现有 `http {}` 配置（例如发行版支持的 `conf.d` 目录），替换 `server_name` 与 TLS 证书路径为该机器实际值；静态根固定为 `/usr/share/crm-car/web`。关键点：`location /api/ { proxy_pass http://127.0.0.1:8787/; }`（末尾 `/` 剥离 `/api/`）、`client_max_body_size 200m;`、SPA `try_files $uri $uri/ /index.html;`、不添加 `Access-Control-Allow-Origin`。

```bash
sudo cp dist/crm-car-v0.2.0/server/proxy/nginx.conf /etc/nginx/conf.d/crm-car.conf   # 视发行版 include 配置调整
sudo nginx -t
sudo systemctl reload nginx
```

### 5.3 Caddy

示例：`scripts/proxy/caddy.Caddyfile`。`handle_path /api/*` 会剥离 `/api` 并 `reverse_proxy 127.0.0.1:8787`；静态根同为 `/usr/share/crm-car/web`；`request_body { max_size 200MiB }`。公网域名由 Caddy 自动申请证书；内网域名在站点块内使用 `tls internal` 或 `tls <cert> <key>`（按现场证书）。

```bash
sudo cp dist/crm-car-v0.2.0/server/proxy/caddy.Caddyfile /etc/caddy/Caddyfile   # 若已有站点则合并站点块
sudo caddy validate --config /etc/caddy/Caddyfile
sudo systemctl reload caddy
```

### 5.4 CORS、TLS、上传与路径反例

- **CORS**：生产 Web 通过同源代理访问，不需要 CORS；但 Windows/Android 在线客户端直接以
  `http(s)://tauri.localhost` 来源请求 `crm-server`，因此服务端默认保留 Tauri 来源白名单。
  其他客户端部署来源用 `CRM_CORS_ORIGINS` 追加；不要使用 `*`，也不要在反代重复添加冲突的 CORS 头。
- **TLS**：非回环访问必须经反代 TLS 终止；`crm-server` 本身只提供明文 HTTP 并绑定回环。证书路径是部署输入（nginx 示例为 `/etc/ssl/crm-car/fullchain.pem` 与 `privkey.pem`），部署前必须替换为真实证书文件，否则代理无法启动。
- **上传 200 MiB**：反代限制 `200m`/`200MiB`；服务端 `core/src/crypto.rs` 定义 `BLOB_MAX_BYTES = 200 * 1024 * 1024`、`BLOB_CHUNK_SIZE = 4 MiB`，附件按 4 MiB 分块上传（`PUT /blobs/uploads/:id/chunks/:idx` 的 body limit 为 4 MiB + 64 字节后退 422 `E_FILE_TOO_LARGE`）。反代与后端两者不要混淆。
- **代理前缀**：反代只用 `/api/` 转发并剥离前缀；`/api/health` → 后端 `/health`，`/api/auth/login` → 后端 `/auth/login`。
- **未测**：nginx/Caddy 二进制不在本机；未执行 `nginx -t`/`caddy validate`/真实 TLS 握手。若生产使用其他反代（如 Apache），需按同一“静态 + 剥离 `/api` + 200 MiB + 同源”规则另行验证。

## 6 本地备份（crm-backup 与 systemd）

既有单元（R3 未改）：`scripts/systemd/crm-backup.service`、`scripts/systemd/crm-backup.timer`、说明 `scripts/systemd/README.md`。

```bash
sudo install -m 644 dist/crm-car-v0.2.0/server/systemd/crm-backup.service /etc/systemd/system/crm-backup.service
sudo install -m 644 dist/crm-car-v0.2.0/server/systemd/crm-backup.timer /etc/systemd/system/crm-backup.timer
sudo systemctl daemon-reload
sudo systemctl enable --now crm-backup.timer
systemctl list-timers crm-backup.timer --no-pager
```

- `crm-backup.service` 以 `User=crm` 运行，`LoadCredential=crm_key:/etc/crm/crm.key`，执行 `crm-backup incremental-tick /var/lib/crm/crm.db /var/lib/crm/backups --chains-keep 7 --slots-keep 96 --slot-minutes 15`。**库路径硬编码为 `/var/lib/crm/crm.db`**；若修改了 `CRM_DB`，需同步调整 unit（如 drop-in `ExecStart=`）并自行验证。
- 计时：`crm-backup.timer` 为 `OnCalendar=*:0/15`、`Persistent=true`、`RandomizedDelaySec=300`、`AccuracySec=1min`。**RPO 口径**：15 分钟周期是名义值；由于 timer 最多 5 分钟随机延迟，实际触发间隔可能约 20 分钟，不能写成“严格 ≤15min 保证”。增量正常时 15 分钟周期内覆盖一个 slot，保留 7 条链、每链最多 96 段（24h）。
- 增量语义：首条链/跨日/checkpoint 或 salt 变化/达到段数上限时会重建 `kind=base`（原始主库 + 当刻 WAL，并非纯增量）；其余 slot 追加 WAL 后缀段（密文）。不要把 `base` 当增量。`crm-backup` 恢复前用 `incremental-verify` 逐段校验；目标已存在/缺段/损坏/错密钥会失败。
- **全量回退**：`crm-backup tick` 仍是全量副本（`daily/crm-YYYYMMDD.db` + 每 15 分钟 `slots/crm-YYYYMMDDTHHMM.db`），存储随库大小线性增长；当增量链不可用或需要跨版本恢复时使用，例如（手动执行时以 `crm` 用户并通过 `CRM_KEY_FILE` 提供密钥）：

```bash
sudo -u crm env CRM_KEY_FILE=/etc/crm/crm.key \
  crm-backup tick /var/lib/crm/crm.db /var/lib/crm/backups \
  --daily-keep 7 --slots-keep 96 --slot-minutes 15
```

恢复演练命令（来自 `scripts/systemd/README.md` 与 `crm-backup` CLI；R3 未重跑实际恢复）：

```bash
sudo -u crm env CRM_KEY_FILE=/etc/crm/crm.key crm-backup incremental-verify /var/lib/crm/backups/incremental/chain-<时间戳>
sudo -u crm env CRM_KEY_FILE=/etc/crm/crm.key crm-backup incremental-restore /var/lib/crm/backups/incremental/chain-<时间戳> /tmp/crm-restored.db
sudo -u crm env CRM_KEY_FILE=/etc/crm/crm.key crm-backup verify /var/lib/crm/backups/slots/crm-<时间>.db
sudo -u crm env CRM_KEY_FILE=/etc/crm/crm.key crm-backup restore /var/lib/crm/backups/daily/crm-<日期>.db /tmp/crm-restored.db
```

线上恢复边界：先停止 `crm-server`，保留当前库/WAL 副本，校验通过后再替换 `/var/lib/crm/crm.db`（并处理残留 `-wal`/`-shm`），确认属主 `crm:crm`，启动后检查 `/health`、登录与数据；替换前不得删除不可替代备份。完整升级/回滚流程见 [`UPGRADE.md`](./UPGRADE.md) 与 [`ROLLBACK.md`](./ROLLBACK.md)。

## 7 异地容灾入口（crm-dr）

- CLI：`/usr/local/bin/crm-dr`（R2 产物），退出码 0 成功、2 参数/校验/需要 identity、3 flock 冲突、4 运行/后端失败。
- 配置入口：`--config <path>` 或环境变量 `CRM_DR_CONFIG`；代码默认值是相对路径 `etc/crm/dr.toml`，生产务必显式传入绝对路径 `--config /etc/crm/dr.toml`（不要依赖 WorkingDirectory）。
- 配置格式为逐行 `key = value`（不是带 section 的完整 TOML；`recipient` 可重复）。代码实际读取的键（`server/src/dr/config.rs`）：
  - 必填：`instance_id`（字母数字、`-`、`_`）、至少一个 `recipient`（age 公钥）；
  - 路径：`data_dir`（默认 `data`）、`staging_dir`（默认 `data/dr-staging`）、`db_path`（默认 `data/crm-server.db`）；
  - 后端：`backend=memory|s3|sftp`；S3 键 `s3_endpoint`、`s3_bucket`、`s3_region`、`s3_access_key`、`s3_secret_key`、`s3_path_style`、`s3_ca_pem`；SFTP 键 `sftp_host`、`sftp_port`、`sftp_user`、`sftp_password`、`sftp_key_file`、`sftp_known_hosts`、`sftp_root`；
  - 其他：`capacity_bytes`、`min_free_bytes`、`prune_enabled`。
- **凭据现状（以代码为准）**：当前 `crm-dr` 从 `dr.toml` 字段读取 S3/SFTP 凭据（不支持 env 展开）；`s9/design/dr.md` 中“凭据只从 LoadCredential/dr.env 读”的设计尚未在这个实现里落地。因此含后端密钥的 `dr.toml` 必须按密钥文件保管（如 `/etc/crm/dr.toml` `0600`，属主为运行 `crm-dr` 的用户），且不要把身份私钥写进去；若只放公钥 recipient 可放宽为只读。该差异已在本文与 R4 发行文档中如实记录，R5 继续复测，后续实现收敛。
- **密钥分离**：主密钥 M 仍在 `/etc/crm/crm.key`（0400/0600），供服务端/备份/DR 的 `master-key.escrow` 使用；DR identity（age 私钥）只在离线工作站用 `crm-dr keygen --offline --out-dir <离线目录>` 生成，**永不复制到服务器**。只有 `crm-dr verify/restore/blob-fetch` 通过显式 `--identity <path>` 读取 identity；恢复码与 identity 分开放置，两者同时丢失即不可恢复。`dr.toml` 只放 recipient 公钥，指纹可用 `crm-dr key-fp` 核对。
- **CLI 参数现状（以代码为准）**：`crm-dr verify`/`restore` 只解析 `--archive <归档路径>`，归档须用该 flag 传入；位置参数会被忽略。`crm-dr` 的 usage 文本显示 `[ARCHIVE]` 位置参数，与实现不一致（代码侧问题，文档命令按实现书写；见 [`ROLLBACK.md`](./ROLLBACK.md) §4）。
- **服务端 DR 定位**：`CRM_DR_ENABLED`、`CRM_DR_CONFIG`、`CRM_DR_INSTANCE_ID`、`CRM_DR_DATA_DIR`、`CRM_DR_STAGING_DIR` 由 `server/src/state.rs` 读取；admin 端点 `GET /admin/dr/status`、`POST /admin/dr/run` 需要至少配置一个定位项（`CRM_DR_CONFIG`/`CRM_DR_INSTANCE_ID`/`CRM_DR_DATA_DIR`）；`CRM_DR_ENABLED=1` 可显式启用，但单独设置它不满足 `is_configured()`，仍须至少一个定位项。配置后写入/读取 `CRM_DR_DATA_DIR`（默认库文件同目录 `data/`）下的 `dr-status.json` / `dr-run.request`。启用时把 `CRM_DR_DATA_DIR=/var/lib/crm/data` 等加到 `/etc/crm/crm-server.env`，确保仍在可写目录内。
- **运维边界**：仓库当前只提供 `scripts/systemd/crm-backup.service` 与 `scripts/systemd/crm-backup.timer`，**没有提供 crm-dr 的 systemd 单元/定时器**（`s9/design/dr.md` 的设计项尚未落地）；启用 15 分钟/每日 DR 需另行编排并验证。RPO 15min / RTO 2h 是 `s9/design/dr.md` 的设计目标，并非 R3 实测承诺。按该设计：**15min 仅指 DB 稳态 RPO**，`RPO_blob` 受附件积压与带宽约束可能显著更久（设计示例：10GB@20Mbps 约 81.7min，首次 200GB 约 22.5h），必须与 DB RPO 分开报告；**RTO 2h** 依赖核心恢复约 44min 与附件下载并行且恢复下行带宽 ≥242.42Mbps，并受人工值班影响，不能在低于该带宽时宣称达标。真实 MinIO/S3/SFTP 后端、200GB 带宽与季度恢复演练未在 R3 测试（与报告 §10.2 未测清单一致）。

## 8 日志、健康检查与故障处理

- 日志统一走 systemd journald（服务 stderr）：`journalctl -u crm-server -f`、`journalctl -u crm-server -n 100 --no-pager`；如需运行期 tracing 详情可在环境文件增加 `RUST_LOG=info`（代码用 `tracing_subscriber::EnvFilter::from_default_env()`）。
- 启动失败时 `main.rs` 以退出码 2 输出 `启动失败：<原因>`（缺密钥、密钥权限过宽、数据库打开/迁移失败等），由 systemd `Restart=on-failure` 按 5s 退避重试；反复重启会不断失败，先看 journal 再手动修复。
- 常见原因：
  - 密钥权限过宽：`CRM_KEY_FILE 权限过宽（...），要求仅属主可读（0600 或 0400）`（R3 反例实测：0644 → exit 2，且不创建 DB/blob 目录）。`LoadCredential` 来源则检查 `/etc/crm/crm.key` 与目标路径。
  - 端口占用：`CRM_BIND` 被占用时进程绑定失败退出；用 `ss -ltnp | grep 8787` 检查，检查是否有旧进程。
  - 数据目录不可写：确认 `/var/lib/crm` 属主 `crm:crm`，且没有把 `CRM_DB`/`CRM_BLOB_DIR` 移到 `ReadWritePaths` 外。
  - 管理员初始化意外使用默认口令：见 §4 的处理；不要忽略日志中的 `初始化：exists`/`初始化：<id>`。
  - 上传 413/422：检查代理 `client_max_body_size`/`request_body max_size`、单块 4 MiB 与总大小 200 MiB（`BLOB_MAX_BYTES`）。
  - 反向代理 404：确认 `/api/` 路径剥离规则（`proxy_pass .../` 或 `handle_path`）以及静态根存在 `index.html` 与 `crm-runtime-config.js`。
- 权限边界：日常运行只用 `crm` 用户；root 仅用于安装/升级、修改 `/etc/crm`、停止服务做恢复和离线 DR identity 操作。不要以 root 启动 `crm-server`，不要把 `/var/lib/crm` 开放给其他用户，不要把 8787 暴露到公网。

## 9 未测与已知边界（R3）

- 本机无 nginx/caddy：`scripts/proxy/nginx.conf`、`scripts/proxy/caddy.Caddyfile` 未做真实语法校验/运行/TLS；仅做了静态核对与临时 Python 同源反代语义模拟（见 `release/evidence/r3/proxy-test.log`、`runtime-base-check.log`）。
- 本机无 `crm` 用户、不能安装到 `/usr/local/bin`：直接 `systemd-analyze verify` 因缺少 `/usr/local/bin/crm-server` 退出 1；使用隔离 root（临时 passwd/env/key + 真实 R2 二进制）验证退出 0（见 `release/evidence/r3/unit-env-verify.log`）。未在真实主机上启动 systemd 服务，`ProtectSystem=strict` 等加固与 `StateDirectory`/`LoadCredential` 的真实启动未测。
- 服务端冒烟使用 R2 产物 `dist/r2/server/x86_64/crm-server`（R6 发行包内为同名文件）与临时目录/密钥/随机端口：`/health` 200、首启管理员登录 200、`must_change_pwd=true`、`/auth/me` 200、凭据目录 `$CREDENTIALS_DIRECTORY/crm_key` 正例均通过；0644 密钥反例 exit 2 且不建库。未在 R3 重跑改密、备份恢复与 crm-dr 实操。
- 备份 RPO 15min 为 timer 名义周期（`RandomizedDelaySec=300` 会带来最大约 5min 延迟）；未执行真实 timer 触发。
- DR 设计目标（RPO 15min/RTO 2h、S3/SFTP 真实后端、200GB）未在本单元验证；真实后端与 `crm-dr` 的 systemd 编排缺失已在上文标注。
- 文档：`docs/release/INSTALL.md`、`UPGRADE.md`、`ROLLBACK.md` 已于 R4 补齐并统稿；文档/脚本/变量一致性由 `python3 scripts/release/check-release-docs.py` 校验。R3 的未测声明在本文件全部保留，R4 未将其改写为 PASS。
