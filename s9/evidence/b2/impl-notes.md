# S9.B2 附件服务端/协议 — 实现说明与证据

> 分支 `s9/b2-attachments`；基线 `s9.b1`。只做服务端协议与验收测试，不改 `requirements/`、`specs/`、`crm-car-design/`。

## 1. 改动文件

| 文件 | 内容 |
|---|---|
| `server/src/attachments.rs`（新，~2500 行） | 全部 B2 端点、权限/审计/GC/同步裁剪、按块流式解密 |
| `server/src/http.rs` | 仅附件路由接线（init/uploads/chunks/complete/attachments/gc/sync）；删除旧 `GET /attachments` 的 E15 直查实现 |
| `server/src/state.rs` | 仅 `blob_root: PathBuf` 与 `with_blob_root`；默认 `CRM_BLOB_DIR` → 库同目录 `blobs/` → 临时唯一目录 |
| `server/src/lib.rs` | `pub mod attachments;` |
| `server/Cargo.toml` | 新增直接依赖 `futures-util = "0.3"`（已在 Cargo.lock 传递依赖；用于 `Body::from_stream` 的 `Stream` 实现，避免整文件明文常驻） |
| `core/src/crypto.rs` | 仅附件密钥/分块助手：`generate_cek/generate_kek/generate_key_id`、`seal_key/open_key`、`wrap_cek/unwrap_cek`、`BlobHeader`、`seal_chunk/open_chunk`、`blob_id_bytes/key_id_bytes/nonce_prefix_for` |
| `core/src/files.rs` | 仅 blob 布局助手：`validate_storage_key/resolve_storage_path/blob_storage_key/session_part_key/session_dir_key`；`DiskFiles` 复用之 |
| `core/src/store/custom.rs` | **白名单外最小改动**：`attachment_incref/attachment_decref/attachment_tombstone_if_zero`。原因：`scripts/static_check.py` 的 R-002 禁止 `core/src/store/` 之外出现 raw `UPDATE attachment`；三个计数/墓碑写必须留在 store 层才能过 `r002_write_chain`，语义与调用方事务不变 |
| `server/tests/s9_attachments.rs`（新） | 15 个验收用例（含 6 个加分用例） |

迁移 `0005_attachments_blob.{sql,down.sql}` 为 B2 前置已就绪，本次未改。

## 2. 端点清单（全部服务端裁决，actor 取 token）

| 方法/路径 | 行为 |
|---|---|
| `POST /blobs/init` | 201 `{upload_id,chunk_size,chunk_count,expires_at,received}`；64hex/≤200MB/父实体/M6 C/scope/内部 admin-only/配额/磁盘（`df -kP` 保留 1GiB）；幂等键=设计 §3.3 全元组；租户固定 `default` |
| `GET /blobs/uploads/:id` | 200 `{upload_id,received,missing,expires_at,state,...}`；非本人 403；过期置 `expired` + 清 part 后 404 `E_NO_SESSION` |
| `PUT /blobs/uploads/:id/chunks/:idx` | 校验 `Content-Range` / 长度 / `X-Chunk-SHA256`；AES-256-GCM 写 `sessions/<id>/<idx>.part`；同 idx 同 hash 204 no-op、不同 hash 409 `E_CHUNK_CONFLICT`；越界/格式错 422 `E_CHUNK_INDEX` |
| `POST /blobs/uploads/:id/complete` | 逐块解密+全量 SHA-256/长度校验；不符 422 `E_HASH_MISMATCH` 且不落 blob/ref；去重 `(tenant,visibility,hash)`；E15+ref+blob+change_log+E19 create 同事务；201/重放 200；墓碑后 409 `E_TOMBSTONED` |
| `DELETE /blobs/uploads/:id` | 204；删 part、置 `aborted` |
| `GET /attachments?entity_type=&entity_id=` | ref join E15/blob；按父实体 scope 过滤、内部附件非 admin 过滤；返回 ref id/content_id/file_name/mime/size/content_hash/storage_key/ref_count/is_internal/created_at |
| `DELETE /attachments/:id` | 墓碑 ref、同事务减 blob.ref_count 与 attachment.ref_count；最后一条 live ref 时墓碑 E15；change_log delete + E19 delete；204 |
| `GET /attachments/:id/content` | Bearer；`ETag=content_hash`、`Accept-Ranges: bytes`；单 Range→206+`Content-Range/Length`，非法/多段/越界→422 `E_RANGE`；按块解密流式（单块≤4MiB）；内部附件非 admin 403；审计 fail-closed |
| `POST /admin/blobs/gc?dry_run=1` | admin；无引用+最后 ref 墓碑满 7d+`epoch<=last_backup_epoch`+complete → deleting→purged、purged_at、删文件；过期会话/part 清理；dry_run 不删 |
| `GET /sync/attachments?since=&epoch=` | change_log `entity='attachment'` 游标；按父 scope 与内部策略逐行裁剪；`{changes,next_since,has_more,epoch}` |
| `POST /blob`、`GET /blob/:id` | 旧 Files 端口/E15 v0；**B2 起与 `/attachments` 同判**：父实体 scope + M6（C/R）+ 内部附件 admin-only；上传前校验、成功写 E19 create，下载先写 E19 export 再出字节；失败 403 并写 E19 denied |

