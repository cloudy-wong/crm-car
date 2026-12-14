# S9.B3 附件客户端 — 实现摘要（待验收）

> 分支：`s9/b3-attachment-client`（从 master `737dd5b` 开出）
> 单元：B3 客户端（ATT-40/41/42/51）。未 merge、未打 tag、未改 master/server/web/migrations。

## 1. 改动文件（全部在白名单内）

| 文件 | 改动 |
|---|---|
| `core/src/attachment_client.rs`（新） | 下载队列、断点续传、SHA-256 校验、退避、内部附件屏蔽、缓存读取、配额/GC |
| `core/src/ports.rs` | 新增 `BlobReply`、`AttachmentTransport`、`MemoryTransport`（可脚本化 replies + calls + online） |
| `core/src/files.rs` | 新增 `partial_storage_key(hash)` → `partials/<hash>.part` |
| `core/src/lib.rs` | 仅 `pub mod attachment_client;` |
| `desktop/src-tauri/src/lib.rs` | `HttpAttachmentTransport`（ureq 2，Bearer/Range，token 不落日志）+ 3 个命令接线 |
| `core/tests/s9_attachment_client.rs`（新） | 11 个验收用例 |
| `s9/evidence/b3/*.md` | 本证据 |

未改 `core/src/profile.rs`、`core/src/sync_client.rs`（无需改）；未改白名单外业务源码。
`desktop/src-tauri/Cargo.lock` 被 `cargo test` 自动补上既有的 `futures-util` 依赖行，属生成物，提交前已还原（见 §6）。

## 2. 接口

- 端口：`AttachmentTransport::download(id, Option<range>) -> Result<BlobReply>`、`is_online()`；`MemoryTransport::{new,push,set_online,calls}`。
- 客户端：`AttachmentClientConfig`（2GiB / 并发 2 / 8 次 / 1s→60s）、`AttachmentClient{db,files,key,actor,clock,cfg}`。
- 方法：`enqueue`、`process`、`state`、`list_states`、`export_states_json`、`read_cached`、`read_internal_online(id, transport)`、`set_prefetch`、`prefetch_enabled`、`prefetch_all`、`gc(now)`、`cached_bytes`。
  - `read_internal_online` 额外带 `attachment_id`（单客户端多附件，必须有 id 才能定位；其余签名按任务书）。
- 状态：`sync_state` 的 `att_state:<id>`（JSON）、`att_prefetch`、`att_cache:<hash>`；全部单条 autocommit UPSERT，无长事务。
- partial：`partials/<hash>.part`，格式 `u32 LE 明文长度 | nonce(12) | 密文+tag`，AAD=`<hash>|<idx>|<offset>`，profile MasterKey，AES-256-GCM。

## 3. 关键行为

- 断点续传：先读 partial 明文长度作为 offset；`download(id, Some(offset))`；206 校验 `content_range_start==Some(offset)`；`complete=false` 时密文追加 partial、`pending`、更新 `bytes_done`。
- 完整到达：明文 SHA-256 == `content_hash` 后才 `encrypt_attachment` → `put_blob_at(storage_key)` → 删 partial → `att_cache` → `ready`。hash 不符丢弃 partial，`E_HASH_MISMATCH`，≤2 次立即重下，第 3 次 `failed`。
- 失败：transport Err / 离线 / 500/503 → `pending` + `E_OFFLINE`/`E_HTTP_n`，指数退避 ±20%，8 次后 `failed`；403/404/409/422 → 永久 `failed`，reason 优先从响应 JSON 取。
- 内部附件：非 admin `blocked/E_INTERNAL_ATTACHMENT`，从不调用 transport；admin 离线 `blocked_online/E_NEED_ONLINE`；admin 在线仅 `read_internal_online` 内存返回，校验 SHA-256，不写 Files/缓存/partial。
- 读取：`read_cached` 对 internal 直接 denied；解密后再校验 SHA-256，不符删除缓存并 `failed/E_BLOB_CORRUPT`。
- GC：`COUNT(*) FROM attachment WHERE content_hash=? AND deleted_at IS NULL > 0` 即保留；无引用删除 Files 最终键 + `att_cache` 行，状态置 `evicted`。
- 并发预算：每轮 `process` 只取 `pending` 且 `now>=next_retry_at` 的前 `max_concurrent` 条（按 `updated_at` 升序），单线程语义。

