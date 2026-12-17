# CRM-Car 升级指南（UPGRADE）

> 适用：CRM-Car `0.2.0` 及后续同主版本升级（Arch Linux x86_64 桌面 + 自托管服务端 + 同源 Web）。
> 升级步骤与 [`DEPLOY.md`](./DEPLOY.md)、[`INSTALL.md`](./INSTALL.md) 的路径/变量一致；失败回退见
> [`ROLLBACK.md`](./ROLLBACK.md)。未测边界见 [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md)。
>
> 0.1.0 是首个发行版本，0.2.0 为当前发行版本；从 0.1.0 升级时按本文备份、替换二进制、重启与验证。
> 本文同时给出从仓库既有开发 tag（如 `s9`）升级/迁移的口径。升级前的备份是强制步骤，不以“测试环境”为由省略。
> 最终发行包位于 `dist/crm-car-v0.2.0/`；在包内执行时把 `dist/crm-car-v0.2.0/` 前缀视为包根，并把
> `scripts/systemd/`、`scripts/proxy/`、`migrations/` 分别理解为包内 `server` 目录下的 `systemd`、`proxy`、
> `migrations` 子目录（迁移 SQL 仅为核对副本）。

## 1. 升级前必做（备份先行）

### 1.1 记录现场

```bash
git describe --tags --always
git status --short
cat dist/crm-car-v0.2.0/BUILD-INFO
```

`git status --short` 应为空（R2 构建与 R6 组装要求干净工作树）；`dist/crm-car-v0.2.0/BUILD-INFO` 记录当前产物对应的
HEAD/tag、工具链版本与 `worktree_clean=yes`。记录当前 `crm-server`/`crm-backup`/`crm-dr` 的
`sha256sum` 以及服务端 systemd 单元、环境模板与反向代理配置副本。

### 1.2 停服务并备份数据库（服务端）

```bash
sudo systemctl stop crm-server crm-backup.timer
sudo -u crm env CRM_KEY_FILE=/etc/crm/crm.key \
  crm-backup backup /var/lib/crm/crm.db /var/lib/crm/backups/pre-upgrade-$(date +%Y%m%d%H%M%S).db
sudo -u crm env CRM_KEY_FILE=/etc/crm/crm.key \
  crm-backup verify /var/lib/crm/backups/pre-upgrade-<同一时间戳>.db
```

- `backup` 先用 `PRAGMA wal_checkpoint(TRUNCATE)` 再 `VACUUM INTO` 生成 SQLCipher 加密副本，并比对
  源库/副本清单（表行数、`change_log` seq、审计 rowid 等）；清单不一致即失败。目标文件已存在会拒绝覆盖。
- 主密钥文件 `/etc/crm/crm.key`、DR identity/恢复材料与离线副本必须单独保管；不要只备份数据库。
- 保留升级前最近一次的 `crm-backup` 增量链目录（`/var/lib/crm/backups/incremental/chain-*`）或全量
  快照；不要清理 `incremental/`、`daily/`、`slots/` 目录中的历史备份。

### 1.3 备份桌面本地数据（含桌面端升级）

先完全退出 CRM-Car（托盘“退出 CRM-Car”；确认无 `crm-desktop` 进程），再整体复制数据目录：

```bash
cp -a ~/.local/share/crm-car ~/.local/share/crm-car.bak-$(date +%Y%m%d%H%M%S)
```

- 数据根默认 `~/.local/share/crm-car`（若设置了 `XDG_DATA_HOME` 则为 `$XDG_DATA_HOME/crm-car`），
  内含 `profiles/<ulid>/`（`profile.json`、`crm.db`、`master.key`、密钥/设备 token 的 Secret Service
  或 `secrets/` 回退文件）、`runtime/active.lock`、`config/active-profile`。
- 同时离线保存恢复码/`recovery.json`、DR identity（如已启用）与任何密码管理器条目。
- 备份副本保持 0700/0600 权限，不放入仓库或共享目录。

### 1.4 校验新产物

```bash
cd dist/crm-car-v0.2.0
sha256sum -c SHA256SUMS
cd ../..
bash scripts/release/check-versions.sh
```

`SHA256SUMS` 应全部条目 `OK`；版本断言八处均为 `0.2.0`。`MANIFEST.md` 记录逐文件
用途/哈希与构建基线；也可用 `bash scripts/release/assemble-release.sh --verify dist/crm-car-v0.2.0`
对发行包做只读自校验（`SHA256SUMS`/`MANIFEST` 自洽与禁带项扫描）。

## 2. 服务端升级

### 2.1 安装新二进制与部署件

