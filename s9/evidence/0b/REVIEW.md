# S9.0B 附件二进制同步设计评审（独立验收）

- 评审者：attach-review（fresh、只读）；对象：`s9/design/attachments.md`（330 行）、`s9/evidence/0b/SUMMARY.md`
- 基线：tag `s9.0a`；工作区 `git status --short` 仅 `s9/design/attachments.md`、`s9/evidence/0b/`
- 结论：**FAIL**

## 1. 门禁与证据

| 命令 | 结果 |
|---|---|
| `python3 scripts/static_check.py --repo .` | exit=0；`ok=true, checked=14, failures=[]`；日志 `s9/evidence/0b/verify-static.log` |
| `wc -l s9/design/attachments.md` | 330（≤400）；日志 `verify-wc.log` |
| `git status --short` | 仅 `?? s9/design/attachments.md`、`?? s9/evidence/0b/`；`git diff --stat` 空；日志 `verify-git.log` |
| 设计 DDL 可执行性（sqlite3 内存库） | 两项失败，见 `verify-schema.log`：v0 回填违反 CHECK；purge 后重传违反 `storage_key UNIQUE` |
| 章节 / 矩阵 | 9 章齐全；45 条 = 20 正 + 25 反（脚本核对，与 SUMMARY 一致） |

## 2. 必查逐条结论

| # | 检查 | 结论 | 依据/备注 |
|---|---|---|---|
| 1 | 七项覆盖 | **通过** | blob 协议 §3.1–3.4；CEK/方案 C §4.3；权限/审计 §4.1–4.2；离线/GC §3.1/§5；备份 §6.6；矩阵 §7；风险/分阶段 §8–9。未发现缺项。 |
| 2 | 与 0A 一致 | **部分失败** | actor 取 token、scope、epoch、掩码、`rejected(server)`、server 最终裁决均有（§4.1、§5）；但错误契约新增 400/413/416/429/503/507 与 0A `identity.md:92-96` 冲突；`/sync/attachments` 未显式按父实体 scope 裁剪（见 F3/F5）。 |
| 3 | 安全 | **部分失败** | CEK 只在 server、客户端无 CEK/KEK，403 路径与审计设计基本成立；但桌面内部附件明文临时文件与“永不落本地可解密缓存”矛盾，崩溃可残留；下载令牌仅短时+绑定，未做一次性/重放防护（见 F5 与建议）。 |
| 4 | 正确性 | **失败** | AAD/nonce/key_id、200MB 流式、续传幂等、并发 complete 设计较完整；但 purge 后重传被 `storage_key UNIQUE` 阻断；init 会话幂等键未含实体/文件名，可能挂错实体（见 F2/F4）。 |
| 5 | 数据约束 | **失败** | E15 增列、ULID、墓碑、change_log/row_version、E19 只追加、storage_key 逻辑键均对齐；但 0005 v0 回填违反 CHECK，且 D2 直接取消 `E15.content_hash` 唯一（需求 `需求想法细节.txt:568`）未裁定（见 F1）。 |
| 6 | 失败/损坏/备份 | **部分失败** | hash 不符、截断、密钥错、配额/磁盘满、恢复校验均有语义；但 `blob.epoch` 与 `last_backup_epoch` 的分配/推进未定义，存在漏备窗口；quarantine/corrupt 无恢复路径（见 F2 与建议）。 |
| 7 | 验收矩阵 | **部分符合** | 45 条覆盖上传/下载/去重/续传/越权/损坏/GC，正反例齐全，预期状态码具体；但无“状态”列（仅 §7 前言声明“待实现”），证据列只有测试名，缺逐行命令/路径，不符合 `design/README.md` 的用例 ID+命令+证据路径要求。 |
| 8 | 文档规范 | **失败** | 9 章、330 行、引用多用 `文件:行`、未大段复制；D7 已标为待确认；但 D2（删除 E15 唯一约束）是未裁定冲突直接写死；另 `0001_init.sql:457` 应为 `:459`（action CHECK）。 |
| 9 | 范围 | **通过** | 仅新增 `s9/design/attachments.md` 与 `s9/evidence/0b/`；无业务代码、requirements/specs 改动；未读/未引用 `crm-car-design/`。 |

## 3. Findings（5 条）

### F1 [严重] 0005 迁移不可执行，且 D2 直接改写需求唯一约束

