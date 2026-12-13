# S9.0C 异地容灾 / 备份设计独立评审

- 评审者：`dr-verifier`（fresh、只读）；未与设计者共享上下文、未采信其摘要。
- 对象：`s9/design/dr.md`（346 行，9 章）、`s9/evidence/0c/SUMMARY.md`（35 行）。
- 基线：tag `s8.4d`（`c4a69d9`）；工作区 HEAD `82f2dc5`（`s9.0b`）。工作区仅新增 `s9/design/dr.md`、`s9/evidence/0c/`。
- 结论：**FAIL**（2 条严重、3 条一般；最小修复清单见 §6）。

## 1. 门禁与证据

| 命令 | 结果 | 证据 |
|---|---|---|
| `python3 scripts/static_check.py --repo .` | exit=0；`ok=true, checked=14, failures=[]` | `s9/evidence/0c/verify-static.log`（独立复跑） |
| `wc -l s9/design/dr.md s9/evidence/0c/SUMMARY.md` | 346 / 35；≤400、SUMMARY≤50 | `verify-count.log` §2 |
| `grep -c '^## ' s9/design/dr.md` | 9（固定 9 章齐全） | `verify-count.log` §2 |
| `awk` 按矩阵第 2/3/7 列统计 | 44 条 = **17 正 + 27 反**；状态 `待实现` 44/44；ID `DR-01`…`DR-44` 无重复、无缺失 | `verify-count.log` §3 |
| `git status --short` | 仅 `?? s9/design/dr.md`、`?? s9/evidence/0c/`；无禁改文件 | `verify-count.log` §1 |
| 源码行号抽查（12 处） | 见 §4；除 3 处 ±1 行/引用对象偏差外均准确 | `verify-count.log` §5 |
| 算术复核 | 见 §3、§5；RTO 分段和 44 正确，但 360Mbps 与 `+10min` 不自洽；RPO 未计附件字节积压 | `verify-count.log` §4 |

设计期未跑 `cargo`/`pnpm`、未起 MinIO/SFTP、未做恢复演练（按任务要求）；因此本评审只对设计文本、源码引用、计数与算术负责，不把“待实现”用例当作已通过。

## 2. 必查逐条结论

