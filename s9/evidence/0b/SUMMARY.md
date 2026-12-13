# S9.0B 附件二进制同步设计摘要（第 2 轮定向修复）

## 单元与结论
- 单元：S9.0B；F1–F5 已关闭，F6/F7 已修，F8/F9 各补一行；设计 v3 待复核。
- 仅改白名单文件；未改业务代码/requirements/specs/REVIEW.md，未 commit/tag。

## 改动文件
- `s9/design/attachments.md`（382 行，9 章，矩阵 53 条）
- `s9/evidence/0b/SUMMARY.md`（本文件）
- `s9/evidence/0b/{static_check,fix-schema,fix-schema-full}.log`（git 忽略）

## F1–F9 修复位置
- **F1**：v0 回填 `cek_wrap/cek_nonce/kek_id=NULL`；`E15.content_hash` 唯一保留（需求 :568），新增 `attachment_ref`；D2 不再取消唯一。
- **F2**：`blob.storage_key` 改 `WHERE purged_at IS NULL` 部分唯一；`blob.epoch` 事务内单调计数器，`E_snap`/`last_backup_epoch` 顺序见 §5/§6.6；ATT-47/48。
- **F3**：§3.3 只映射既有 `ErrorCode`（422/403/409/500 + reason），删除自造 400/413/416/429/503/507；标准码扩展列 §8 待裁定；ATT-52。
- **F4**：init 唯一键含 entity/file/mime/size；ATT-49。
- **F5**：server 内存/管道流式、峰值 ≤16MiB、不落明文；桌面 memfd；sync 按父 scope 裁剪；ATT-50/51。
- **F6**：§6.2 增加 `UPDATE attachment SET blob_id=...`；§6.3 ref 全列（含公共列/deleted_at）从 E15 原样复制，已删 E15 生成 deleted ref 不复活；0005 回填写成完整 SQL，`fix-schema-full.log` 在 0001 全新库+已删样本 14/14 PASS；ATT-53。
- **F7**：§8 风险 ⑧ 补 memfd/查看器兼容（未来 Web/Windows 需另案）。
- **F8**：`blob_upload.blob_id` init 为 NULL、complete 绑定、失败清理（§3.1/§3.2）。
- **F9**：§7 表后补完整路径/命令展开（B2/B3/B4/迁移日志）。

## 章节清单（9 章）
1 范围/D1–D10；2 现状差距；3 方案（DDL/布局/API/时序/错误映射）；4 权限安全；5 失败竞态；6 迁移回滚/备份 epoch；7 矩阵；8 风险待裁定；9 B2a/B2b/B3/B4。

## 矩阵
- **53 条 = 25 正 + 28 反**，全部「待实现」，含状态列。
- 预期码用既有映射：200/201/204/206/401/403/404/409/422/500；标准 413/416/429/503/507 见 §8 待裁定。

## 关键决策 D1–D10
D1 单租户；D2 E15 唯一+ref 表；D3 4MiB；D4 分块 AEAD 即存储；D5 去重域 `(tenant,visibility)`；D6 server 权威；D7 内部默认 admin；D8 审计复用 export；D9 GC 宽限+epoch；D10 200MB/20GB/200GB。

## 与 0A 一致性
- actor/token、epoch、scope/掩码、`rejected(server)`、server 最终裁决对齐；错误契约复用既有 ErrorCode。
- D7 口径差（契约 admin-only vs 需求/0A admin/director/manager）仍在，B2 前需确认。

## 现状缺口 5 条
1. E15 唯一但无 ref 表，多实体/文件名丢引用（`0001_init.sql:385`、`custom.rs:802-819`）。
2. 主密钥直用，无 CEK/KEK/key_id/分块（`crypto.rs:315-362`）。
3. 上传/下载全量 `Vec`（`server/src/http.rs:1381-1387,1429-1439`）。
4. 下载/列表不校验父 scope，无审计/令牌（`custom.rs:856-857,891`）。
5. 元数据不同步；备份无 blob/epoch（`sync.rs:14-24`、`backup.rs:18-42`）。

## 未测
设计期未跑 cargo/Web；53 条用例待 B2/B3/B4；D7/D10/§8 待裁定未定。

## 门禁结果
- `static_check.py` exit=0，`ok=true, checked=14, failures=[]`。
- `fix-schema-full.log`：0001 全新库 + 已删 E15，14/14 PASS（blob_id/ref/公共列/墓碑/refcount/epoch/FK）。
- `fix-schema.log`：DDL 摘录 12/12 PASS。
- `wc -l`：design 382（≤400）、SUMMARY 55（≤60）。
- `git status --short`：仅 `?? s9/design/attachments.md`、`?? s9/evidence/0b/`。

## 残余风险
D7 授权口径、D10 配额、标准错误码扩展、E15 跨租户唯一、同 uid 读 server key、token 60s 可重放、memfd/查看器兼容、B4 RPO 实测。