- 位置：`s9/design/attachments.md:63-65` 的 CHECK、`:257` 的 v0 回填、`:100` 的 `DROP INDEX ux_attachment_hash`、`:18` 的 D2。
- 证据：把 `:49-68` 的 DDL 原样建到 sqlite3 后，按 `:257` 的 v0 值（`encryption='aes-256-gcm-v0'`、`key_id='legacy'`、`kek_id='legacy'`）插入，报
  `IntegrityError: CHECK constraint failed`（`s9/evidence/0b/verify-schema.log` 第 1 项）。CHECK 要求 v0 的 `kek_id IS NULL`。
- 另：`requirements/需求想法细节.txt:568` 写 `E15.content_hash` 唯一，D2/`:100` 直接取消；设计未把这条列为待裁定项，也未在 `s9/STATE.md` 记录替代唯一键（失败项 8）。
- 最小修复：v0 回填改为 `cek_wrap=NULL, cek_nonce=NULL, kek_id=NULL`，并补齐 DDL 必填列（`state='complete'`、`size_bytes`、`chunk_count`、`chunk_size`、`epoch`、`completed_at`）；把 D2 改成“待裁定/需求偏差”并在 STATE 记录，或明确保留 E15 唯一约束的替代方案。

### F2 [严重] blob 生命周期自相矛盾：purge 后无法重传，备份 epoch 可能漏备

- 位置：`s9/design/attachments.md:55`（`storage_key TEXT NOT NULL UNIQUE`）、`:67-68`（`ux_blob_hash ... WHERE purged_at IS NULL`）、`:195`（删除后重传“新建 E15 引用”）、`:245`（purge 置 `purged`，行保留）、`:25/:61/:73-74/:261`（epoch 与 `last_backup_epoch`）。
- 证据：先插入 `state='purged', purged_at` 的 `blob/h2` 行，再按“重传新建 blob”插入同一 `storage_key`，报 `IntegrityError: UNIQUE constraint failed: blob.storage_key`（`verify-schema.log` 第 2 项）。`ux_blob_hash` 允许新 live 行，但 `storage_key` 全局唯一不允许。
- 另：设计只写“`epoch > last_backup_epoch` 的 blob 增量复制”，未定义 `blob.epoch` 是每 blob 单调递增还是每快照递增。若按快照递增，快照后、`last_backup_epoch` 更新前完成的 blob 会与快照同 epoch，`>` 条件会永久漏备（D9 的“未入备份不清理”也失效）。
- 最小修复：`storage_key` 改为 `WHERE purged_at IS NULL` 的部分唯一索引，或在键中加入 `tenant/epoch/blob_id`；明确 purged 行是保留复用还是删除；定义 `blob.epoch` 为每 blob 单调序号（或加 `backed_up` 标记）；补“purge→重传”“快照窗口内新 blob”两条用例。

### F3 [严重] 错误契约与 0A 不一致：400 + 6 个新顶层错误码无映射

- 位置：`s9/design/attachments.md:161-176` 的协议错误码表；对照 `s9/design/identity.md:92-96`（“无 400”“不新增顶层错误码枚举”）与 `core/src/foundation.rs:355-390`（`ErrorCode` 仅 8 个、`http_status()` 无 413/416/429/503/507）。
- 证据：表中 `BAD_REQUEST`、`PAYLOAD_TOO_LARGE`、`RANGE_NOT_SATISFIABLE`、`RATE_LIMITED`、`INSUFFICIENT_STORAGE`、`AUDIT_UNAVAILABLE` 均不在 `ErrorCode`；0A 的 `VALIDATION/REQUIREMENT` 422、`DENIED` 403 等映射无法产生 413/416/429/503/507。设计只把 400 标为“传输层例外”，未处理其余新码。
- 最小修复：把 413/416/429/503/507 映射到现有 `ErrorCode` + `details.reason`，或在 0A/`STATE.md` 明确扩展 `ErrorCode::http_status()` 并记录该契约变更；400 例外需与 0A 的“无 400”书面协调；补一条错误映射测试。

### F4 [一般] init 会话幂等键未含实体/文件名，可能把附件挂到错误实体

- 位置：`s9/design/attachments.md:75-92`（`blob_upload` 保存 `entity_type/entity_id/file_name/mime`，唯一索引却是 `(actor_id, content_hash, visibility)`）、`:155`（“同 actor/同 hash/同 visible 的未过期会话复用”）、`:142`（init body 含 entity/file）、`:180` 步骤①。
- 证据：同一 actor 对同一 hash、不同实体/文件名发起第二次 init 时，按唯一索引会复用第一次会话；会话内实体/文件名是第一次的值，complete 未定义以哪份元数据为准，可能把新引用挂到旧实体或丢掉新文件名。ATT-12 只覆盖“第一次已 complete 后再换实体”，未覆盖活跃会话复用。
- 最小修复：把 `entity_type/entity_id/file_name/mime` 纳入 `ux_blob_upload_active`，或从 `blob_upload` 移除这些列、改由 `complete` 请求携带并在事务内校验；补“同 actor/同 hash、两实体并发 init”正反例。

