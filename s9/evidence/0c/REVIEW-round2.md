# S9.0C 异地容灾 / 备份设计独立复核（第 2 轮）

- 复核者：`dr-verifier-r2`（fresh、只读；未与设计者共享上下文，未采信其摘要）。
- 对象：`s9/design/dr.md`（356 行、9 章）、`s9/evidence/0c/SUMMARY.md`（22 行）；对照第 1 轮 `s9/evidence/0c/REVIEW.md`、0B `s9/design/attachments.md`、源码。
- 基线：tag `s8.4d`（`c4a69d9`）；工作区 HEAD `82f2dc5`（`s9.0b`）。工作区仅新增 `s9/design/dr.md`、`s9/evidence/0c/`。
- 结论：**PASS**——0C 设计可收口；B4 按 §9 落地；未测项保留。F1–F5 的规范结论均已关闭；§6 的 5 条为 B4a 首日必须落地的文档/落点修正（不改变 §3/§9 方案），其中 F1 句、F2 staging 口径为高优先。

## 1. 门禁与独立证据

| 检查 | 独立结果 | 证据 |
|---|---|---|
| `python3 scripts/static_check.py --repo .` | exit=0；`ok=true, checked=14, failures=[]` | `verify2-static.log` |
| `wc -l` | `dr.md` 356、`SUMMARY.md` 22（356≤400） | `verify2-count.log` §2 |
| `grep -n '^## '` | 9 章（§1–§9） | 同上 |
| 矩阵计数 | 50 行 = **20 正 + 30 反**；状态 `待实现` 50/50；ID `DR-01`…`DR-48` + `DR-07b/16b`，无重复；每行 7 列 | 同上 §4 |
| 矩阵命令 | 39 行 `cargo test -p <crate> --test s9_dr <t>` + 11 行 `s9_dr_drill.sh` = 50/50；证据路径 50/50 | 同上 §6 |
| `git status --short` | 仅 `?? s9/design/dr.md`、`?? s9/evidence/0c/`；无禁改 | 同上 §1 |
| 源码抽查 | 10 处，见 §4；除 `dr.md:45-116` 起始 3 行、`backup.rs:250-274` 末行 ±1 外均准确 | `verify2-source.log` |
| 算术复算 | RPO 16.83/19.83/81.7/22.5h、RTO 242.42/84.07/44/60+、容量 14.05/238.4 全部复算一致 | `verify2-arith.log`、§3 |

设计期未跑 `cargo`/`pnpm` 全量、未起 MinIO/SFTP、未做真实恢复演练（按任务边界）；本复核只对设计文本、源码引用、计数与算术负责，不把“待实现”用例当作已通过。

## 2. F1–F5 逐条核对

### F1 远端 blob 保留引用集：**关闭**（残留 1 句文档矛盾）

- 每归档 sidecar 落盘且可上传为服务器可读对象（无 identity）：`dr.md:56`（从快照生成 sidecar）、`:59`（上传独立小对象）、`:115`（原子写 0640；字段仅 `content_hash/size/storage_key/key_id/epoch/visibility`；无 CEK/密钥/业务明文；同内容副本进 tar）、`:116`（命名含 kind，兼容 0B `crm-<slot>.db.blobs.json`）。
- prune 用“所有保留归档引用并集”：`dr.md:130` 读取**所有保留归档**同目录远端 sidecar 求并集；hash 不在并集且超 7d 宽限才删；孤儿 sidecar 7d 后 tombstone；任一 sidecar 缺失/损坏/版本不识别 → **一律不删 + status=warn + 下轮重试**；`dr-index.json` 只作加速，可用 `list()`+sidecar 重建。
- 用例覆盖：DR-45（索引/sidecar 丢失/损坏不删，`dr.md:323`）、DR-46（月档引用的已删 blob 12 个月+7d 内不删，`:324`）、DR-28（恢复清单以 sidecar 引用集全覆盖校验，`:306`）。
- 0B 对齐：`attachments.md:302` 要求每次 DB 快照生成 `crm-<slot>.db.blobs.json`、只复制 `epoch>last_backup_epoch`、全部成功后再推进 `last_backup_epoch`；`dr.md:26/62/225` 同口径。sidecar 字段比 0B 多 `visibility`（非密钥/业务明文，且本轮检查清单明确列它），可接受；若要严格“0B 原文”，应在 0B/0C 同步该字段。
- **残留**：`dr.md:66` 仍写“sidecar/manifest 位于 age 加密的 tar 内且只在内存生成、不单独落明文”，与 `:59/:115`“落盘 0640 + 上传独立对象”直接矛盾。见 Finding 1（一般/高优先，1 句可修；若按 :66 实现会回退 F1）。

