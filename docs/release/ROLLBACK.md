# CRM-Car 回滚与恢复指南（ROLLBACK）

> 适用：CRM-Car `0.2.0`（Arch Linux x86_64 桌面 + 自托管服务端 + 同源 Web）。
> 升级步骤见 [`UPGRADE.md`](./UPGRADE.md)，部署与备份运维见 [`DEPLOY.md`](./DEPLOY.md)，未测边界见
> [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md)。
>
> 回滚原则：先确认故障与版本；**永远保留现场与最近可用备份**；恢复前停止 `crm-server` 与
> `crm-backup.timer`；不在运行中的库上直接覆盖或执行手工 SQL。备份恢复会回到备份时点，备份之后的
> 写入会丢失（RPO 由备份/触发频率决定）。
> 最终发行包位于 `dist/crm-car-v0.2.0/`；在包内执行时把 `dist/crm-car-v0.2.0/` 前缀视为包根，并把
> `scripts/proxy/`、`scripts/systemd/` 分别理解为包内 `server` 目录下的 `proxy`、`systemd` 子目录。

## 1. 选择回滚路径

| 场景 | 建议路径 |
|---|---|
| 新版本启动失败/接口异常，数据库尚未迁移或可回退 | 第 2 节：换回旧二进制（或旧 tag 重建），保留当前库副本；若旧二进制无法打开新库则配合第 3/4 节恢复升级前备份 |
| 新版本已自动迁移数据库，需要回到旧结构 | 第 3 节（本地备份恢复）或第 4 节（DR 归档恢复）+ 旧版本二进制；不要手工执行 down SQL |
| 当前库损坏/误删 | 第 3 节或第 4 节恢复到新路径校验后再替换 |
| 桌面端新包异常 | 第 5 节：恢复 profile 备份并重装旧包 |
| Web 前端静态资源异常 | 重跑 `dist/crm-car-v0.2.0/server/proxy/install-web.sh` 部署与当前服务端匹配的 `web/dist`，或随服务端一并回滚 |

## 2. 代码/二进制回退

### 2.1 服务端二进制

1. 停止服务与定时器，保留当前二进制与日志：

```bash
sudo systemctl stop crm-server crm-backup.timer
sudo systemctl status crm-server --no-pager || true
journalctl -u crm-server -n 100 --no-pager
```

2. 如果升级前保存了旧二进制/旧安装包，直接装回（先用 `sha256sum` 核对已知值）：

```bash
sudo install -m 0755 -o root -g root <旧 crm-server 路径> /usr/local/bin/crm-server
sudo install -m 0755 -o root -g root <旧 crm-backup 路径> /usr/local/bin/crm-backup
sudo install -m 0755 -o root -g root <旧 crm-dr 路径> /usr/local/bin/crm-dr
```

3. 如果旧二进制需要从源码重建，在仓库按 tag 回退并重出产物：

```bash
git describe --tags --always
git tag --list 'rel.*' 's9*'
git switch --detach <旧 tag 或提交>
bash scripts/release.sh
```

仓库既有 tag（如 `s9`、`s9.a1`…`s9.b4`、`rel.r0`…`rel.r3`）是只读历史，不要移动或 force-update；
回退后按 `release/evidence/` 对应单元复跑测试与门禁再上线。`git switch --detach` 前先确认工作树干净，
未提交改动先保存；`scripts/release.sh` 默认要求干净工作树。

4. 如果新二进制已经迁移了数据库（当前 `PRAGMA user_version = 6`）而旧二进制要求更旧的 schema，
   不要强行启动旧二进制；改用升级前备份按第 3 节恢复旧库，再启动旧二进制。旧版本不会自动降级迁移。

### 2.2 桌面端旧包

- 只有 0.2.0 当前的 pacman 包存在于 `dist/crm-car-v0.2.0/`；如回滚到更早构建，使用升级前保留的旧
  `.pkg.tar.zst`：`sudo pacman -U <旧包路径>`。安装前退出 CRM-Car。
- 桌面数据（`~/.local/share/crm-car`）不随包卸载；本地 profile 库如已被新版本迁移，需按第 5 节
  恢复升级前复制的 profile 备份。

## 3. `crm-backup` 本地备份恢复

以下命令以 `crm` 用户 + `CRM_KEY_FILE=/etc/crm/crm.key` 提供主密钥（与 `DEPLOY.md` §6 一致；
systemd 定时任务走 `LoadCredential`，交互命令显式指定密钥）。所有 `restore` 目标文件必须**不存在**，
已存在会拒绝覆盖；先恢复到临时路径校验，再替换线上库。

### 3.1 增量链（15 分钟 WAL 页级，首选）

