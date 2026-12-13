# S9.B2 附件服务端/协议 — 交付摘要

- 单元：S9.B2（B1→B4 链第 2 站）；分支 `s9/b2-attachments`；基线 tag `s9.b1`
- 结论：**PASS**。独立 verifier 2 轮：第 1 轮 FAIL（F1 旧 `/blob` 绕过），退回修复 1 次 → 第 2 轮 PASS。
- 设计依据：`s9/design/attachments.md` §3.1–§3.4/§4/§5/§6/§7；裁定：单租户 `tenant_id=default`、内部附件 **admin-only**、去重域 `(tenant,visibility,content_hash)`、单文件 200MB、分块 4MiB；**不新增** 413/416/429/507 顶层码，按 §3.3 映射 422/403/409/500 + `details.reason`。

## 1. 交付内容

### 迁移 0005
- `migrations/0005_attachments_blob.{sql,down.sql}`：新增 `blob/blob_kek/blob_meta/blob_upload/blob_chunk/attachment_ref` 六表与索引；E15 加 `tenant_id/blob_id/upload_state`；保留 `ux_attachment_hash`，新增 `ix_attachment_blob`。
- v0 回填：每 hash 一条 `v0-<hash>` blob → E15.blob_id/ref_count/epoch → 每 E15 一条 ref（含已删 E15 生成 deleted ref，不复活）；`blob_meta.epoch=max`。
- **版本机制**：0005 注册在 0006 之后（第 6 项），SQL `PRAGMA user_version=6`。既有 `user_version=5` 库只跑 0005、不重跑 0006；新库 0006→0005 顺序正确。同步修正 `s2_migration/smoke/s9_profiles/s9_user_admin/s8_backup` 的版本/表数硬编码（表数 38→44）。
- 回滚：`migrate_down_all` 全量 down→up 已验；`foreign_key_check` 空；单步 0005.down→up 不可重放（`ALTER ADD COLUMN` 不可重入），框架只走全量回滚，见残余。

### 核心助手
- `core/src/crypto.rs`：CEK/KEK 生成、AES-256-GCM 包裹（KEK AAD=`kek|<id>`；CEK AAD=`wrap|<blob>|<tenant>|<visibility>|<hash>`）、98B `BlobHeader`（CRMBLOB1+字段）、分块 `seal_chunk/open_chunk`（nonce=`prefix||idx BE`，AAD=`core||blob_id||idx||offset`）。
- `core/src/files.rs`：`blob/<ab>/<cd>/<hash>[.internal]`、`sessions/<upload>/<idx>.part` 逻辑键与 K1 路径校验/原子写。
- `server/src/state.rs`：`blob_root`（`CRM_BLOB_DIR` → 库同目录 `blobs/` → 临时唯一目录）+ `with_blob_root`；业务表只存逻辑键。
- `core/src/store/custom.rs`：仅加 `attachment_incref/decref/tombstone_if_zero` 三个 store 助手（R-002 禁止 store 外 raw UPDATE）。

### API（全部服务端裁决，actor 取 token）
`POST /blobs/init`；`GET|DELETE /blobs/uploads/:id`；`PUT /blobs/uploads/:id/chunks/:idx`；`POST /blobs/uploads/:id/complete`；`GET /attachments`；`DELETE /attachments/:id`；`GET /attachments/:id/content`；`POST /admin/blobs/gc`；`GET /sync/attachments`。
- 上传：幂等全元组复用、分块 `X-Chunk-SHA256`+`Content-Range`、同块重放 204/异内容 409、续传缺失块、TTL 24h、complete 逐块解密算全量 SHA-256+长度，不符 422 且不落 blob/ref。
- 下载：Bearer；`ETag=content_hash`、`Accept-Ranges: bytes`；单 Range 206（`Content-Range`/`Content-Length`），非法/多段/越界 422；**按块解密流式**（`Body::from_stream` + 手写 `ChunkStream`），Range 从覆盖 start 的块起裁切；内部附件 admin 在线解密流式，CEK/KEK 不出服务端。
- 权限：ref→父实体（account/contact/opportunity/contract/activity）owner/team path → `scope_allows` + M6 模块位；内部附件 admin-only（manager/director 也拒绝）；列表/sync 逐行裁剪；旧 `POST/GET /blob` 同判（F1 修复），越权 403 + E19 denied。
- 删除/GC：ref 墓碑、blob/attachment 计数同事务、最后一条 live ref 墓碑 E15；GC 条件 `ref_count=0 + 最后 ref 墓碑满 7d + epoch<=last_backup_epoch`，dry_run 候选，引用中/新 epoch 不删；purge 不删 ref/E15 墓碑与审计，同 hash 可重传。
- 审计：下载/旧下载先写 E19 `action=export` success 再出字节，审计失败 500 `E_AUDIT_UNAVAILABLE` 且 0 字节；denied 含 ip/reason；complete 的 E19 create 与 E15/ref/blob/change_log 同事务。上传成功累加 `storage_usage.blob_total`。
- 同步：`since=0` 全量快照（ref join blob，按 scope/internal 裁剪，`next_since`=MAX(change_log.seq)），`since>0` 走 change_log；解决存量附件不进增量。