### F2 RPO/RTO 与附件积压：**关闭**（残留 2 条口径未闭环）

- `RPO_db` / `RPO_blob` 已拆分：`dr.md:181`；`RPO_db=15+(T_snap+T_archive_upload+J)/60`，`RPO_blob=15+drain/60`，`drain=backlog×8/BW_db`；20/25/2Mbps 示例、10GB/1GB/200GB drain 均已给。
- DB 归档先发布、blob 独立复制/pending：`dr.md:60`（先 put `.crmdr`，status `blob_pending`）、`:61`（blob 独立、可跨轮）、`:62`（**全部 blob 成功后才**写 `last_backup_epoch=E_snap`）、`:66`、`:225`；恢复降级见 `:166`（S6 后即启动、缺 blob 返回 404 `E_BLOB_PENDING`、`blob-fetch --missing` 补传、不因缺附件拒绝启动）。
- 数字复算见 §3：50MB@20Mbps 16.83min、@2Mbps 19.83min；10GB@20Mbps drain 66.67min→81.7min；1GB→21.7min；200GB@20Mbps 22.22h→22.5h；242.42Mbps→110min+10=120min；360Mbps→84.07min；404.04Mbps 串行→120min；44min 八段和；30×50MB=1.5GB、总 14.05GB、远端 238.4GB。全部与设计一致。
- 违约阈值：`dr.md:182` 首个失败/漏槽即 at-risk；`last_ok_age>RPO_db` 即 breach；45min 仅 critical；漏 1 slot 最坏 30min+上传。DR-21（`:299`）、DR-27（`:305`）、DR-47（`:325`）同步。
- **残留**：
  1. `dr.md:62`“失败不清理 staging”与 `:235`“未上传 staging ≥4 停新快照”未定义“未上传”口径；若含 blob_pending，10GB@20Mbps（66.7min > 4×15min）或首播 22.2h 会停新 DB 快照，与 `:182`“附件积压不推迟 RPO_db”矛盾；若不含，`scheduled_slot_tick` 的 `slots_keep=4`（`backup.rs:250-273`）会静默删掉 blob_pending 快照。见 Finding 2。
  2. `dr.md:161` S8 冒烟含“3 个附件抽样 hash”，但 `:164` 声明 200GB blob 下载与 44min 核心/smoke 并行；242.42Mbps 下 blob 需 110min，44min 时约 40% 完成，抽样未命中即触发“任一失败即回退”；且 `:170/:172` status/level 无 at-risk/breach 字段，`:182` 的 breach 无落盘/告警通道（漏槽无 unit failure，`OnFailure` 不触发）。见 Finding 3。

### F3 daily 业务日：**关闭**（实现机制待写）

- 目标改为 Asia/Shanghai 业务日 D 的 `daily/crm-<D>.db`：`dr.md:125`、`:336`；02:00 CST timer `:125`；存在则 `verify_backup`+skipped、缺失才创建；同日补跑/手工/跨日同规则；成功后本地 daily prune 到 1；`dr.md:19` D5 同口径。
- `--now` 注入：`dr.md:52`、`:174`。
- 用例：DR-16（`:293`，D 命名 + 本地 prune 到 1）、DR-16b（`:294`，补跑/手工同日/跨日，不生成下一 UTC 日）。
- **残留**：`dr.md:55` 仍以 `scheduled_slot_tick(...)` 生成快照，而该函数 daily 名用 UTC 日（`backup.rs:213`）；设计未写 `crm-dr daily` 如何绕过该函数的 daily 分支或改传 `business_date`，02:00 CST 会写 `crm-<D-1>.db`。见 Finding 4。