```bash
STAMP=$(date +%Y%m%d%H%M%S)
sudo systemctl stop crm-server crm-backup.timer
sudo -u crm env CRM_KEY_FILE=/etc/crm/crm.key \
  crm-backup incremental-verify /var/lib/crm/backups/incremental/chain-<时间戳>
sudo -u crm env CRM_KEY_FILE=/etc/crm/crm.key \
  crm-backup incremental-restore /var/lib/crm/backups/incremental/chain-<时间戳> /tmp/crm-restored-$STAMP.db
```

- `incremental-verify` 逐段校验长度/偏移/SHA-256 与最终清单；`incremental-restore` 同样逐段校验并
  比对恢复库清单（行数/`change_log` seq/审计 rowid），缺段、损坏、错误密钥、目标已存在都会失败并
  保留目标文件。
- 注意：`kind=base` 是“原始主库 + 当时 WAL”的完整起点，**不是**增量；链内后续段才是 WAL 后缀。
  首条链/跨日/checkpoint 或 salt 变化/段数上限会重建 base；跨大版本恢复不承诺。

### 3.2 全量快照 / 升级前单文件备份（回退路径）

```bash
STAMP=$(date +%Y%m%d%H%M%S)
sudo systemctl stop crm-server crm-backup.timer
sudo -u crm env CRM_KEY_FILE=/etc/crm/crm.key \
  crm-backup verify /var/lib/crm/backups/daily/crm-<日期>.db
sudo -u crm env CRM_KEY_FILE=/etc/crm/crm.key \
  crm-backup restore /var/lib/crm/backups/daily/crm-<日期>.db /tmp/crm-restored-$STAMP.db
```

`verify` 只读打开并输出清单；`restore` 复制备份到新路径、用同一主密钥打开并逐项比对清单，任一差异
即失败。升级前用 `crm-backup backup` 生成的文件（例如 `/var/lib/crm/backups/pre-upgrade-<时间戳>.db`）
同样用 `verify`/`restore` 校验与恢复。

### 3.3 替换线上库并验证

确认 `/tmp/crm-restored-$STAMP.db` 校验成功（上一步 `ok:true`）后：

```bash
sudo install -d -m 0750 -o crm -g crm /var/lib/crm/rollback-$STAMP
sudo mv /var/lib/crm/crm.db /var/lib/crm/rollback-$STAMP/crm.db
sudo mv /var/lib/crm/crm.db-wal /var/lib/crm/rollback-$STAMP/crm.db-wal 2>/dev/null || true
sudo mv /var/lib/crm/crm.db-shm /var/lib/crm/rollback-$STAMP/crm.db-shm 2>/dev/null || true
sudo install -m 0600 -o crm -g crm /tmp/crm-restored-$STAMP.db /var/lib/crm/crm.db
sudo systemctl start crm-server
curl -fsS http://127.0.0.1:8787/health
journalctl -u crm-server -n 100 --no-pager
```

- 被替换的当前库/WAL 保留在 `/var/lib/crm/rollback-$STAMP/`，核对无误并完成值守前不要删除。
- 确认 `/health` 200、真实登录/`/auth/me` 成功、客户/商机等数据可读且无 `启动失败：` 日志后，
  再 `sudo systemctl start crm-backup.timer` 并确认 `systemctl list-timers crm-backup.timer` 正常。
- 恢复会回退到备份时点，备份之后的写入不在恢复库中；如有其他副本（例如异地 DR 或导出）需人工比对。

## 4. `crm-dr` 容灾归档恢复

DR 使用独立 age identity（离线工作站保管）与 `recipient` 公钥；**身份私钥永不复制到服务器**。
运行 `crm-dr` 的主机需要能读取含 S3/SFTP 凭据的 `dr.toml`（当前实现从配置读取，不支持 env 展开，
文件保持 0600；与 `s9/design/dr.md` 的 LoadCredential 设计差异见 `DEPLOY.md` §7）。

1. 在离线工作站准备 identity（若已有则跳过；`keygen` 必须显式 `--offline`）：

```bash
crm-dr keygen --offline --out-dir <离线目录>
crm-dr key-fp --config /etc/crm/dr.toml
```

2. 在恢复主机校验并恢复归档（归档路径按 S3/SFTP 实际取回；`--config` 显式指定，不要依赖当前目录）：

```bash
crm-dr config-check --config /etc/crm/dr.toml
crm-dr verify --identity <离线 identity 路径> --archive <归档路径> --config /etc/crm/dr.toml
STAMP=$(date +%Y%m%d%H%M%S)
sudo systemctl stop crm-server crm-backup.timer
crm-dr restore --identity <离线 identity 路径> --target /tmp/crm-dr-restored-$STAMP.db --archive <归档路径> --config /etc/crm/dr.toml
```