### F5 [一般] 内部附件安全边界：明文临时文件 + 元数据同步未显式 scope 过滤

- 位置：`s9/design/attachments.md:204`（“内部附件永不落本地可解密缓存”）、`:231`（“桌面：内部附件临时文件放 `$XDG_RUNTIME_DIR`（0600，关闭即 unlink）”）、`:182`（“无明文缓存”）；以及 `:152`、`:201-203` 与矩阵 `:293` ATT-25。
- 证据：桌面为内部附件落明文临时文件，与“无明文缓存/永不落可解密缓存”直接冲突；崩溃或 kill -9 时“关闭即 unlink”不执行，文件可能留在 runtime 目录，admin 离线可读。另 `/sync/attachments` 只写了内部元数据过滤，未明确对普通附件按父实体 `owner/team` scope 裁剪；ATT-25 只测内部过滤，缺少“rep 同步到 scope 外附件元数据”的反例。
- 最小修复：内部附件改为内存/管道流式，不落明文临时文件；若必须落盘，用临时密钥加密、启动时清理残留并加崩溃测试。`/sync/attachments` 明确复用 `scope_allows` 过滤行，并补普通附件越 scope 的反例；Service Worker 缓存拒绝规则同时覆盖 `/attachments/*/content`。

## 4. 剩余建议（不阻塞，但 B2 前应写入设计）

- **下载令牌**：60s、绑定 actor/attachment/epoch 成立，但 `jti` 不落库、无一次性/重放限制；若坚持无 Bearer 能力令牌，应明确“60s 内可重放”的风险并加访问日志脱敏（`:149,:157`）。
- **配额预留**：`init` 说“预留 size”，但 `blob_meta` 只有配额上限，无 `reserved_bytes`/预留账本；并发 init 可能超额，建议补账本或从活跃 `blob_upload` 事务内求和（`:61,:252`）。
- **损坏恢复**：`state='quarantined'/'corrupt'` 后无回到 `complete` 的路径，且 `ux_blob_hash` 仍占住同 hash，客户端无法用正确字节重传恢复；建议定义 quarantine 释放/替换流程（`:60,:250-251`）。
- **矩阵格式**：补“状态”列与逐行命令/证据路径（当前证据列仅测试名），使 `design/README.md` 的“用例 ID+命令+证据路径”可执行（`:265-313`）。
- **`attachment.ref_count` 镜像语义**：多 E15 引用同一 blob 时，各行的 `ref_count` 是都等于 `blob.ref_count` 还是恒为 1，建议写清（`:104`）。
- **引用行号**：`0001_init.sql:457` 实际 action CHECK 在 `:459`；建议改为精确行号（`:24`）。

## 5. 结论

七项内容均有覆盖，45 条矩阵正反例数量也真实（20/25）；但存在**两个可执行复现的 DDL/迁移缺陷**（F1/F2）、**0A 错误契约冲突**（F3）以及**会话幂等与安全边界问题**（F4/F5）。按“设计评审 PASS 后才进代码单元”的门禁，本单元**FAIL**，需修复 F1–F3 并处理 F4/F5 后重审；不要进入 B2。

---

# 第 2 轮复核（修复版）

- 对象：更新后的 `s9/design/attachments.md`（348 行）；结论：**FAIL**（F1–F5 大体已修，但 §6.3 的 `attachment_ref` 回填仍不可执行，且 §8 漏一项已声明风险）。
- 门禁：`python3 scripts/static_check.py --repo .` → exit=0，`ok=true, checked=14, failures=[]`；`wc -l`=348（≤400）；9 章齐全；矩阵 **52 = 24 正 + 28 反**（脚本核对）；`git status --short` 仍仅 `?? s9/design/attachments.md`、`?? s9/evidence/0b/`；`git diff --stat` 为空。

## 第 2 轮 F1–F5 复核