## 4. 测试清单（11/11 PASS）

命令：`cargo test -p crm-core --test s9_attachment_client`

| # | 用例 | 结果 | 关键断言 |
|---|---|---|---|
| 1 | `s9_att3_download_resume_after_interrupt` | PASS | 首包 `complete=false` → pending/bytes=12；第二次 Range=12、206；ready 且逐字节一致；calls=`[(id,None),(id,Some(12))]` |
| 2 | `s9_att3_hash_mismatch_redownload` | PASS | 坏包后非 ready + `E_HASH_MISMATCH`、hash_attempts=1、无最终 blob；好包后 ready、calls=2 |
| 3 | `s9_att3_offline_queue_then_resume` | PASS | 离线 pending/`E_OFFLINE`/attempts=1/next_retry_at；推时钟后恢复 ready |
| 4 | `s9_att3_internal_admin_offline_blocked` | PASS | admin 离线 `blocked_online`/`E_NEED_ONLINE`；read_cached denied；无 blob；tempdir 无明文 |
| 5 | `s9_att3_internal_non_admin_masked` | PASS | rep+viewer：blocked/`E_INTERNAL_ATTACHMENT`；transport.calls 空；read_internal_online denied；无 blob |
| 6 | `s9_att3_no_block_local_crud` | PASS | 附件 pending 时 `store::create_account` 成功，状态仍 pending |
| 7 | `s9_att3_storage_key_no_abs_path` | PASS | storage_key/partial 键逻辑键；sync_state 键值无 `/mnt/`、无前导 `/`、无 tempdir 路径 |
| 8 | `s9_att3_gc_keeps_referenced_blob` | PASS | live 引用时 removed=0/kept=1；墓碑后 removed=1、blob 删除、state=evicted |
| 9 | `s9_att3_server_403_permanent_no_retry` | PASS | 403→failed、reason=`E_INTERNAL_ATTACHMENT`、不再调用 |
| 10 | `s9_att3_read_cached_tamper_selfheal_failed` | PASS | 密文篡改→`E_BLOB_CORRUPT`、删除缓存、failed |
| 11 | `s9_att3_export_states_json_contains_state` | PASS | 导出含 id 与 `"state":"pending"`；prefetch 开关往返 |

## 5. 门禁结果

| 命令 | 结果 |
|---|---|
| `cargo test -p crm-core --test s9_attachment_client` | **PASS 11/11**（0.55s），日志 `s9/evidence/b3/attachment-client-test.log` |
| `cargo test --workspace` | **PASS 298/298**（基线 287 + 新增 11），`EXIT:0`，日志 `s9/evidence/b3/workspace-test.log` |
| `cargo test --manifest-path desktop/src-tauri/Cargo.toml` | **PASS**（lib 8/8 + 0/0），含新增命令编译 |
| `cargo fmt --all --check` | **PASS** |
| `cargo fmt --manifest-path desktop/src-tauri/Cargo.toml --check` | **PASS** |
| `pnpm --dir web test` | 跳过：无 web 改动 |

## 6. 残留边界 / 风险

- 未做真实 HTTP/桌面端到端：`HttpAttachmentTransport` 仅编译与既有桌面测试验证；未用真实 server 跑下载。建议 verifier 补一条桌面/HTTP 冒烟。
- `process` 的并发预算是单轮取 N 条的语义，未起线程；多轮由调用方驱动。
- 内部附件仅覆盖「不落盘/屏蔽/离线 blocked」，未实现 memfd 交给查看器（属 UI 层，B3 未要求）。
- GC 只清理 `att_cache` 登记项；未登记孤儿 blob 不在本单元范围。
- `Cargo.lock` 的 `futures-util` 行是既有 lock 漂移，cargo 自动补写；已还原，不纳入提交。
- 未 merge / 未打 tag / 未改 s9/queue。

## 6. 验收后修复

verifier 首轮 PASS（`REVIEW.md`）但列 6 项一般 finding；主会话已修复并新增 `FIX.md`：真实 HTTP 分块读保留已收字节（F1）、`downloading` 状态（F2）、403 `E_RATE_LIMITED` 退避（F3）、`quota_exceeded`（F4）、桌面 `attachment_read_cached`/`attachment_read_internal` 命令（F5）、`read_internal_online` 校验 internal（F6）。修复 commit `df1555b`；delta 复核见 `REVIEW-round2.md`。