| # | 必查项 | 结论 | 依据 / 备注 |
|---|---|---|---|
| 1 | 0C 七项 + CONTRACT S9-B4 四条 + TASKS 0C 六项覆盖 | **通过** | §1 目标；§3.3/3.4 双后端+MinIO；§4.3 密钥/恢复码；§3.6/3.7 调度保留；§3.8 演练；§3.10/§5 监控重试；§7 矩阵；§8 RPO/RTO 边界。TASKS 0C 六项与 0C 1–6 同文，落点见 §3 覆盖表。 |
| 2 | 矩阵计数与每条需求正反例 | **部分通过** | 44=17+27 真实；0C 7 条与 CONTRACT 4 条每组均有 ≥1 正 + ≥1 反。**但**证据列只有 `s9_dr.rs::x`，未写 `-p crm-server` 还是 `-p crm-core`，且部分行把 server 侧 `DrBackend` 测试放在 `core/tests`；不可直接复制执行（F4）。 |
| 3 | 密钥模型 | **基本成立，2 处需修** | 服务器 DR 路径只需 `recipient`（`dr.md:207,212`）；identity 离线；M/B 独立；`master-key.escrow=age(M)` 闭环；恢复码封装 identity，丢失不可恢复（两者同失）。**但** D2（`:16`）“B/identity 丢失即不可恢复”与 §4.2（`:199`）“恢复码+identity 同时丢失才不可恢复”矛盾；轮换用 age 多接收者，但 header/status 只有单个 `dr_key_fp`（`:206`、`:169`），多接收者时无法核对全部指纹。不存在“服务器可解密自己旧快照”的矛盾：归档外层 age 只有离线 identity 能解；但服务器持有 M 与后端凭据，可删除/投毒未来归档（见 F5、建议）。 |
| 4 | 与 `backup.rs` 兼容、daily/15min | **部分通过** | `backup_to`/`verify_backup`/`restore_to_path`/`BackupManifest`/`scheduled_slot_tick` 行号基本准确（§4）。`scheduled_slot_tick` 的 daily 名用 UTC 日（`backup.rs:213`），与 02:00 CST 锚点确有不一致，§8-1 给了替代；但替代在**补跑/手工 daily**时会把目标算成下一 UTC 日，且 `backup_to` 拒绝已存在目标（`backup.rs:69-75`），同日重跑不幂等（F3）。15min slot 的幂等/漏槽/时钟回退可落地；但归档字节含 age 随机数与 `created_at`，同 slot 重跑不可能“同 sha”，§3.1 的“header/sha 一致”与 §5.1 的“内容不同 warn+skip”需统一（建议）。 |
| 5 | 与 0B 一致、ATT-38/39、内部附件 | **部分失败** | `blob_epoch=E_snap`、`last_backup_epoch` 后置、只传 `epoch>last`、7d 宽限、恢复后先同步 epoch、ATT-38/39→DR-28/29 均对齐；内部附件只复制密文字节、`blobs.json` 不含 CEK/明文。**但** 0B 要求每次快照生成 `crm-<slot>.db.blobs.json`（`attachments.md:302`）并请 0C 量化“附件字节滞后”；0C 只在 tar 内内存生成 `blobs.json`，未落 0B 的 sidecar，也未量化附件积压对 RPO 的影响（F1/F2）。`attachments.md:347-348` 才是 ATT-38/39，D12 的 `:262,302` 引用对象不准（建议）。 |
| 6 | 后端（DrBackend / S3 / SFTP / MinIO） | **部分失败** | 5 方法覆盖幂等/列举/删除；S3（`object_store 0.11`）+ SFTP（`ssh2 0.9`）主选/回退、系统包、TLS、known_hosts、B4a 编译门禁均具体；MinIO 自建含容量/桶策略/监控。**但** SFTP 的 `WRITE|CREATE|EXCL`+临时名+`rename` 不能保证“目标不覆盖”（POSIX rename 覆盖）；MinIO 策略把 `s3:ListBucket` 放在对象 ARN，实际 ListBucket 需桶 ARN + prefix 条件，导致 `list()`/prune 403；S3/SFTP 契约测试如何起真实服务未写（F5、建议）。 |
| 7 | 调度 / 保留 / 容量 / 误删 | **部分失败** | 15min×96、hourly 168h、daily 30、monthly 12、失败不删旧、本地 4 slot staging、只补当前 slot 均可落地；容量 96/144/23/11 的算术基本对。**但** daily 30 与容量表 23×50MB 不自洽（应为 1.5GB，总量 14.05GB 而非 13.7GB）；最严重的是远端 prune 的“无保留 manifest 引用”没有可用的引用集：manifest 在 age 密文内、服务器无 identity，`data/dr-index.json` 又只记录对象/层级且称可由 `list()` 重建——`list()` 无法恢复 blob 引用，可能误删仍被旧归档引用的 blob（F1）。 |
| 8 | RPO / RTO | **失败** | 8 段和 44min 正确，120min 缓冲 76min 正确；但 `T=200GB×8/BW+10min` 与“360Mbps、76min 传 1600Gbit”不自洽：按 76min 为 350.88Mbps，按 66min（再扣 10min）需 404.04Mbps，360Mbps 下 74.07+10=84.07min；若与 44min 核心串行则 128.07min。RPO 公式只算 50MB 归档，未算附件字节：step 7 先复制 blobs、step 8 才发布归档（`dr.md:61-62`），新附件积压会**同时推迟 DB 归档的远端可见时间**；0B 明确要求 0C 量化该差距。首次 200GB 播种在建议的 20Mbps 备份上行下需约 22.2h，设计未提；RPO 违约判定写成“连续 3 次失败（45min）”，而 15min 目标在第一个失败 slot 后即已超限；公式示例还漏了 `T_snap<30s` 与 timer 抖动 ≤60s（20Mbps 应为 15.83min，不是 15.3min）。降级/不达标说明本身清楚。 |
| 9 | 失败/重试/错误契约 | **通过（有建议）** | flock、同 slot 幂等、3 次 1/5/30s 退避、403 不重试、部分失败下轮重传、校验失败不发布、`<1GB` 预检、密钥缺失均有；只用既有 `ErrorCode`（`foundation.rs:355-390`）与 `details.reason`，无 400、无新顶层码，CLI 0/2/3/4 清楚。建议补：桶容量如何通过 `DrBackend` 读取、运行中磁盘满的中途 abort、本地 staging 超 4 份的“停传”机制（当前 `prune_backup_dir` 只会删到 4，不会停）。 |
| 10 | 安全 | **部分通过** | 公钥/identity/恢复码不进服务器/仓库/证据；status 只有指纹；SFTP known_hosts、S3 TLS、桶最小权限、admin-only、journald/status 白名单均写到。**但** 删除审计只在 journald/status（D10 不写 E19），旧归档/对象删除无持久审计；归档无签名，沦陷服务器可投毒未来归档；§4.2 只写了 server 沦陷“不能解旧档”，未写同一台 server 持有后端凭据 + `DeleteObject`、object-lock 又是可选，因而可删除/覆盖备份（F5）。 |
| 11 | 迁移/回滚 | **通过** | 默认零迁移，不产出 `0006`；`BackupManifest` 只加 serde 默认字段；B4 前于 B2 时降级为 DB-only；回滚 `systemctl disable --now` + 保留远端对象可执行，不碰 `0005`。 |
| 12 | 卫生 / SUMMARY | **通过（交付有缺口）** | 仅两个新路径，无禁改；SUMMARY 的 346 行、44=17+27、9 章、`static ok=true checked=14` 与实测一致；`REVIEW.md` 由本评审新增。**缺口**：`s9/evidence/0c/CONTEXT.md` 未产出（0C 提示词要求）；`s9/STATE.md` 未更新、未 commit/tag（SUMMARY 自述由父代理收口，属实）。未见引用 `crm-car-design/`，但只读评审无法证明“未读”。 |