### F4 矩阵可执行性：**关闭（命令/证据齐全）**（落点有 1 条冲突）

- 50/50 行均为完整 `cargo test -p <crate> --test s9_dr <t>` 或 `bash scripts/s9_dr_drill.sh ...`；证据路径 50/50 为 `deliverables/evidence/s9-dr/...`；脚注 `dr.md:328` 给出 `server/tests/s9_dr.rs`（`-p crm-server`）与 `core/tests/s9_dr.rs`（`-p crm-core`，fake `DrBackend`，core 不依赖网络）；MinIO/sshd 前置 `scripts/s9_dr_test_env.sh`，`#[ignore]` 跳过且**不算通过**。
- S3/SFTP 测试在 server（DR-03/04/06/07/07b/41/42/48）；core 只测 key/archive/Manifest；与 `dr.md:273` 分工说明一致。
- **残留**：`dr.md:85` 只把 `age` 加到 server，但 DR-08~13（`:285-290`）用 `-p crm-core` 测 key/age/escrow；`dr.md:352` B4a 落点只列 `server/src/dr/`+`core/src/backup.rs`（清单扩展），未列 core 的 key/archive 模块；core 的 fake `DrBackend` 也要求 trait 在 core。另 B4a 验收含 DR-05/40（drill）与 DR-41/42/48（需 MinIO/sshd），但 `s9_dr_drill.sh`/`s9_dr_test_env.sh` 在 `dr.md:353` B4b。见 Finding 5。

### F5 双后端与沦陷边界：**关闭**（1 条措辞建议）

- SFTP：`dr.md:90` 先 `stat` 目标→存在比 sidecar sha→`ExistsSame/Conflict`；不存在唯一临时名+`rename`；**rename 后 stat+回读 sha**；优先 posix-rename，无扩展时单写者 flock（竞态为已知限制，DR-07b，`:284`）；`dr.md:92` 写旁车。
- MinIO IAM：`dr.md:100` `s3:ListBucket/ListBucketMultipartUploads` on 桶 ARN `arn:aws:s3:::crm-dr` + `s3:prefix=<instance>/*`；对象动作 on 对象 ARN；含 `s3:PutObject/GetObject/AbortMultipartUpload/ListMultipartUploadParts`；`dr-delete` 继承读/列 + 额外 `DeleteObject`（仅对象 ARN），单独 prune 服务；匿名全拒。
- 沦陷：`dr.md:200` 把“server 沦陷（备份凭据）”列入威胁模型；`dr-put` 无 Delete；prune 用独立 `dr-delete`；object-lock **不启用**（`:99`、`:132`，理由与版本化 7d 写明，不再是“可选”）；投毒“靠恢复双人复核+离线 identity，非密码学证明”如实写。
- 恢复双人复核：`dr.md:154`（S1 双人复核）、`:166`（key_fps/slot/清单）、`:342`（风险②）。
- **非阻断措辞建议**：`:90`“posix-rename 不带 OVERWRITE”不成立——OpenSSH `posix-rename@openssh.com` 即 `rename(2)`，会覆盖；设计已有“rename 后回读 + 单写者/竞态已知限制”（`:90`、`:342`），建议改为“rename 后回读校验 + 单写者”，不要宣称 no-overwrite；DR-07b 保持。

## 3. F2 算术复算（独立脚本，`verify2-arith.log`）

| 项 | 公式/输入 | 复算 | 设计值（`dr.md`） | 结论 |
|---|---|---|---|---|
| RPO_db @20Mbps | `15+(30+20+60)/60` | 16.83min | 16.83min（`:181`） | 一致 |
| RPO_db @2Mbps | `15+(30+200+60)/60` | 19.83min | 19.83min（`:181`） | 一致 |
| RPO_blob 10GB@20 | `15+(10e9×8/20e6)/60` | 81.67min | 81.7min（`:181`） | 一致 |
| RPO_blob 1GB@20 | `15+6.67` | 21.67min | 21.7min（`:181`） | 一致 |
| 首播 200GB@20 | `200e9×8/20e6` | 22.22h；+15min=22.47h | 22.2h→≈22.5h（`:181`） | 一致 |
| RTO 242.42Mbps | `200e9×8/242.42e6` | 110min；+10=120min | ≥242.42Mbps（`:164`） | 一致 |
| RTO 360Mbps | 74.07+10 | 84.07min | 84.07min（`:164`） | 一致 |
| 串行 404.04Mbps | 44+66+10 | 120min | 404.04Mbps（`:164`） | 一致 |
| 44min 八段 | 5+20+2+1+1+5+5+5 | 44min；120−44=76 | 44min/76min（`:162`） | 一致 |
| 容量 | 96×50+144×50+30×50+11×50 | 14.05GB；+224+0.35=238.4GB | 14.05/238.4GB（`:144-147`） | 一致 |