> 参数口径（以代码为准）：`crm-dr verify` 与 `crm-dr restore` 只解析 `--archive <归档路径>`；
> 位置参数会被忽略（未传 `--archive` 时会尝试从后端取 latest 或失败）。`crm-dr` 的 usage/帮助文本
> 仍把归档写作 `[ARCHIVE]` 位置参数，与实现不一致（代码侧问题，R4 未改业务代码，按实现书写命令并记录）。

3. 附件恢复（如启用附件异地备份）：

```bash
crm-dr blob-fetch --identity <离线 identity 路径> --missing --config /etc/crm/dr.toml
```

4. 把恢复出的 `/tmp/crm-dr-restored-$STAMP.db` 按第 3.3 节替换 `/var/lib/crm/crm.db` 并验证；
   附件按 `crm-dr blob-fetch` 结果与 `CRM_BLOB_DIR` 核对。`crm-dr restore` 目标已存在会拒绝覆盖；
   缺归档/损坏/错误密钥/缺 identity 会非 0 失败。`crm-dr recover --recovery <路径> --passphrase-file <文件> --out <路径>`
   用于按恢复材料重建 identity（恢复码与 identity 分开放置）。

5. 恢复演练（本地、不触碰线上）：

```bash
crm-dr drill --local --out <演练目录>
```

设计口径（`s9/design/dr.md`，非实测承诺）：15 分钟仅指 DB 稳态 RPO，附件 RPO 受积压与带宽影响可能
显著更久；RTO 2h 依赖恢复带宽 ≥242.42Mbps 与人工值班。真实 S3/MinIO、SFTP、200GB 带宽与
`crm-dr` 的 systemd 编排未验证（已知限制第 1、2 条），仓库当前也没有 `crm-dr` 的 systemd 单元/定时器。
恢复码与 DR identity 同时丢失时不可恢复。

## 5. 桌面 profile 回滚

1. 完全退出 CRM-Car（托盘“退出 CRM-Car”；确认无 `crm-desktop` 进程）。
2. 保留当前数据目录并恢复升级前备份：

```bash
STAMP=$(date +%Y%m%d%H%M%S)
mv ~/.local/share/crm-car ~/.local/share/crm-car.failed-$STAMP
cp -a ~/.local/share/crm-car.bak-<升级前时间戳> ~/.local/share/crm-car
```

3. 重装旧包：`sudo pacman -U <旧 crm-car-bin 包路径>`。
4. 启动后用本地解锁密码解锁（离线为只读），检查 profile 可打开、数据可读、同步状态无异常。
5. 若使用恢复码换机/重建：保留 `recovery.json` 与恢复码，用 `CRM_RECOVERY_CODE`（或 0600 文件 +
   `CRM_RECOVERY_FILE`）解锁原库；恢复码/密钥丢失无法恢复（恢复码展示路径未回归测试，见已知限制第 11 条）。
   旧版单用户库迁移失败会保留原库与密钥不变（`LegacyMigrate` 回滚语义），不要删除原库。

## 6. 回滚后验证清单

| 检查 | 方法 | 通过标准 |
|---|---|---|
| 服务存活 | `systemctl is-active crm-server`、`curl -fsS http://127.0.0.1:8787/health` | `active`、HTTP 200 固定 JSON |
| 数据可用 | 真实账号登录/`/auth/me` 或 Web 页面 | 登录成功、恢复时点的数据可见、无迁移/启动失败日志 |
| 备份可继续 | `sudo systemctl start crm-backup.timer`、`systemctl list-timers crm-backup.timer` | 定时器 active、下一次备份可运行 |
| 备份校验 | `crm-backup verify <文件>` / `incremental-verify <链>` | `ok:true` 且清单匹配 |
| Web | 浏览器同源访问、登录、静态资源加载 | 页面正常，无 `/api` 404 |
| 桌面 | 启动 `crm-desktop` 并解锁 | 无退出码 2/3，profile 可读写，同步状态合理 |

## 7. 未测与边界

- 真实主机上的停服/恢复/重启、真实 systemd 加固环境、真实 nginx/Caddy TLS 与真实 S3/SFTP 归档恢复
  未在交付环境实测；`crm-backup` 的恢复演练和 `crm-dr` 的 `drill --local` 有本地实现与测试，
  但不能替代目标主机演练。
- 0.2.0 前无已发布旧版，云上/生产库跨版本回滚未演练；`migrations/` 的 `.down.sql` 仅用于测试可逆性，
  不作为在线回滚工具。
- 备份/恢复期间服务不可用；备份之后的写入会丢失。RPO/RTO 口径与未测项见
  [`DEPLOY.md`](./DEPLOY.md) §7 与 [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md)。