## 3. 覆盖表与矩阵

### 3.1 覆盖（0C 七项 / CONTRACT 四条 / TASKS 六项）

| 来源 | 要求 | 章节 | 矩阵 | 正/反 |
|---|---|---|---|---|
| 0C-1 | RPO 15min/RTO 2h、B 档、加密异地 | §1、§3.8、§3.10 | DR-01/02/23/27 | 01 正、02/27 反、23 正 |
| 0C-2 | S3 兼容 + SFTP + MinIO 自建 | §3.3、§3.4 | DR-03/04/05/06/07/40/41/42 | 03/04/05 正；06/07/40/41/42 反 |
| 0C-3 | 客户端加密、密钥分离、离线保管/恢复码 | §4.3 | DR-08/09/10/11/12/13/14 | 08/11 正；09/10/12/13/14 反 |
| 0C-4 | 15min/daily/保留/完整性 | §3.6、§3.7 | DR-15/16/17/18/19/20/21/22 | 15/16/17/20/21 正；18/19/22 反 |
| 0C-5 | 干净主机、DB+附件、清单、RTO 计时 | §3.8 | DR-23/24/25/26/27/28/29/30/31 | 23/26/28/30/31 正；24/25/27/29 反 |
| 0C-6 | 监控/告警/重试、RPO/RTO 边界与不达标 | §3.10、§5 | DR-32/33/34/35/36/37/38/39 | 32 正；33–39 反 |
| 0C-7 | 验收矩阵 | §7 | 本表 | — |
| CONTRACT B4-1 | S3+SFTP 双后端 | §3.3 | DR-03~07、40–42 | 有正有反 |
| CONTRACT B4-2 | RPO/RTO + 15min/daily/保留 | §3.6/§3.8/§3.10 | DR-01/02/15–17/23/27 | 有正有反 |
| CONTRACT B4-3 | 密钥/主密钥分离、离线保管/恢复码 | §4.3 | DR-08~14 | 有正有反 |
| CONTRACT B4-4 | 季度演练 + MinIO 自建 | §3.4/§3.8/§9 | DR-23~31、05/40 | 有正有反 |
| TASKS 0C | 与 0C 1–6 同文 | 同上 | 同上 | 同上 |

“MinIO 自建”“密钥离线保管/恢复码”“RPO/RTO 边界”三项均未漏；`0C` 与 `TASKS` 的 6 条是同一组要求，覆盖表按 7 条拆分不构成漏项。

### 3.2 矩阵独立计数（不读预期文本）

- 行数：44；ID `DR-01`…`DR-44` 连续、无重复。
- 极性：**正 17 / 反 27**；状态：**待实现 44**。
- 0C 每组均有 ≥1 正 + ≥1 反（见上表）；CONTRACT 四组同样满足。
- 与 SUMMARY 第 4 行“44 条 = 17 正 + 27 反，全部待实现”一致。
- 注意：矩阵没有“需求 ID”列，只有 §7 末尾一行覆盖映射；若要求逐条需求可追溯，建议把“来源（0C-n/B4-n）”做成列（建议，不阻塞）。