## 4. 源码抽查（10 处，`verify2-source.log`）

| # | 设计引用 | 实际 | 结论 |
|---|---|---|---|
| 1 | `backup.rs:86-102` `backup_to`、`:92` `VACUUM INTO`、`:96-100` 源/副本清单比较 | `:86`、`:92`、`:93-100` | 准确 |
| 2 | `backup.rs:105-114` `verify_backup`、`:118-151` `restore_to_path`、`:129-134` 目标已存在拒绝 | `:105`、`:118`、`:131`（另 `:959` 为测试同文案） | 准确 |
| 3 | `backup.rs:184-248` `scheduled_slot_tick`、`:213` daily UTC 日、`:250-274` `prune_backup_dir` | `:184`、`:213`、`:250-273` | 准确；daily UTC 与 F3 冲突真实存在 |
| 4 | `backup.rs:710+` WAL 页级增量 | `:710` `incremental_slot_tick` | 准确 |
| 5 | `http.rs:69-141` 路由、`:1345-1442` blob、`:1505-1510` admin 门禁 | `:69`、`:1345` upload、`:1421` download、`:1505` `is_admin` | 准确 |
| 6 | `foundation.rs:355-390` 错误码/HTTP | `:355` enum、`:380` `http_status`、`:438` `with_details` | 准确 |
| 7 | `crypto.rs:11-39` M、`:256-313` 恢复码封装 | `:11` struct、`:254` `RECOVERY_AAD="crm-car-recovery-v1"`、`:256`/`:284` wrap/unwrap | 准确；`dr.md:210` 用 `crm-car-dr-recovery-v1` 作域分离，措辞“复用 AAD 参数”略含糊，非缺陷 |
| 8 | `scripts/systemd/crm-backup.{service,timer}` 15min 页级增量 | timer `:6` `*:0/15`、`:8` `RandomizedDelaySec=300`；service `:15` `incremental-tick` | 准确；设计新 timer 显式 60s，理由成立 |
| 9 | `0001_init.sql:454-471` audit、`:534-548` change_log、`:577-602` device/session | `:454`、`:534`、`:577`/`:589` | 准确（`:589` session 在 602 内） |
| 10 | `attachments.md:302` sidecar、`:347-348` ATT-38/39、`:17` instance_id | `:302`、`:347-348`、`:17` D1 | 准确 |

`dr.md:45-116` 实际 DDL 从 `attachments.md:48` 开始（`§3.1` 标题/代码块起始差 3 行）；`dr.md:250-274` 实际到 `:273`。均不影响语义。

## 5. 回归：覆盖、矩阵、章节、卫生

### 5.1 覆盖（`dr.md:330`）

| 来源 | 矩阵 | 正/反 | 结论 |
|---|---|---|---|
| 0C-1 | DR-01/02/23/27/47 | 3/2 | ≥1+1 |
| 0C-2 | DR-03~07/07b/40/41/42/48 | 3/7 | ≥1+1 |
| 0C-3 | DR-08~14 | 2/5 | ≥1+1 |
| 0C-4 | DR-15/16/16b/17~22 | 6/3 | ≥1+1 |
| 0C-5 | DR-23~31/45/46 | 6/5 | ≥1+1 |
| 0C-6 | DR-32~39 | 1/7 | ≥1+1 |
| 0C-7 | 本表 | — | 矩阵本身 |
| CONTRACT B4-1 | DR-03~07/07b/48 | 3/4 | ≥1+1 |
| CONTRACT B4-2 | DR-01/02/15~17/23/27/47 | 6/2 | ≥1+1 |
| CONTRACT B4-3 | DR-08~14 | 2/5 | ≥1+1 |
| CONTRACT B4-4 | DR-23~31/05/40/45/46 | 7/6 | ≥1+1 |

