# CRM-Car 备份定时任务

## 15 分钟页级增量（S8.4-D，推荐）

`crm-backup incremental-tick` 是幂等的一步：

- 首条链 / 跨日 / WAL 被 checkpoint 重置 / salt 变化 / 段数达到上限：重建 **base**
  （原始主库文件 + 当时的 WAL，`kind=base`，明确不是增量）；
- 其余 15 分钟 slot：只追加 WAL 后缀段（`kind=increment`），默认 `--slot-minutes 15`；
- 同一 slot 重复执行只校验段文件并跳过；
- 保留 7 条链（`--chains-keep 7`），每条链最多 96 段（`--slots-keep 96`，24h）。

RPO 由触发频率决定：15 分钟任务正常时 ≤15min。base 是 SQLCipher 密文；WAL 段同样是密文。
**不要把 `kind=base` 的输出当增量**；跨日/链失效时会重建 base。

恢复：

```bash
crm-backup incremental-verify /var/lib/crm/backups/incremental/chain-...
crm-backup incremental-restore /var/lib/crm/backups/incremental/chain-... /tmp/crm-restored.db
```

## 全量快照（回退路径）

`crm-backup tick` 仍是全量副本：每日 `daily/crm-YYYYMMDD.db` + 每 15 分钟 `slots/crm-YYYYMMDDTHHMM.db`。
同一 slot 重复执行只校验并跳过。**快照是全量副本，不是 SQLCipher 页级增量**；存储随库大小线性增长。
增量链不可用/需要跨版本恢复时使用本路径。

## systemd（推荐）

```bash
sudo install -m 755 target/release/crm-backup /usr/local/bin/crm-backup
sudo install -d -o crm -g crm /var/lib/crm/backups /etc/crm
sudo install -m 600 -o crm -g crm /dev/stdin /etc/crm/crm.key <<< "$CRM_KEY_HEX"
sudo install -m 644 scripts/systemd/crm-backup.service /etc/systemd/system/
sudo install -m 644 scripts/systemd/crm-backup.timer   /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now crm-backup.timer
systemctl list-timers crm-backup.timer
```

`LoadCredential=crm_key:/etc/crm/crm.key` 让 `crm-backup` 从 `$CREDENTIALS_DIRECTORY/crm_key`
读取主密钥；不需要把密钥写进 unit 或参数。

## cron（备选）

```cron
*/15 * * * * crm /usr/local/bin/crm-backup incremental-tick /var/lib/crm/crm.db /var/lib/crm/backups --chains-keep 7 --slots-keep 96 --slot-minutes 15
```

cron 的 `crm` 用户需能读 `/etc/crm/crm.key`（0600），并在需要时清空旧的 `CRM_KEY_HEX`。

## 恢复演练

```bash
crm-backup incremental-verify /var/lib/crm/backups/incremental/chain-YYYYMMDDTHHMMSSZ-1
crm-backup incremental-restore /var/lib/crm/backups/incremental/chain-YYYYMMDDTHHMMSSZ-1 /tmp/crm-restored.db
crm-backup verify /var/lib/crm/backups/slots/crm-YYYYMMDDTHHMM.db
crm-backup restore /var/lib/crm/backups/daily/crm-YYYYMMDD.db /tmp/crm-restored.db
```

`incremental-restore` 逐段校验长度/偏移/SHA-256 与最终清单（行数/`change_log` seq/`audit` rowid），
缺段/损坏/错误密钥/目标已存在都会失败并保留目标文件。