```bash
sudo install -m 0755 -o root -g root dist/crm-car-v0.2.0/server/x86_64/crm-server /usr/local/bin/crm-server
sudo install -m 0755 -o root -g root dist/crm-car-v0.2.0/server/x86_64/crm-backup /usr/local/bin/crm-backup
sudo install -m 0755 -o root -g root dist/crm-car-v0.2.0/server/x86_64/crm-dr /usr/local/bin/crm-dr
```

如新版本包含 systemd 单元、环境模板或反向代理模板变化，先备份旧文件，再对比并更新
`scripts/systemd/crm-server.service`、`scripts/systemd/crm-server.env.example` 与 `scripts/proxy/` 下对应文件；
不要覆盖现场的真实密钥、域名与证书路径。更新单元后执行 `sudo systemctl daemon-reload`。

### 2.2 数据库迁移（自动，目标 `user_version = 6`）

- 迁移 SQL 已内嵌进 `crm-server` 二进制；服务启动时由 `bootstrap::open_from_env()` 调用
  `db.migrate()` 自动执行，没有独立的在线迁移命令。当前迁移集合为 `migrations/` 下的
  `0001_init.sql`、`0002_triggers.sql`、`0003_sync_client.sql`、`0004_identity_admin.sql`、
  `0005_attachments_blob.sql`、`0006_perf_indexes.sql`，终态为 `PRAGMA user_version = 6`、
  44 张表（含 22 张业务表与支撑表）。
- 迁移注册顺序以 `core/src/store/mod.rs` 为准：`0001`、`0002`、`0003`、`0004`、`0006`
  （将 `user_version` 置为 5）、`0005`（将 `user_version` 置为 6，附件六表）。即 0005 在 0006
  之后注册执行，不是 0005→0006 顺序；终态仍为 `user_version = 6`、44 张表。
  失败时服务以退出码 2 输出 `启动失败：<原因>`，不会启动半迁移实例。
- `migrations/` 同时提供 `.down.sql` 回滚脚本（S2/S9 门禁验证过 down→up 可逆）；生产**不要**手工对
  在用库执行 down SQL。需要回到旧结构时，用升级前备份恢复（见 [`ROLLBACK.md`](./ROLLBACK.md)）。
- `dist/crm-car-v0.2.0/server/migrations/*.sql` 是随发行包提供的参考副本，服务运行时不读取该目录。
- 桌面端旧单用户库（pre-S9）：把 `CRM_DB` 指向旧库启动时走一次 `LegacyMigrate` 迁入新 profile；
  迁移前备份旧库与主密钥；该路径的恢复码展示未回归测试（已知限制第 11 条）。

### 2.3 启动并验证

```bash
sudo systemctl start crm-server
systemctl status crm-server --no-pager
journalctl -u crm-server -n 100 --no-pager
curl -fsS http://127.0.0.1:8787/health
```

- 日志应出现 `初始化：exists`（已有用户，**不应**再次出现 `初始化：<admin_id>`），无迁移错误；
  `/health` 返回 `{"ok":true,"protocol":"sync-v1","service":"crm-server"}`（HTTP 200）。
- 用一个已知账号做一次真实登录/`/auth/me` 或 Web 页面数据检查（健康检查不访问数据库，不能单独
  证明数据可用）。如果启动失败：立即停止重试，保留日志与现场，按 [`ROLLBACK.md`](./ROLLBACK.md) 恢复。

### 2.4 升级 Web 静态资源

```bash
sudo dist/crm-car-v0.2.0/server/proxy/install-web.sh dist/crm-car-v0.2.0/web/dist /usr/share/crm-car/web
sudo nginx -t && sudo systemctl reload nginx    # 或 Caddy：sudo caddy validate --config /etc/caddy/Caddyfile
```

该脚本重新注入 `/crm-runtime-config.js` 并在覆盖后保留 CSP；旧版本 hashed assets 不会自动删除，
停机窗口内可人工清理 `/usr/share/crm-car/web/assets/` 中不再被 `index.html` 引用的文件。
浏览器强刷后确认 `__CRM_API_BASE__` 为 `/api`、登录可用。

### 2.5 恢复备份定时器并补做一次备份

```bash
sudo systemctl enable --now crm-backup.timer
systemctl list-timers crm-backup.timer --no-pager
sudo systemctl start crm-backup.service
journalctl -u crm-backup.service -n 30 --no-pager
```

- 若升级改动了 `CRM_DB` 路径，必须同步修改 `scripts/systemd/crm-backup.service` 中的库路径。
- 验证新版本可正常生成并校验备份：用 `crm-backup verify` 检查最新增量链/快照文件；
  15 分钟任务的名义 RPO 与 `RandomizedDelaySec=300` 的实际延迟口径见 [`DEPLOY.md`](./DEPLOY.md) §6。