TASKS 0C 六项与 0C-1~6 同文，落点一致；无漏项。

### 5.2 矩阵与篇幅

- 50 行 = 20 正 + 30 反；`待实现` 50/50；ID 唯一；每行 7 列（ID/正反/场景/预期/命令/证据/状态）。
- 9 章；356 行（≤400）。
- SUMMARY 的 356/50=20+30/`static ok=true checked=14` 与实测一致（`verify2-count.log`、`verify2-static.log`）。

### 5.3 新引入的矛盾检查

- **sidecar 与归档内 `blobs.json` 的关系**：`dr.md:66` 与 `:115` 矛盾（Finding 1）。其余一致：`blobs.json` 在 tar 内，sidecar 同内容另落盘/上传。
- **pending 与“完整备份”定义**：“完整归档”仅在 `:156` 出现；`last_ok_at`（`:170`）未定义是“DB 归档发布”还是“blob 全 ready”，`level` 无 breach/at-risk（Finding 3）。
- **object-lock 与 prune**：不矛盾——object-lock 明确不启用（`:99`、`:132`），删除靠 `dr-delete` 凭据分离 + 版本化 7d；prune 的 Delete 由独立服务加载。
- **RTO 与恢复步骤**：44min 八段和、+10min、242.42Mbps 一致；但 S8 附件抽样与 blob 110min 并行冲突（Finding 3）。
- **行号漂移**：仅 `attachments.md:45-116` 起始差 3 行、`backup.rs:250-274` 末行 ±1；关键行（`backup.rs:213`、`http.rs:1505`、`attachments.md:302/347-348`）准确。

### 5.4 卫生与交付

- `git status --short` 仅 `?? s9/design/dr.md`、`?? s9/evidence/0c/`；未改设计/代码/STATE/REVIEW.md；未 commit/tag。
- 证据无 identity/私钥/口令/明文密钥；`grep` 仅命中 `password_history` 文档词。
- 交付缺口：`s9/evidence/0c/CONTEXT.md` 仍未产出（0C 提示词要求；第 1 轮已记），`STATE.md`/commit/tag 按 SUMMARY 由父代理收口；不影响本设计内容评审，但 0C 单元交付要补。

## 6. 剩余 findings（5 条）

### Finding 1 [一般/高优先] `dr.md:66` 仍否定 sidecar 落盘/上传，与 F1 修复句直接矛盾

- 位置：`dr.md:66` vs `:59`、`:115`、`:56`。
- 影响：按 `:66`“sidecar/manifest … 只在内存生成、不单独落明文”实现，会不落盘/不上传 sidecar，prune 无 identity 不可读引用集，F1 回退到第 1 轮严重缺陷。
- 最小修复：把 `:66` 改为“manifest/blobs.json 在 age tar 内由内存生成；sidecar 另以 0640 元数据文件落盘并上传为独立对象（仅 content_hash/size/storage_key/key_id/epoch/visibility，无密钥/业务明文）”，与 `:115` 一致。

### Finding 2 [一般/高优先] “未上传 staging ≥4 停新快照”未定义口径，与“附件积压不推迟 RPO_db”冲突

- 位置：`dr.md:62`、`:235`、`:182`；`core/src/backup.rs:250-273`（`slots_keep=4` 会删旧 slot）。
- 影响：若把 blob_pending 快照计为“未上传”，10GB@20Mbps（66.7min>4×15min）或首播 22.2h 会停新 DB 快照，违反 `:182`；若不计入，`scheduled_slot_tick` 的 4-slot 环会静默删掉 blob_pending 快照，违反 `:62`“失败不清理”。
- 最小修复：把停新快照限定为“DB 归档未上传”计数；blob_pending 不阻塞 DB slot，重试从主库 `epoch>last_backup_epoch` 驱动（或独立 `crm-dr blob-fetch --all` 播种）；DR-20/DR-47 增加“10GB backlog 下 DB slot 不中断”断言。

