# S9.0C 第 2 轮复核 delta（收口润色）

- 复核者：`dr-verifier-r2`（只读、fresh 视角）；只核对本轮 ①–⑥ 的 delta，不重做全量评审。
- 对象：`s9/design/dr.md`（仍 356 行/9 章/矩阵 50=20 正+30 反）；证据：`s9/evidence/0c/verify2-delta.log`。
- 基线：`git status` 仅 `?? s9/design/dr.md`、`?? s9/evidence/0c/`；`static_check` exit=0、`ok=true, checked=14`；未改设计/STATE/REVIEW-round2、未 commit/tag。
- 结论：**DELTA PASS**。①–⑥ 均已改到，未引入新的口径/矩阵矛盾；剩 3 处实现落点/措辞需 B4a 首日补（不影响 §3/§9 方案）。

## 1. 逐条 delta

| # | 当前文本 | 结论 | 依据/残留 |
|---|---|---|---|
| ① | `:66` 改为“manifest/blobs.json 在 tar/内存生成；sidecar **另落盘 0640 并上传独立对象**；只含 hash/size/storage_key/key_id/epoch/visibility，不含业务明文/密钥/CEK” | **PASS** | 与 `:59`（put sidecar 小对象）、`:115`（原子写 0640 + 上传独立对象 + 同内容副本进 tar）一致；原 F1 矛盾消除。 |
| ② | `:235` 只计“DB 归档尚未上传成功的本地份数 ≥4”，停建新 DB 快照；`prune_backup_dir` 不得静默删 pending；blob 重试由主库 `epoch>last` 独立驱动；`:62` step 10 增“prune（跳过 pending 归档）” | **PASS（附落点）** | 计数口径已从“staging”收窄到“DB 未上传”，blob 积压不占计数/不阻塞 DB slot，10GB/66.7min 与首播 22.2h 不再触发停新快照；`prune` 跳过 pending 的语义已写。**落点**：`prune_backup_dir` 仍是 private 且无 pending 参数（`core/src/backup.rs:250`），step 3 仍经 `scheduled_slot_tick` 调用它；“禁止静默删除 pending”目前是文字保证，需加 protected 集合/参数（见 §3-1）。 |
| ③ | `:161` S8 改为“登录、列表、审计序号、清单（DB/元数据）”，明确“不要求附件 hash 在 2h 内可读”；`:170` status 增 `last_full_ok_at`、`rpo_state∈{ok,at_risk,breach}`；`:182` 首败/漏槽 at_risk、`last_ok_age>RPO_db` breach；`:309` DR-31 同步为 DB/元数据、不要求附件 hash | **PASS（附语义）** | 与 44min 核心/120min RTO 一致：2h 内不承诺附件 hash；rpo_state 阈值落盘。**语义**：`last_ok_at` 的更新时机仍未写死（应为 DB 归档发布）；`last_full_ok_at` 写“由 daily 成功更新”，未写 daily 成功是否要求 `blob_pending=false`（见 §3-2）。 |
| ④ | `:125`/`:336` daily **绕过** `scheduled_slot_tick` 的 UTC daily 分支，直接 `backup_to`；D=Asia/Shanghai 业务日，目标 `daily/crm-<D>.db`（不得落 D-1）；存在 `verify_backup`+skipped、缺失才创建；同日补跑/手工/跨日同规则；`--now` `:174`；DR-16b `:294` 断言“绕过 UTC、不得落 D-1” | **PASS（附落点）** | 业务日与补跑/手工闭环；首槽（00:00Z D）仍能命中 daily 分支（其 UTC 日=D）。**落点**：绕过 `scheduled_slot_tick` 后，“成功后本地 daily prune 到 1”没有公开入口——`prune_backup_dir` 是 private，原唯一调用者正是被绕过的函数（见 §3-1）。 |
| ⑤ | `:273`/`:328` 改为 `server/tests/s9_dr.rs` 承载 age/archive/DrBackend/S3/SFTP/CLI/状态，`core/tests/s9_dr.rs` 只留 `MasterKey`/`BackupManifest`；DR-05/08~14/25/40 全部改 `-p crm-server`（`:281`、`:285-291`、`:303`、`:318`）；`:352` B4a 入口加 `scripts/s9_dr_test_env.sh`，B4b 保留 `s9_dr_drill.sh`；B4a 验收仍为 DR-01~22/07b/16b/32/40~48，B4b 为 DR-23~31/33~39 | **PASS** | 矩阵 50 行中 server 42、drill 8、core 0；无 core 悬空 age/DrBackend 依赖；`age` 仍只在 server（`:85`），与 §9 B4a `server/Cargo.toml` 一致；B4a 不再依赖 B4b 的 drill/test_env（test_env 已在 B4a），DR-05/14/40 改为 server cargo 测试。 |
| ⑥ | `:90` 改为“`rename(2)` 可能覆盖，靠先 stat+比 sha、rename 后回读、单写者锁降低竞态；竞态窗口内仍有写入风险（DR-07b）”；DR-07b `:284` 覆盖“目标已存在不同内容→Conflict，不 rename 覆盖” | **PASS（附措辞）** | 与 DR-07b 一致，且不再宣称 no-overwrite；`put_if_absent`/DR-07（`:81`、`:283`）的“同 key 不同 sha 绝不覆盖”与 SFTP 竞态风险仍有一处绝对措辞张力（见 §3-3）。 |