## 4. 源码抽查表（≥6 处）

| # | 设计引用 | 实际 | 结论 |
|---|---|---|---|
| 1 | `core/src/backup.rs:86-102` `backup_to`、`:92` `VACUUM INTO`、`:96-100` 源/副本清单比较 | `:86` 函数、`:92` VACUUM INTO、`:96-100` 比较 | 准确 |
| 2 | `:105-114` `verify_backup`、`:118-151` `restore_to_path`、`:129-134` 目标已存在拒绝 | `:105-114`；`:118-151`；`:129-134` | 准确 |
| 3 | `:184-248` `scheduled_slot_tick`、`:216-226` daily 分支、`:250+` `prune_backup_dir` | `:184` 函数、`:213` daily 路径 `%Y%m%d`（UTC）、`:216-226` daily 分支、`:250` prune | 准确；daily 用 UTC 日，与 §8-1 所述冲突真实存在 |
| 4 | `:710+` WAL 页级增量 | `:710` `incremental_slot_tick` | 准确 |
| 5 | `core/src/crypto.rs:11-39` M、`:256-313` 恢复码封装 M | `:11` struct、`:15` generate、`:35-37` pragma、`:41-45` Debug；`:256-282` wrap、`:254` AAD、`:284-313` unwrap | 准确；`41-45` Debug 未含在 `11-39`，不影响语义 |
| 6 | `server/src/bin/crm-backup.rs:26-172` 7 子命令、`:20-23` 所有错误 exit 2 | `:26-172`、`:20-23` | 准确 |
| 7 | `server/src/http.rs:69-141` 业务路由、`:1345-1442` blob、`:1497-1512` admin 门禁 | `:69` router、`:140-141` `with_state`；`:1345` upload、`:1421` download、`:1442` download 结束；`:1497-1523`、`:1505-1510` admin | 准确（admin 函数到 1523，门禁在 1505-1510） |
| 8 | `migrations/0001_init.sql:454-471` audit、`:459` restore、`:534-548` change_log、`:577-610` device/session | 均准确；`:577-602` 是 device/session，`:604-610` 已是 password_history | 基本准确（`577-610` 多含 password_history 6 行） |
| 9 | `core/src/foundation.rs:355-390` 错误码/HTTP、`details` | `:355` enum、`:380-390` http_status、`:393-399` details、`:438-441` with_details | 准确 |
| 10 | `specs/施工手册.md:150` VACUUM INTO + 恢复校验 | `:150` 原文一致 | 准确 |
| 11 | `scripts/systemd/crm-backup.{service,timer}` 已有 15min 页级增量 | timer `:6` `*:0/15`、`:8` `RandomizedDelaySec=300`；service `incremental-tick … --slot-minutes 15` | 准确；现有抖动 300s，设计 §3.6 说“抖动 ≤60s”，新 timer 需显式配置 |
| 12 | `attachments.md:45-116` 0005 DDL、`:262` epoch、`:302` 备份兼容；D12 的 ATT-38/39 | `:45-116` DDL 一致；`:262`/`:302` 内容相关；ATT-38/39 实际在 `:347-348` | D12 的 `:262,302` 不是 ATT-38/39 的行号，属引用对象偏差 |

`requirements/需求想法细节.txt` 的 `:49`（admin 含备份）、`:91`（M12 不做异地容灾）、`:200`（M12 CRUDF）、`:316`（RPO≤24h/RTO≤4h）、`:318`（恢复后校验）、`:335`（K1 备份只存相对根+清单）、`:618`（200MB/200GB）均核对一致；`s9/STATE.md:20`、`EXECUTION-CONTRACT.md:24` 也一致。

## 5. Findings（最多 5 条）

### F1 [严重] 远端 blob 的“保留 manifest 引用集”不可用，prune 可能误删旧归档仍引用的对象