## 2. 验收用例（`server/tests/s9_attachments.rs`，24 个）

| 必测（b2.md） | 用例 |
|---|---|
| 真实 TCP 往返 | `s9_att2_upload_download_roundtrip`（TcpListener+axum::serve，字节/SHA/ETag/E19） |
| 断点续传/重复块 | `s9_att2_chunked_resume` |
| hash 不符 | `s9_att2_hash_mismatch_reject` |
| 去重 | `s9_att2_dedup_same_hash` |
| Range 206/422 | `s9_att2_range_206_416`、`s9_att2_range_multi_chunk` |
| 200MB 超限 | `s9_att2_oversize_413`（按设计 422 `E_FILE_TOO_LARGE`） |
| 越权+审计 | `s9_att2_unauthorized_403_audit`、`s9_att2_manager_scope` |
| 内部附件 admin-only | `s9_att2_internal_admin_only`、`s9_att2_legacy_gate` |
| GC 保留引用 | `s9_att2_gc_keeps_referenced`、`s9_att2_epoch_window` |

加分：`zero_byte_blob`、`visibility_no_dedup`、`complete_after_tombstone`、`audit_fail_closed`、`complete_audit_fail_closed`、`error_mapping`、`sync_filter`、`sync_snapshot_since_zero`、`chunk_body_limit_422`、`unauthenticated_401`、`session_expired`。全部正例+反例，均有 DB/字节/响应头级断言。

## 3. 门禁（主会话独立复跑）

```text
bash s9/scripts/full-gate.sh b2 --skip-desktop  → S9 GATE PASS
cargo test --workspace                          → 287 passed / 0 failed（54 targets）
cargo test -p crm-server --test s9_attachments  → 24 passed / 0 failed
pnpm --dir web test                             → 30 passed / 0 failed
tsc --noEmit / fmt / fmt_desktop                → exit 0
python3 scripts/static_check.py --repo .        → ok=true, checked=14, failures=[]
verify.py --selftest / --report                 → ok=true, 硬错误 0
```

证据：`s9/evidence/b2/{cargo_test,web_test,static,verify_report,...}.log`（日志按 `.gitignore` 不提交）。

## 4. 评审与残余

- 第 1 轮（`REVIEW.md`）：FAIL F1 旧 `/blob` 绕过 scope/admin-only/审计；F2 complete 审计 reason；F3 GC 非事务/会话无审计；F4 storage_usage；F5 多块 Range 缺口；F7 无 change_log 回填；F8 413 映射；F10 缺 SUMMARY/CONTEXT。F1–F8 已修，F10 本轮补齐。
- 第 2 轮（`REVIEW-round2.md`）：**PASS**；无新严重问题；低风险 R1 旧上传审计非原子、R2 旧下载仅 v0。
- 残余（不阻断，已移交）：
  - B4：下载流 `poll_next` 同步文件 I/O、complete/put 在全局写锁内做文件 I/O（性能压测项）；孤儿文件扫描/quarantine/reverify/scrub。
  - B3：下载令牌 `POST /attachments/:id/download-token`、限流 `E_RATE_LIMITED`、KEK 轮换、`since=0` 快照分页、旧上传不产 ref/change_log（B3 后旧 `/blob` 410）。
  - 迁移：0005 单步 down→up 不可重放；change_log 历史由 `since=0` 快照覆盖。
  - `client_ip` 目前信任 `X-Forwarded-For/X-Real-IP` 首跳（仅审计追溯，不参与授权）；`TRUST_PROXY` 开关待 B3 接真实 peer/反代时统一。