## 2. 计数/一致性回归（delta 范围）

- `dr.md` 356 行、9 章；矩阵 50=20 正+30 反，状态全 `待实现`，ID 唯一，0C 1–6 与 CONTRACT B4 四组仍均≥1 正+1 反。
- 命令分布：`-p crm-server` 42 行、`s9_dr_drill.sh` 8 行、`-p crm-core` 0 行；证据路径 50/50。
- `static_check` exit=0、`ok=true, checked=14, failures=[]`；`git status` 仅两个新路径。

## 3. 剩余落点/口径（3 条，均非新方案矛盾；B4a 首日可修）

1. **[落点] `prune_backup_dir` 仍 private、无 pending 参数**：`:235` 要求“禁止静默删除 pending 归档”，`:62` 要求“prune 跳过 pending”，但 step 3 仍走 `scheduled_slot_tick`，其内部 `prune_backup_dir(dir, keep, current)`（`core/src/backup.rs:250`）只保护 `current`，不知道 pending；`:125` daily 绕过该函数后，“daily prune 到 1”也没有公开入口。最小修复：把 `prune_backup_dir` 提升为 `pub`（或新增 `prune_backup_dir_protected(dir, keep, current, protected)`），`scheduled_slot_tick`/crm-dr daily 传入 pending 集合；B4a 落点 `core/src/backup.rs` 补一句；DR-16/DR-20/DR-47 各加“pending 不删”断言。**性质**：行为口径已写，API 机制未写；非新方案矛盾。
2. **[语义] `last_ok_at`/`last_full_ok_at` 更新时机**：`:182` 用 `last_ok_age` 判 breach，但未写 `last_ok_at` 是 DB 归档发布时更新；`last_full_ok_at` 写“由 daily 成功更新”，未写 daily 成功是否要求 `blob_pending=false`。最小修复：一句话定义 `last_ok_at`=DB 归档发布、`last_full_ok_at`=daily 且 `blob_pending=false`（或全 blob ready）；DR-32/DR-33 断言。**性质**：定义缺口，非新矛盾。
3. **[措辞] `put_if_absent` 的“绝不覆盖”未限定单写者**：`:81` 绝对措辞与 `:90` “rename(2) 竞态窗口内仍有写入风险”有张力。最小修复：`:81` 改为“单写者/无并发假设下绝不覆盖；SFTP rename(2) 竞态见 DR-07b”，或在 `put_if_absent` 契约中注明 rename 回读不符返回 `Conflict`、竞态覆盖为已知限制。**性质**：措辞张力，非新矩阵/方案矛盾。

## 4. 结论

**DELTA PASS**：①–⑥ 的定向润色均已落实；计数、矩阵、static、卫生与第 2 轮基线一致；未引入新的口径/矩阵矛盾。上述 3 条是 B4a 首日实现落点/措辞的最小补写，不改变 §3/§9 方案，不需重开全量矩阵。未测项仍为 cargo/pnpm 全量、真实 MinIO/SFTP/age、恢复演练、Web；`CONTEXT.md`/STATE/commit/tag 由父代理收口。