- 位置：`dr.md:20`（D6“无保留 manifest 引用”）、`:61-63`（先复制 blobs、后发布归档、最后推进 epoch）、`:115`（`blobs.json` 在 tar 内、内存生成）、`:118`（对象键）、`:130-134`（GFS prune、`dr-index.json`、不可变/宽限）。
- 证据/推理：
  - 归档的 `manifest`/`blobs.json` 在 age 密文内（`:111-115`）；服务器按 D2 没有 identity（`:212`），**不能**在 prune 时读取“保留归档引用了哪些 blob”。
  - 唯一的本地记录 `data/dr-index.json` 只写“对象/层级/tombstone”（`:132`），且明文说“丢失可由 `list()` 重建”；`list()` 只能列出对象键，**不能**重建每个归档的 blob 引用集。若索引丢失/损坏后按“无引用”处理，就会删除仍被保留归档引用的 blob；即使不删，设计也未定义保守策略。
  - 这与 0B 的明确接口不一致：0B §6.6 要求每次 DB 快照生成 `crm-<slot>.db.blobs.json`（`attachments.md:302`）；0C 没有采用/落盘该 sidecar。
  - 触发场景：归档 A（月档，保留 12 个月）引用 blob H；附件在 2 个月后删除，0B 本地 GC 清掉本地 H，但远端 H 仍在；若 `dr-index.json` 在第 13 个月丢失并按 `list()` 重建，prune 无法知道 A 引用 H。若实现“无引用即删”，A 的恢复清单将缺 H；若实现“未知即不删”，容量会泄漏且没有可执行的回收路径。
- 最小修复：
  1. 按 0B `attachments.md:302` 落盘 `crm-<slot>.db.blobs.json`（只含 `content_hash/size/storage_key/key_id/epoch/visibility`，无密钥/明文），与本地快照原子写；同时上传为独立小对象 `<instance>/manifests/<archive_id>.json`（与 `.crmdr` 同 key 前缀），或维护可备份的 append-only 引用索引。
  2. `crm-dr prune` 的删除条件改为“该 hash 不在**任何保留归档**的 manifest 中”；索引/清单缺失、损坏、版本不识别时**一律不删**，status=`warn`，下轮重试。
  3. 补用例：DR-45“索引丢失/损坏 → 不删任何 blob/归档”；DR-46“月档引用的已删附件 blob 在 12 个月+7d 内不被删，过期后可删”；DR-28/29 的恢复清单必须覆盖 blob 引用集。

### F2 [严重] RPO/RTO 的关键数字不自洽，附件积压会推迟 DB 归档，15min RPO 不诚实

- 位置：`dr.md:61-62`（step 7 复制 blobs、step 8 才发布归档）、`:149`（上行建议 20/25Mbps）、`:157-165`（200GB/360Mbps 与 `+10min`）、`:169-180`（RPO 公式、45min 违约）、`:236`（只补当前 slot）、`:328`（RPO 边界）。
- 证据（`verify-count.log` §4）：
  - `200GB×8=1.6e12 bit`；76min（120−44）需 **350.88Mbps**；若按 `+10min` 再扣，66min 需 **404.04Mbps**；360Mbps 下传输 **74.07min**，`+10min=84.07min`，若再串 44min 核心为 **128.07min > 120min**。设计写“≥360Mbps”与自己的公式/预算不一致；需么改 404Mbps（串行含 10min），么明确 blob 下载与核心恢复并发（则 110min 需 **242.42Mbps**），不能三套口径并存。
  - RPO 公式只算 `50MB` 归档；step 7 先把**所有** `epoch>last` 的新 blob 复制完，step 8 才发布归档。新附件积压时，DB 快照的远端可见时间被附件复制阻塞：10GB 新附件 @20Mbps 增加 **66.7min**，1GB 增加 **6.7min**；首次 200GB 播种 @20Mbps 约 **22.2h**。0B `attachments.md:302` 明确要求 0C 量化该“字节滞后”，dr.md 没有。
  - 20Mbps 示例应为 `15 + (20s + T_snap 30s)/60 = 15.83min`，写 15.3min 漏了 `T_snap`；timer 抖动 ≤60s 也未计。连续 3 次失败（45min）才宣布 RPO 违约过晚：第一个失败 slot 之后 RPO 已超 15min；漏一个 slot（只补当前）最坏 RPO≈30min，设计未写。