## 3. Web 与桌面端升级

### 3.1 Web（浏览器访问部分）

Web 没有独立安装包，升级以服务端新二进制 + 第 2.4 节重新部署静态资源为准。升级后浏览器刷新即用新资源；
同源反代配置无变化时无需改动。不要改动 `web/dist` 中的运行期注入（由 `install-web.sh` 生成）。

### 3.2 桌面端（pacman）

```bash
sudo pacman -U dist/crm-car-v0.2.0/arch/x86_64/crm-car-bin-0.2.0-1-x86_64.pkg.tar.zst
```

1. 先完成第 1.3 节备份并退出应用。
2. 安装新包会替换 `/usr/bin/crm-desktop` 与 `/usr/lib/CRM-Car/web-dist/`；用户数据保留在
   `~/.local/share/crm-car`，不会被包管理器删除。
3. 首次启动按 profile 启动闸门解锁（本地解锁密码）或首次登录；进入后本地库会在持有写会话时
   自动执行 `db.migrate()`。若从旧单用户库迁移，会触发一次 `LegacyMigrate`。
4. 验证：本地解锁成功、登录/改密正常、列表与数据可见、同步状态（`last_sync_at`/`pending`/`conflict`）
   符合预期；异常时退出应用并按 [`ROLLBACK.md`](./ROLLBACK.md) 恢复 profile 备份或旧包。

## 4. 升级后统一验证清单

### 3.3 Windows / Android 在线客户端

Windows 与 Android 在线客户端没有本地数据库或 profile，升级不涉及数据迁移：

1. 下载新版本的 `dist/crm-car-v0.2.0/windows/x86_64/CRM-Car_0.2.0_x64-setup.exe` 或
   `dist/crm-car-v0.2.0/android/CRM-Car_0.2.0_universal.apk`；
2. Windows 运行安装包覆盖安装；Android 使用 `adb install -r` 或设备文件管理器覆盖安装
   （需与旧版本使用同一签名密钥，否则需先卸载旧版）；
3. 启动后在登录页确认服务器地址仍可访问；若服务器地址由旧版 localStorage 保存则继续沿用，
   必要时手动修改；
4. Android 17+ 若系统未授予本地网络权限，按提示允许；服务端 CORS 有新来源时更新
   `CRM_CORS_ORIGINS` 并重启 `crm-server`。

Windows/Android 客户端不支持后台自动更新；安装包与签名密钥由发布者保管，升级前建议保留旧安装包。

| 检查 | 命令/方法 | 通过标准 |
|---|---|---|
| 产物完整性 | `cd dist/crm-car-v0.2.0 && sha256sum -c SHA256SUMS` | 全部条目全部 `OK` |
| 版本一致 | `bash scripts/release/check-versions.sh` | 八处版本一致（`PASS`） |
| 服务存活 | `systemctl is-active crm-server`、`curl -fsS http://127.0.0.1:8787/health` | `active`、HTTP 200 固定 JSON |
| 数据可用 | 真实账号登录/`/auth/me` 或 Web 页面读取 | 登录成功、数据可见、无迁移错误 |
| 备份可用 | `crm-backup verify <备份文件>` / `incremental-verify <链目录>` | `ok:true` 且清单匹配 |
| 定时器 | `systemctl list-timers crm-backup.timer --no-pager` | 已启用并显示下次触发 |
| 桌面 | 启动 `crm-desktop`，解锁/登录、本地数据与同步状态 | 无退出码 2/3，profile 可读写 |
| 日志 | `journalctl -u crm-server -n 100 --no-pager` | 无启动失败/权限/迁移错误 |

## 5. 升级边界与未测项

- 真实 systemd 主机上的升级/重启、真实 nginx/Caddy 的 TLS 重载、真实 S3/SFTP 容灾后端与 200GB 带宽
  未在交付环境验证（见 [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md) 与 [`DEPLOY.md`](./DEPLOY.md) §9）。
- 从 0.1.0 升级到 0.2.0 的服务端/桌面数据库结构不变（`user_version = 6`）；Windows/Android 在线客户端
  无本地库，升级时重新安装客户端即可。从 `s9` 等开发 tag 升级的自动迁移由门禁/测试覆盖，不等于真实旧生产库
  升级演练。跨大版本升级不在当前承诺内。
- 升级失败先看日志，再按 [`ROLLBACK.md`](./ROLLBACK.md) 恢复；不要通过删除库文件、重建密钥或手工
  改 `user_version` 尝试“修复”。