## 3. CEK / 分块格式落点

- **CEK**：每 blob 32B 随机；`cek_wrap = AES-256-GCM(KEK, nonce, CEK, AAD="wrap|<blob_id>|<tenant>|<visibility>|<content_hash>")`；`blob_upload.cek_wrap/cek_nonce/kek_id` 只存 server DB。
- **KEK**：`blob_kek` 行随机 32B，用主密钥包裹（AAD=`kek|<id>`）；缺失/解包失败 → 500 `E_KEY_UNAVAILABLE`，不伪装成功。
- **v1 header（98B）**：`CRMBLOB1` + version u8 + visibility u8 + chunk_size u32 + chunk_count u32 + total_size u64 + blob_id 16B + key_id 16B + nonce_prefix 8B + content_hash 32B。
- **分块**：`nonce = nonce_prefix || idx u32 BE`；`AAD = header_core || blob_id || idx u32 BE || offset u64 BE`；每块 `ciphertext || tag(16B)`；0 字节按 `chunk_count=1` 空块。
- **AAD 的 blob_id**：init 期用 `upload_id`；新 blob 的 `blob.id = upload_id`，complete 绑定后一致；dedup 时复用既有 blob（其自身 CEK/header 不变）。
- **存储布局**：`blob/<ab>/<cd>/<hash>`、内部加 `.internal`、`sessions/<upload_id>/<idx>.part`；只存逻辑键，业务表无绝对路径。
- **落点**：`core/src/crypto.rs`（密钥/头/分块）、`core/src/files.rs`（布局）、`server/src/attachments.rs`（会话/事务/流式）。

## 4. 测试结果

命令与结果（本机实测）：

```text
cargo test -p crm-server --test s9_attachments -- --test-threads=2
  24 passed; 0 failed（含真实 TCP roundtrip / 0 字节 / 可见性不互认 / 旧路由门禁 / 多块 Range）
cargo test --workspace
  all suites: 0 failed（见下方最终运行）
cargo fmt --all --check
  FMT_OK
python3 scripts/static_check.py --repo .
  R-002 写入只经统一链路 ok（r002_write_chain 3 passed）
```

用例（`server/tests/s9_attachments.rs`）：

