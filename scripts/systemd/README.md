# CRM-Car 备份定时任务

`crm-backup tick` 是幂等的一步：当天还没有 `daily/crm-YYYYMMDD.db` 时做每日全量，
否则做当前 slot 的快照（默认 `--slot-minutes 15` → `slots/crm-YYYYMMDDTHHMM.db`；
`--slot-minutes 60` → `hourly/crm-YYYYMMDDTHH.db`）。同一 slot 重复执行只校验并跳过。
RPO 由触发频率决定：15 分钟任务正常时 ≤15min；只跑每小时任务时 ≤1h；只跑每日全量时 ≤24h。
**快照是全量副本，不是 SQLCipher 页级增量**；15 分钟频率的存储开销随库大小线性增长，
96 份 ≈ 24 小时，请按库大小调整 `--slots-keep`。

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
*/15 * * * * crm /usr/local/bin/crm-backup tick /var/lib/crm/crm.db /var/lib/crm/backups --daily-keep 7 --slots-keep 96 --slot-minutes 15
```

cron 的 `crm` 用户需能读 `/etc/crm/crm.key`（0600），并在需要时清空旧的 `CRM_KEY_HEX`。

## 恢复演练

```bash
crm-backup verify /var/lib/crm/backups/slots/crm-YYYYMMDDTHHMM.db
crm-backup restore /var/lib/crm/backups/daily/crm-YYYYMMDD.db /tmp/crm-restored.db
```

`restore` 会比对清单（行数/`change_log` seq/`audit` rowid），不一致即失败并保留目标文件。