- 最小修复：
  1. 拆成 `RPO_db` 与 `RPO_blob`：`RPO_db=15+(T_snap+T_archive_upload)/60`；`RPO_blob=15+T_blob_backlog`，并在 status/index 增加 `blob_backlog_bytes/oldest_epoch/estimated_drain_secs`；当 `blob_backlog > BW×15min` 时 `warn`，超过 1 个 slot 即 `critical`。
  2. 明确“归档发布是否被 blob 复制阻塞”：若保持“发布前所有被引用 blob 已上传”，必须写“附件 RPO 不是 15min，初始播种/大附件窗口不达标”；若要 DB RPO 15min，则先发布归档并标 `blob_state=pending`（恢复降级），或把 blob 复制改为独立的持续复制器，不与归档发布串行。
  3. 统一 RTO 数字：`T=200GB×8/BW+10min`、44min 核心、并发/串行假设三者只保留一套；据此改 §3.8、§8“不达标判定”、DR-27；补一条算术断言（脚本）防回归。
  4. RPO 违约阈值改为“最近成功 > 15min + 上传 + 抖动即 at-risk/breach”；45min 只保留为 critical；补 `T_snap`/jitter；补 DR-21 的 RPO 断言（漏 1 slot → 最坏 30min+上传）。
  5. 明确 20/25Mbps 是**备份上行**，360/404Mbps 是**恢复下载**，两条链路分别验收；首次播种单独写窗口。

### F3 [一般] 02:00 CST daily 的 §8-1 兜底在补跑/手工执行时不闭环，且同日重跑不幂等

- 位置：`dr.md:126`（02:00 CST timer）、`:131`（daily 复用 `backup_to` 直接写 `daily/`）、`:135`（`Persistent=true` 只补当日一次）、`:326`（§8-1“预生成下一 UTC 日”）；对照 `core/src/backup.rs:213`（daily 名用 UTC `now`）、`:216-226`（daily 分支）、`:69-75`（`backup_to` 拒绝已存在目标）。
- 证据/推理：
  - 正常 02:00 CST D（18:00Z D-1）时“下一 UTC 日”=D，写 `crm-D.db`，首槽（08:00 CST D）看到存在，逻辑成立。
  - 但 `Persistent=true` 补跑在 10:00 CST D（02:00Z D）时，“下一 UTC 日”=D+1，会写 `crm-D+1.db`；同时 slot tick 因 `crm-D.db` 缺失会自己建 `crm-D.db`。到 02:00 CST D+1 再跑时目标 `crm-D+1.db` 已存在，`backup_to` 的 `validate_target` 直接报错（或按“跳过”则当日没有 02:00 的 daily）。手工 `backup --kind daily` 同样没有定义目标日。
  - §8-1 只覆盖“正常 02:00 + 首槽跳过”，没有覆盖补跑、手工、同日重跑；DR-16 只测正常路径。
- 最小修复：把目标日定义为 **Asia/Shanghai 业务日 D**（在 02:00 锚点它恰好等于 `crm-D.db` 的 UTC 日期），daily 命令写 `daily/crm-<D>.db`；目标已存在 → `verify_backup` + `skipped`（不要直接 `backup_to`）；目标缺失 → 创建；不再预生成“下一 UTC 日”。补 DR-16b“02:00 补跑/手工同日重跑/跨日”用例；补 daily 本地 `prune` 到 1 的路径。

### F4 [一般] 矩阵证据命令不可直接执行：crate/路径/证据路径不具体

- 位置：`dr.md:271`（两条 `cargo test -p … --test s9_dr`，但未说明每行属于哪条）、`:275-318`（大多数行只写 `s9_dr.rs::x`）、`:342-344`（B4a/B4b 代码落点 `server/src/dr/`、`core/src/backup.rs`）；对照 `design/README.md:22`（用例 ID+命令+证据路径）、`attachments.md:364`（0B 的完整路径/命令约定）。
- 证据/问题：
  - `DR-01` 写 `core/tests/s9_dr.rs::dr_slot_ok`，`DR-03/04` 写 `s9_dr.rs::dr_s3_roundtrip`/`dr_sftp_roundtrip`，但 `DrBackend`/S3/SFTP/`crm-dr` 按 §9 在 `server/src/dr/` 与 `server/src/bin/crm-dr.rs`；`core` 测试无法调用 server 的 `DrBackend`（K2 也不该让 core 依赖网络后端）。这些行到底跑 `-p crm-server` 还是 `-p crm-core` 未定，复制执行会失败。
  - 证据列只到测试名；没有每行 `s9/evidence/0c/` 或 `deliverables/evidence/s9-dr/` 路径，也没有说明 MinIO/SFTP 测试如何起服务/跳过（`s9_dr_drill.sh` 也不在仓库）。