### Finding 3 [一般] RTO 冒烟与 RPO 状态口径未闭环

- 位置：`dr.md:161`（S8 3 个附件抽样）、`:164`（200GB blob 与 44min 并行）、`:170/:172`（status/level 只有 ok|warn|critical）、`:182`（at-risk/breach）。
- 影响：242.42Mbps 下 blob 需 110min，44min 时约 40% 完成；若 S8 抽样未命中，触发“任一失败即回退”，与“核心 44min / RTO 120min”冲突。`last_ok_at` 未定义是 DB 发布还是全 blob ready；status 无 `breach/at-risk` 字段，漏槽无 unit failure，`OnFailure` 不触发。
- 最小修复：S8 只做 DB/元数据冒烟，附件 hash 抽样放到 blob 完成后或从已下载集合取；status 增 `rpo_state`/`last_full_ok_at`，定义 `last_ok_at`=DB 归档发布、`last_full_ok_at`=全 blob ready，breach 映射告警；DR-02/23/31 断言。

### Finding 4 [一般] daily 业务日 D 未写如何绕过 `scheduled_slot_tick` 的 UTC 命名

- 位置：`dr.md:125`/`:336`（目标 D）vs `:55`（仍调 `scheduled_slot_tick`）、`core/src/backup.rs:213`（daily 用 UTC `now.format("%Y%m%d")`）。
- 影响：02:00 CST（18:00Z D-1）调用该函数会写 `crm-<D-1>.db`，DR-16 的 `crm-<D>.db` 断言无法成立；补跑/手工路径同样偏一天。
- 最小修复：写明 `crm-dr daily` 不走该函数的 daily 分支（或新增 `business_date` 参数），B4a 落点补 `core/src/backup.rs` 的相应改动；DR-16/16b 断言 D≠UTC 日。

### Finding 5 [一般] core/server 依赖与测试落点冲突；B4a 验收依赖 B4b 脚本

- 位置：`dr.md:85`（age 只进 server）、`:273`（core 测 key/archive、fake `DrBackend`）、`:352-353`（B4a 落点/验收、B4b 脚本）、DR-08~13（`:285-290`）、DR-05（`:281`）。
- 影响：DR-08~13 用 `cargo test -p crm-core`，但 `core/Cargo.toml` 无 `age`，§9 B4a 落点也只有 `core/src/backup.rs`（清单扩展）；若 archive/key 在 `server/src/dr/`，core 无法测。B4a 验收含 DR-05/40（drill）与 DR-41/42/48（需 MinIO/sshd），但 `s9_dr_drill.sh`/`s9_dr_test_env.sh` 在 B4b。
- 最小修复：二选一并写死——archive/key 在 core 则 `core/Cargo.toml` 加 `age`、B4a 落点加 `core/src/dr/`（`DrBackend` trait 在 core）；在 server 则 DR-08~13 改 `-p crm-server`。把 `s9_dr_test_env.sh` 与 DR-05 的最小 drill 前移 B4a，或从 B4a 验收移除 DR-05/40~42/48。

## 7. 结论

- **PASS**：0C 设计可收口；B4 按 §9 落地；未测项保留。
- F1–F5 的规范结论均已关闭：F1 sidecar 落盘/上传/并集/不删/DR-45/46/28 齐；F2 RPO 拆分与全部数字复算一致、DB 先发布/blob pending/降级路径闭环；F3 D/verify+skip/补跑/prune=1/DR-16b/`--now` 齐；F4 命令与证据 50/50 可执行、脚注/前置齐；F5 stat/rename/回读/DR-07b/IAM/威胁模型/删除凭据/双人复核齐。
- §6 的 5 条为 B4a 首日必须落地的文档/落点修正，不改变 §3/§9 方案；Finding 1/2 优先。
- 未测项保留：`cargo`/`pnpm` 全量、真实 MinIO/SFTP/age、恢复演练、Web 横幅、`s9_dr_drill.sh`（B4a/B4b 才建）；`CONTEXT.md`、`STATE.md`、commit/tag 由父代理收口。