| # | 原 Finding | 结论 | 复核依据 |
|---|---|---|---|
| F1 | v0 回填违反 CHECK；D2 取消 E15 唯一 | **原两项已修，但迁移仍有新阻塞** | `:63-65` CHECK 已加 `cek_nonce IS NULL`；`:266` v0 三列 NULL，`fix-schema.log` PASS；`:18` D2 明确保留 E15 `content_hash` 唯一并新增 ref 表。但 §6.3 ref 回填见 F6。 |
| F2 | `storage_key` 全局唯一阻断 purge 后重传；epoch 漏备 | **已关闭** | `:55` 去掉 UNIQUE，`:69` 改 `ux_blob_storage ... WHERE purged_at IS NULL`；`fix-schema.log` purge 后同 key 重传 PASS；`:25/:261` 定义每 blob 单调 epoch、`E_snap`、`last_backup_epoch` 顺序，逻辑无漏备窗口。 |
| F3 | 新增 400/413/416/429/503/507 与 0A 冲突 | **已关闭** | `:176-187` 只用既有 `ErrorCode`：401/403/404/409/422/500 + `details.reason`；标准码扩展移入 `§8` 待裁定（`:335`）；与 `identity.md:92-96`、`foundation.rs:355-390` 一致。 |
| F4 | init 幂等键未含 entity/file_name | **已关闭** | `:92-94` 唯一键含 actor/entity/type/id/file/mime/size/visibility/hash；`:170` 明确“完全一致才复用”；`fix-schema.log` 两实体会话 PASS。 |
| F5 | 明文临时文件 + sync 未显式 scope | **功能已关闭，风险记录不全** | `:151` server 内存/管道 ≤16MiB；`:242` 桌面 memfd/`/proc/self/fd`；`:214` `/sync/attachments` 按父 scope；ATT-50/51 已补。但 §8 未列 memfd/查看器兼容风险（见 F7）。 |

D7 复核：`:23` 仍默认 `["admin"]`、rep/viewer 永不通过，`:335` 将 admin-only 与 admin/director/manager 的口径冲突列为待裁定；未把白名单写成本期已生效规则，符合 `STATE.md:19`。

## 第 2 轮 Findings（新增，最多 5 条）

### F6 [严重] §6.3 `attachment_ref` 回填不可执行，且会复活已删除附件

- 位置：`s9/design/attachments.md:266`（v0 回填未写 `attachment.blob_id`）、`:267`（ref 回填用 `blob_id=attachment.blob_id`，但 `attachment_ref.blob_id` 为 `NOT NULL`，见 `:100`）、`:104-106`（`created_at/created_by/updated_at/updated_by/origin_device_id` 均 NOT NULL）、`:267` 只列 `entity/file/mime/is_internal`，未继承 `deleted_at`。
- 证据（sqlite 抽查，`s9/evidence/0b/verify-round2.log`）：按 §6.3 字面字段执行，报
  `IntegrityError: NOT NULL constraint failed: attachment_ref.blob_id`；
  即使手工补 `attachment.blob_id`，仍报 `NOT NULL constraint failed: attachment_ref.created_at`；
  E15 `deleted_at` 非空时同样失败/若忽略则生成 live ref，等于复活已删附件。
- 说明：`fix-schema.log` 的 12/12 只覆盖 DDL 与选点插入，未跑 §6.2→§6.3 的全量回填，不能作为该路径的证据。
- 最小修复：§6.2 建 blob 后显式 `UPDATE attachment SET blob_id=<new blob>`；§6.3 从 E15 复制全部公共列（含 `row_version/origin_device_id/deleted_at`），或仅回填 `deleted_at IS NULL` 的 E15 并另测墓碑；补 ATT-53（已删 E15 迁移）与一条“完整执行 0005 迁移”的测试。

### F7 [一般] §8 漏记 memfd/查看器兼容风险

- 位置：`s9/design/attachments.md:242` 采用 memfd/`/proc/self/fd`；`:336` 风险清单只列同 uid、续传、RPO、旧链接、token 重放、另存为，未列 memfd 兼容/查看器拒绝。
- 证据：第 2 轮要求“残余风险（token 60s 重放、memfd 兼容、同 uid 读 key、D10 配额）如实入 §8”；SUMMARY 声称已列，但正文 §8 没有 memfd 条目。ATT-51 只测“无明文残留”，不测“查看器不支持 `/proc/self/fd` 时的降级/拒绝”。
- 最小修复：§8 增一条 memfd/查看器兼容风险与 B3 手测项（或把 `:242` 的“拒绝内部预览”写进 §8 风险/边界）；ATT-51 补“查看器要求普通路径 → 拒绝且不落盘”的反例。

### F8 [建议] `blob_upload.blob_id` 语义未定义