- 最小修复：照 `attachments.md:364` 加矩阵脚注：“`s9_dr.rs::x` = `server/tests/s9_dr.rs::x`（`cargo test -p crm-server --test s9_dr x`）；`core/tests/s9_dr.rs::y` = `cargo test -p crm-core --test s9_dr y`”；把 `dr_slot_ok`/`dr_keygen_fp` 等移到实际代码所在 crate，或明确 core 用 fake backend；每行补证据路径（设计期 `s9/evidence/0c/`、实现期 `deliverables/evidence/s9-dr/`）；MinIO/SFTP 测试用 `#[ignore]`/环境变量/`s9_dr_drill.sh` 的启动前置写明。

### F5 [一般] 双后端“put_if_absent”和最小权限声明与可执行实现不符；server 沦陷的删除/投毒边界不清

- 位置：`dr.md:91`（SFTP `OpenFlags::WRITE|CREATE|EXCL` + 临时名 + `rename`）、`:100`（MinIO 专用用户策略）、`:93`（同一组契约测试）、`:100`（object-lock 可选）、`:192-201`（威胁模型）、`:197`（目标可删对象）。
- 证据/问题：
  - SFTP：`EXCL` 只作用于**临时名**；随后 `rename` 到目标名时，POSIX/OpenSSH rename 默认**覆盖**已存在目标。若目标 key 已存在（重试、并发、旧档），不能保证“同 key 不同 sha → Conflict/绝不覆盖”；与 `:82` 的 `put_if_absent` 语义和 DR-07 冲突。设计自述“SFTP rename 原子性需实测”（`:332`），但没有给出不覆盖的实现/测试。
  - MinIO IAM：`s3:ListBucket` 作用在**桶 ARN**（`arn:aws:s3:::crm-dr`）+ `s3:prefix` 条件；设计写成与 Put/Get/Delete 同一对象前缀 `arn:aws:s3:::crm-dr/<instance>/*`（`:100`），`list()`/prune 会 403。`s3:AbortMultipartUpload` 在对象 ARN 上是对的，但 `ListBucket` 不是。
  - server 沦陷：`:198` 只说“攻击者不能解旧档”，但同一台 server 若持有 S3/SFTP 凭据（`:216`）和 `s3:DeleteObject`，可删除/替换备份；object-lock 只是“可选”（`:100`），且应用需要 DeleteObject 才能 prune。设计没有把“server 沦陷 → 可删除/投毒未来归档”写进威胁模型，也没有 COMPLIANCE object-lock 或独立删除凭据的选项。
- 最小修复：
  1. SFTP `put_if_absent` 先 `stat` 目标：存在则比 sidecar sha → `ExistsSame`/`Conflict`；不存在则唯一临时名 + rename，**rename 后再 stat + 回读 sha**；若协议无 no-replace 原语，明确“存在竞态”并加锁文件/单写者假设，补 DR-07b（目标已存在不同内容）与 DR-04 的 rename 实测。
  2. IAM 拆成两条 statement：`ListBucket` on `arn:aws:s3:::crm-dr`（`s3:prefix` 条件 `<instance>/*`），对象动作 on `arn:aws:s3:::crm-dr/<instance>/*`；补 `s3:ListBucketMultipartUploads`/`AbortMultipartUpload` 所需权限；DR-05 断言匿名/越权/`list()` 三种路径。
  3. 威胁模型补“server 沦陷可删除/投毒远端归档（凭据 + DeleteObject）”；明确 object-lock=COMPLIANCE（而非可选）或把 DeleteObject 从应用凭据移除、另设管理员删除凭据；归档加签名（identity 对 header+db_sha 签名）或恢复时双人复核；DR-14 扫描范围加“server 凭据被用于删除”的演练。

## 6. 剩余建议（不阻塞，但 B4 前应写入设计）