| 用例 | 结果 | 覆盖 |
|---|---|---|
| `s9_att2_upload_download_roundtrip` | PASS | 真实 `TcpListener+axum::serve`、手写 HTTP/1.1、登录/init/1 块/complete/GET、SHA/字节、E19 success |
| `s9_att2_chunked_resume` | PASS | 3 块乱序、GET missing、同块 204 重放、不同 hash 409、补传、complete 重放 200 同 ref |
| `s9_att2_hash_mismatch_reject` | PASS | 422 `E_HASH_MISMATCH`、无 blob/ref、重新 init 成功 |
| `s9_att2_dedup_same_hash` | PASS | 2 实体/文件名：1 E15+2 ref+1 blob 文件、ref_count=2、第二次 `deduplicated=true` |
| `s9_att2_zero_byte_blob`（加分） | PASS | 0 字节：chunk_count=1 空块带 GCM tag；下载 200 + 0 字节 |
| `s9_att2_visibility_no_dedup`（加分） | PASS | 同字节先 normal 后 internal：1 E15、2 blob（含 `.internal`）、2 ref（D5） |
| `s9_att2_range_206_416` | PASS | 206 `Content-Range/Length`；越界/多段/非法 422 `E_RANGE`（注释说明不启用标准 416） |
| `s9_att2_oversize_413` | PASS | 200MB+1→422 `E_FILE_TOO_LARGE`（注释说明不启用标准 413） |
| `s9_att2_unauthorized_403_audit` | PASS | rep 越 scope init/download 403 `E_SCOPE`；E19 denied 含 ip |
| `s9_att2_internal_admin_only` | PASS | rep init 403；admin 上传；rep 下载 403+denied；admin 下载 200 字节一致；响应不含 CEK/wrapped CEK；rep 列表无 internal |
| `s9_att2_gc_keeps_referenced` | PASS | dry_run 不删；引用中不 purge；无引用+墓碑 7d+epoch≤backup 真跑 purged/删文件/ref+审计保留；其他引用仍可下载；purge 后同 hash 重传、旧行保留；过期会话清理 |
| `s9_att2_complete_after_tombstone`（加分） | PASS | 会话期间 ref 墓碑 → complete 409 `E_TOMBSTONED`，不落行（ATT-15/28） |
| `s9_att2_audit_fail_closed`（加分） | PASS | 触发器致 audit insert 失败 → 500 `E_AUDIT_UNAVAILABLE`，不返回文件字节；移除后恢复 |
| `s9_att2_error_mapping`（加分） | PASS | `E_HASH_FORMAT/E_SIZE/E_ENTITY/E_CHUNK_INDEX/E_QUOTA_EXCEEDED/E_FILE_TOO_LARGE`；无 413/416/429/507 |
| `s9_att2_sync_filter`（加分） | PASS | rep 只看到自己 scope 普通行；admin 看到 3 行（含 internal）；游标推进后空 |
| `s9_att2_legacy_gate`（退回修复 F1） | PASS | rep 传 internal 403 且 0 E15/0 文件；manager/director 读 admin 的 internal 403+denied；admin 200+E19 export；rep 读他人普通 403 `E_SCOPE`；本人普通 200 |
| `s9_att2_complete_audit_fail_closed`（F2） | PASS | complete 注入 audit 触发器 → 500 `E_AUDIT_UNAVAILABLE`（不再被 `E_SESSION_STATE` 覆盖）、0 E15；移除后重试 201 |
| `s9_att2_range_multi_chunk`（F5） | PASS | 4MiB+5000 两块：跨块边界 206/Content-Range/Length/字节切片；第二块起点；跨块末段 |
| `s9_att2_chunk_body_limit_422`（F8） | PASS | 5MiB 块 body → 422 `E_FILE_TOO_LARGE`（非 413）；正常块仍 204 |
| `s9_att2_unauthenticated_401`（F6） | PASS | 无/坏 Bearer 的新旧下载与 init 均 401 |
| `s9_att2_session_expired`（F6） | PASS | 过期会话 PUT/complete → 404 `E_NO_SESSION` |
| `s9_att2_manager_scope`（F6） | PASS | manager 团队外下载 403 `E_SCOPE`+denied；团队内 200 |
| `s9_att2_epoch_window`（F6） | PASS | blob epoch > `last_backup_epoch` 不 purge；水位追平后 purge |
| `s9_att2_sync_snapshot_since_zero`（F7） | PASS | 迁移前手工 E15+blob+ref（无 change_log）在 `since=0` 快照可见；游标后不重复 |

回归：`s7_extensions_api` 5 passed、`s9_user_admin` 21 passed、`s2_migration` 3 passed。

## 5. 未做 / 降级项

1. **下载令牌** `POST /attachments/:id/download-token` / `GET /blobs/download/:token` 未实现（时间预算优先主线）。**B3 前补**：HMAC 手写实现，secret=`sha256(master||"download-token")`，60s、no-store、每次使用写审计。
2. **`E_RATE_LIMITED` / 每用户 2 上传+2 下载限流**未实现（设计标「若实现」；B2 未启用）。配额只在 init 事务内按 live blob + active upload 求和，未做跨进程预留表。
3. **`ip` 来源**：axum router 未接 `ConnectInfo`，审计优先取 `X-Forwarded-For`/`X-Real-IP` 首跳，缺失记 `unknown`；字段只作追溯、不参与授权。B3/部署需接真实 peer 并按 `TRUST_PROXY` 收敛。
4. **磁盘检查**：Unix 用 `df -kP` 估算可用空间并保留 1GiB；`df` 不可用时跳过（不阻断上传）。未用 `statvfs`（避免新增 libc/平台 FFI）。
5. **v0 兼容下载**：走 `Files::read_blob` + 旧主密钥/AAD 整段解密（旧 `/blob` 行为），未做 v0 流式；v1 全部按块流式。
6. **GC 启动扫描孤儿文件**（`<blob_root>/blob/` 未登记）未实现；仅做 DB 候选 + 会话清理。`reverify`/quarantine 未实现（B2 未要求端点）。
7. `GET /attachments` 对越 scope 父实体返回 **200 空集**（不是 403），以保持 s7 既有用例不回退；资源级 download/init 仍 403。证据中已注明设计与回归的取舍。
8. KEK 轮换（`att_kek_rotate`）/主密钥丢失隔离（`att_key_lost`）未实现；`load_kek` 已按 `kek_id` 解包，轮换只需重包 CEK 的后台任务（B2 之外）。
9. `complete` 失败（审计失败等）会回滚 DB，但已 assemble 的新 blob 文件按代码路径删除；进程崩溃留下的孤儿由未来 GC 扫描兜底（未实现，见 6）。
10. 旧 `GET /blob/:id` 已按 B2 口径改造（见 §8 F1），与 `/attachments/:id/content` 同判；两者并存到 B3 后旧路由 410。旧上传仍不产生 `attachment_ref`/change_log（B3 410），故旧上传内容不在 `GET /attachments` 与增量同步中，直到 B3。
11. **change_log 历史**：0005 未回填 `change_log`（B2 之前已存在的 ref 没有历史变更行）；运行时由 `GET /sync/attachments?since=0` 全量快照兜底（F7），增量历史仍从 B3 起。**0005 单步回滚**（v6→v5）因 `ALTER TABLE ADD COLUMN` 不可重入无法重放；框架只支持全量 down→up，已验证。

