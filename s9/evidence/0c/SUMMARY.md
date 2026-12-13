# S9.0C 异地容灾 / 备份设计摘要（REVIEW-round2 PASS + 收口前定向润色）

## 结论
- REVIEW-round2 已 **PASS**；本轮按 6 条非阻断项定向润色，不改变已通过的结构、章节与矩阵计数语义。
- `s9/design/dr.md` 356 行、9 章；矩阵 **50 条 = 20 正 + 30 反**，全部「待实现」；未改禁改文件，未 commit/tag。

## 本轮 6 条落点
- ① 发布顺序段：`manifest/blobs.json` 在 tar/内存生成；sidecar **另落盘 0640 并上传独立对象**；仅含 hash/size/storage_key/key_id/epoch/visibility，无业务明文/密钥/CEK。
- ② staging：只统计「DB 归档尚未上传成功」的本地份数；≥4 停建新 DB 快照+critical；禁止 `prune_backup_dir` 静默删 pending；blob 重试由主库 `epoch>last_backup_epoch` 独立驱动、不占计数。
- ③ S8 冒烟只做 DB/元数据（登录/列表/审计序号/清单），不要求附件 hash 在 2h 内；status 增 `rpo_state∈{ok,at_risk,breach}`、`last_full_ok_at`；首个失败/漏槽 `at_risk`，`last_ok_age>RPO_db` `breach`。
- ④ daily **绕过** `scheduled_slot_tick` 的 UTC daily 分支，直接 `backup_to`；02:00 CST 业务日 D 写 `daily/crm-<D>.db`，不得落 D-1；DR-16b 同步断言。
- ⑤ age/archive/DrBackend 全在 `server/src/dr/`，测试统一 `server/tests/s9_dr.rs`（`-p crm-server`）；core 只留 `MasterKey`/`BackupManifest`；`s9_dr_test_env.sh` 与 DR-05/14/40 前移 B4a，B4a 不依赖 `s9_dr_drill.sh`。
- ⑥ 删除 SFTP「posix-rename 不带 OVERWRITE」表述；改为 `rename(2)` 可能覆盖，靠先 stat+比 sha、rename 后 stat/回读、单写者锁降低竞态，竞态窗口仍有写入风险。

## 文件与门禁
- `s9/design/dr.md` 356 行；`s9/evidence/0c/SUMMARY.md` 本文件；`static_check.log`、`wc.log`。
- `python3 scripts/static_check.py --repo .` exit=0，`ok=true, checked=14, failures=[]`；`wc` 见 `wc.log`。

## 残余（非阻断）
- §8：MinIO versioning 7d、WAL B4c、242.42Mbps 书面降级、`dr` default-on、sidecar v2 升级。
- identity+恢复码同失、server 沦陷可投毒/root 可读删除凭据、单异地 SPOF、首播 22.2h、SFTP 竞态窗口。
- 未测：cargo/Web/MinIO/SFTP/演练；`CONTEXT.md`、`STATE.md`、commit/tag 由父代理收口。