- **容量 23 vs 30**：D6 说 daily×30，§3.7 只算 23 天（8–30d），漏了第 1–7 天的 7 个 daily 对象；按 30 天应为 `30×50MB=1.5GB`，DB 合计 **14.05GB**、远端 **≈238.4GB**（不是 13.7/238）。256GB 仍够，但数字应一致；或明确“前 7 天 daily 被 hourly 覆盖而删除”，并写进保留算法。
- **D2 与恢复码**：`:16` 的“B/identity 丢失即不可恢复”应改为“identity **与**恢复码同时丢失才不可恢复；仅 identity 丢失可用恢复码重建”；否则与 §4.2/§4.3 `:199` 矛盾。
- **删除审计**：prune 删除归档/blob 只在 journald+status+`dr-index.json`（`:130`），D10 又不写 E19；建议对 prune 写 E19 `delete`（actor=system/admin，entity=dr_archive/dr_blob）或 append-only tombstone 文件，否则“删除审计”只有可被轮转的 journald。
- **归档投毒**：archive 没有 identity 签名；持 recipient 的沦陷 server 可生成任意合法 age 归档。建议 header+`db_sha256`+`blob_manifest_sha256` 用 identity 签名，恢复时验签（或明确“恢复必须双人复核”）。
- **本地 staging 停传**：`:235` 说“最多留 4 份，超出即停传并 critical”，但 `scheduled_slot_tick` 的 `prune_backup_dir` 只会删到 4（`backup.rs:250-274`），没有“停”的实现；后端长期不可用时会每 15min 丢一个未上传本地快照。建议 crm-dr 在 `consecutive_failures>=4` 时停止新快照或保留 8 份，并写进 §5.2。
- **daily 本地 prune**：daily 走 `backup_to` 直写（`:131`），没有调用 `prune_backup_dir`，本地 daily 会累积；补一条 daily 写后 prune 到 1 的路径。
- **`--now`/Clock**：GFS/DR-16/17/21/33 需要日期注入；`crm-dr` 的 CLI 列表（`:173`）没有 `--now`，建议像 `crm-backup tick --now` 一样支持（测试专用）或走 Clock 端口。
- **restore 的 E19 顺序**：`:266` 说恢复/演练写 E19 `action=restore`；若写入被恢复的库，会改变 `audit_seq`/清单。建议先 `verify_backup` 清单比对，再对生产库写 restore 审计，或写到旁路审计。
- **归档幂等语义**：`.crmdr` 含 age 随机数与 `created_at`，同 slot 重跑不可能“同 sha”；`:54` 的“header/sha 一致→skipped”与 `:224` 的“内容不同→warn+skip”统一为“存在即不覆盖；sha 仅用于诊断”。
- **“无 Identity 加载点”**：`:207` 说服务器代码无 Identity 加载点，但同一个 `crm-dr` 二进制含 `restore/verify --identity`（`:212`）；建议改成“服务器常驻进程不加载 identity；CLI 仅在管理员显式 `--identity` 时读取”，避免自相矛盾。
- **测试环境**：S3/SFTP 契约测试需要 MinIO/sshd；设计没有写如何 provision、如何在 CI 跳过、如何清理桶。建议 `scripts/s9_dr_test_env.sh` + `#[ignore]` + 明确“无服务时跳过不算通过”。
- **交付缺口**：`s9/evidence/0c/CONTEXT.md` 未产出（`prompts/units/0c.md:25`）；`s9/STATE.md` 未更新、未 commit/tag（SUMMARY:30-32 自述）。由父代理收口时补，不影响本设计内容评审，但 0C 单元交付不算完整。

## 7. 结论与最小修复清单（FAIL）

设计覆盖面、章节结构、密钥分离、S3/SFTP/MinIO 细节、flock/重试/错误契约、迁移回滚都达到可进入 B4 的基础；但以下两项是**数据可恢复性/核心 RPO-RTO 承诺**级问题，必须先改再复审：

1. **修 F1**：落盘/上传每归档的 `blobs.json` 引用清单（按 0B `attachments.md:302`），prune 以“所有保留归档的引用并集”为准；清单/索引缺失时一律不删；补 DR-45/46。
2. **修 F2**：拆 `RPO_db`/`RPO_blob` 并量化附件积压；明确归档发布是否被 blob 复制阻塞；统一 200GB/44min/+10min/360Mbps 为一套算术（404 或 242Mbps，写清串行/并发）；RPO 违约改为首个失败 slot；补 `T_snap`/抖动/漏 slot；首次播种单独写窗口。
3. **修 F3**：daily 目标改用 Asia/Shanghai 业务日 D，存在则 `verify_backup`+skip，补跑/手工/同日重跑定义；补 DR-16b。
4. **修 F4**：矩阵每行写完整 `cargo test -p <crate> --test s9_dr <test>` + 证据路径；测试放到实际代码 crate；补 0B 式脚注。
5. **修 F5**：SFTP 先 stat/后 rename 后校验，保证不覆盖；MinIO IAM 拆桶 ARN 的 ListBucket 与对象 ARN 的 Put/Get/Delete；威胁模型补 server 沦陷可删/投毒，object-lock/删除凭据二选一写死。

F1/F2 修复并补用例后可复审；F3–F5 可同轮修。修复前不要把 0C 标记 PASS，也不要进入 B4。