## 6. 建议 verifier 重点看

1. `server/src/attachments.rs` 的 `complete` 事务：E15/ref/blob 计数、change_log、E19 create 是否同事务；`deduplicated` 与 ref 复用分支。
2. 下载 `ChunkStream`：Range 从覆盖 start 的块起裁切、块内 offset 计算、审计 success 先写后流式、`Drop`/错误时补 `result=error`。
3. 权限：内部附件 admin-only（D7）、ref→父实体 scope（contact/contract/activity 经 account）、列表/sync 裁剪；非 admin 不因普通 scope 放行 internal。
4. `core/src/crypto.rs` 的 AAD/nonce 绑定与 98B header 偏移；`core/src/files.rs` 的 K1 路径校验。
5. `core/src/store/custom.rs` 三个新助手是白名单外最小改动，仅为通过 R-002；确认未引入跨表 UPDATE。
6. GC 条件 `ref_count=0 + MAX(deleted_at)<=cutoff + epoch<=last_backup_epoch`，dry_run 无副作用。

## 7. 退回修复记录（REVIEW F1–F10）

| 项 | 修复 | 落点 |
|---|---|---|
| F1（严重） | 旧 `POST /blob` / `GET /blob/:id` 与 `/attachments` 同判：`legacy_authorize` 统一做 internal admin-only + M6 模块位 + 父实体 scope；上传前校验（被拒 0 E15/0 文件）、成功后 E19 create；下载成功先写 E19 export 再取字节，失败 403 + E19 denied（含 ip/reason）。manager/director 读 internal 现为 403 | `server/src/attachments.rs`（`legacy_*` 助手）、`server/src/http.rs`（`upload_blob`/`download_blob`） |
| F2 | complete 审计失败保留 `E_AUDIT_UNAVAILABLE`（错误自带 details，`app_reason` 不再覆盖；Err 分支特判） | `attachments.rs` complete |
| F3 | GC 候选逐条单事务：`deleting`→删文件→`purged`→`storage_usage`→E19；删文件失败 `drop(tx)` 回滚到 `complete`，下轮可重试（`remove_key` 对 NotFound 幂等）。过期会话清理也单事务并写 E19（`blob_upload`/`delete`/`expired`） | `attachments.rs::gc` |
| F4 | v1 `complete` 新 blob（非 dedup）在事务内 `storage_usage.blob_total += size`；测试断言计数 = `SUM(live blob.size_bytes)` | `attachments.rs::complete` |
| F5 | 新增 >4MiB 多块 Range 用例（跨块边界、第二块起点、跨块末段），断言 206 + Content-Range/Length + 字节切片 | `server/tests/s9_attachments.rs` |
| F6 | 补 `unauthenticated_401`、`session_expired`、`manager_scope`、`epoch_window` 四条；`legacy_gate` 覆盖 ATT-23/44 及 manager/director 分支 | 同上 |
| F7 | `GET /sync/attachments?since=0` 改为全量快照：直接查 live `attachment_ref` join blob，按父 scope/internal 裁剪；`next_since=MAX(change_log.seq)`；`since>0` 仍走 change_log。补「迁移前 E15+ref+blob 存量可见、游标后不重复」用例 | `attachments.rs::sync` |
| F8 | `put_chunk` body 提取器改为 `Result<Bytes, BytesRejection>`，超 `DefaultBodyLimit` 映射 422 `E_FILE_TOO_LARGE`（不新增 413） | `attachments.rs::put_chunk` |
| F9（未修） | 流式下载在 `poll_next` 内同步文件 I/O、complete/put 持写锁做文件 I/O：性能风险，列入 B4 压测（`spawn_blocking`/`tokio::fs`/锁外拼装） | 残余 |
| F10 | 本文件补充修复记录与用例数字；`SUMMARY.md`/`CONTEXT.md` 由主会话补 | `s9/evidence/b2/` |

## 8. 结论

建议 **PASS**（主线 9 条 + 6 条加分 + 9 条退回修复用例全绿；workspace 0 failed；fmt/静态检查通过）。未做项均为设计允许的 B2 后置或 B3 前补，不阻塞 B2 冻结 API。