- 位置：`s9/design/attachments.md:77` 定义 `blob_upload.blob_id TEXT NOT NULL UNIQUE`，但全文没有说明 init 是否预分配/创建 `blob` 行、complete 命中已有 blob 时该 id 是否丢弃、以及它与 `:231` CEK wrap AAD 中 `blob_id` 的对应关系。
- 影响：若 init 预生成 id 且 complete 新建 blob 时改用别的 id，CEK 解包 AAD 会不一致；若 dedup 命中，预生成 id 成为孤儿。建议明确“init 只预分配，complete 新建 blob 时必须复用该 id；dedup 命中则丢弃”并加测试。

### F9 [建议] 矩阵证据列仍只是测试名

- 位置：`s9/design/attachments.md:277-330`。状态列已补、前言有命令模板，但 `证据（命令+路径）` 列实际是 `::att_*` 测试名，未逐行给完整命令或证据路径；与 `s9/design/README.md` 的“用例 ID+命令+证据路径”仍有格式差距。不阻塞设计语义，但 B2 落用例时应补齐。

## 第 2 轮结论

F2/F3/F4 已可判定关闭；F1 的原 CHECK/唯一约束问题已修，但 §6.3 的 ref 回填是新的可执行阻塞（F6），且 F7 的风险记录不完整。故第 2 轮仍为 **FAIL**。最小修复：先补 F6（含完整 0005 迁移测试与已删 E15 墓碑用例），再把 F7 写入 §8；F8/F9 可同批在 B2 前澄清。修复后只需复核 F6/F7，不必重开全部 5 条。

---

# 第 3 轮定向复核（F6/F7 + F8/F9）

- 对象：`s9/design/attachments.md`（382 行）；结论：**PASS**（F6/F7/F8 关闭；F9 以图例部分落实，不阻塞）。
- 门禁：`python3 scripts/static_check.py --repo .` → exit=0、`ok=true`、checked=14、failures=[]；`wc -l`=382（≤400）；9 章；矩阵 **53 = 25 正 + 28 反**；`git status --short` 仅 `?? s9/design/attachments.md`、`?? s9/evidence/0b/`；`git diff --stat` 为空。

## F6：完整迁移独立复核

在全新临时 SQLite 库中独立执行：`migrations/0001_init.sql` → 插入 live E15（h1）+ 已删 E15（h2）→ 原样执行 §3.1 DDL → 原样执行 §6.2 的 2a/2b/2c SQL。verifier 断言 **16/16 PASS**（本节独立于 `fix-schema-full.log`）：

- `blob` 2 行；`attachment.blob_id` 无 NULL；`attachment_ref` 2 行。
- live ref `deleted_at=NULL`；已删 E15 的 ref `deleted_at='2026-01-04'`，仅 1 条 live ref，未复活。
- `attachment_ref` 的 `created_at/created_by/updated_at/updated_by/row_version/origin_device_id/deleted_at` 与 E15 逐列一致。
- `blob.ref_count` = 1/0；`attachment.ref_count` = 1/0；`blob_meta.epoch=2`；`PRAGMA foreign_key_check` 空。
- v0 行 `encryption='aes-256-gcm-v0', cek_wrap/cek_nonce/kek_id=NULL`；迁移后重复插入同 hash 被 `UNIQUE constraint failed: attachment.content_hash` 拒绝。
- `§6.3` 只引用 2b 已赋值的 `blob_id`，无未赋值列；`WHERE blob_id IS NOT NULL` 覆盖全部 E15。
- `fix-schema-full.log` 14/14 与本次独立 16/16 一致；ATT-53 已补（`:362`）。

## F7/F8/F9 复核

- **F7 关闭**：`:370` §8 风险⑧明确“memfd/`/proc/self/fd` 依赖 Linux 与查看器支持，未来 Web/Windows 需另做内存流或加密临时文件方案”；不再只在 §4.4 隐含。
- **F8 关闭**：`:77` `blob_upload.blob_id` 改为可空；`:136` 明确 init=NULL、header/AAD 用 `upload_id`、complete 新 blob 绑 `upload_id`/dedup 绑既有、失败清理不留 blob；`:148` 同步 header 语义。无自相矛盾。
- **F9 部分落实（不阻塞）**：`:364` 已加统一图例，给出 B2/B3/B4 的完整命令与路径映射；表内单元格仍用 `::att_*` 简写。按建议性质可接受，B2 落用例时再逐行填全。

## 第 3 轮结论

F6 的原阻塞已由可执行 SQL 闭合；F7/F8 已修，F9 以图例落实。七项覆盖、矩阵计数、9 章、382 行及仅 `s9/` 改动均成立。**PASS**，可进入下一单元；无新增最小修复项（F9 仅建议 B2 时逐行补全）。

