# S9.B3 附件客户端 — 独立验收 REVIEW

> 分支 `s9/b3-attachment-client`；HEAD `f5751b8`（父 `737dd5b`）；`master` 仍在 `737dd5b`（未动）。
> 本审查只读：未改代码/测试，未 merge/tag/commit，未动 `s9/queue`。

## 结论：**PASS**

8 个必测用例全部存在且断言有实质；白名单、方案 C、加密落盘、退避、GC 均达标。发现 6 项**一般** finding（非阻断，建议后续单元修），无严重 finding。

## A. 白名单 — PASS
`git diff master...HEAD --name-only` 恰为：`core/src/attachment_client.rs`、`core/src/files.rs`、`core/src/lib.rs`、`core/src/ports.rs`、`core/tests/s9_attachment_client.rs`、`desktop/src-tauri/src/lib.rs`、`s9/evidence/b3/{CONTEXT,SUMMARY}.md` — 全部在白名单内。`desktop/src-tauri/Cargo.lock` 无 diff；migrations / store / server / web / requirements / specs / design 无改动。`git status --porcelain` 仅 `?? s9/evidence/b3/full-gate.out`（主会话并发产物，未提交）。

## B. 8 个必测用例 — 全 PASS，断言真实

| # | 用例 | 结果 | 关键断言（core/tests/s9_attachment_client.rs 行） |
|---|---|---|---|
| 1 | `s9_att3_download_resume_after_interrupt` | PASS | 首包 `complete=false` → `pending`/`bytes_done==12`（107-109）；第二次 `calls()==[(id,None),(id,Some(12))]`（125-128）；206 起点 12；`read_cached` 字节相等且 SHA 一致（122-124） |
| 2 | `s9_att3_hash_mismatch_redownload` | PASS | 坏包后 `state!="ready"`、`E_HASH_MISMATCH`、`hash_attempts==1`、`!files.exists(storage_key)`（149-153）；好包后 `ready` 且 SHA 一致（157-161） |
| 3 | `s9_att3_offline_queue_then_resume` | PASS | 离线 `pending`+`E_OFFLINE`+`attempts==1`+`next_retry_at`，`calls()` 空（180-187）；按注入时钟推进后在线 → `ready`（189-198） |
| 4 | `s9_att3_internal_admin_offline_blocked` | PASS | admin 离线 `blocked_online`+`E_NEED_ONLINE`（218-219）；`read_cached` denied、`!exists`（221-223）；**确实做了递归明文搜索**：`dir_contains` 递归遍历 tempdir 全部文件（48-65、224-227） |
| 5 | `s9_att3_internal_non_admin_masked` | PASS | rep+viewer 均 `blocked`+`E_INTERNAL_ATTACHMENT`；`transport.calls()` 空（247）；无 blob；`read_internal_online` denied（249-251） |
| 6 | `s9_att3_no_block_local_crud` | PASS | pending 期间 `store::create_account` 成功（276-291）；事后 state 仍 `pending`（295） |
| 7 | `s9_att3_storage_key_no_abs_path` | PASS | storage_key 与 partial 键过 `validate_storage_key`、无前导 `/`、无 `/mnt/`（325-333）；遍历 `sync_state` 全部 key/value 断言无绝对路径（338-355） |
| 8 | `s9_att3_gc_keeps_referenced_blob` | PASS | live 时 `removed==0/kept==1` 且文件在（375-378）；墓碑后 `removed==1`、文件删除、state=`evicted`、`cached_bytes==0`（387-392） |

附加 3 例同样有实质断言：403 永久失败不再调用（396-424）、密文篡改后删除缓存并 `failed/E_BLOB_CORRUPT`（427-453）、导出 JSON 含 state 与 prefetch 往返（456-473）。

## C. 内部附件方案 C — PASS
- 非 admin 在**调用 transport 之前**被拦：`enqueue` 247-257、`process` 344-354、`read_internal_online` 741-745。
- `process` 对 internal 直接 `continue`（344-371），不会落盘；`apply_body` 另有 internal 防御分支（493-497）。
- `read_internal_online` 只返回内存且校验 SHA-256（752-767），不写 Files/partial/`att_cache`。
- admin 离线置 `blocked_online`（355-364）；`read_cached` 对 internal 先拒绝（682-687），无缓存可读。
- 全仓无 internal 写 Files 的路径（`put_blob_at` 仅 500/581，581 只用于 normal partial）。

## D. 断点续传 / 加密落盘 — PASS（代码层）
- partial 分块 AES-256-GCM，随机 nonce，AAD=`hash|idx|offset`，写入 `u32 LE 明文长度|nonce|密文+tag`（557-582）；读取逐块解密并校验长度（584-635）→ 磁盘无明文。
- partial 键为逻辑键 `partials/<hash>.part`（`core/src/files.rs:257-259`），过 `validate_storage_key`。
- 最终 blob：先 SHA-256 比对（475-491），通过后才 `encrypt_attachment(profile key)` → `put_blob_at(storage_key)` → 删 partial（499-502），hash 不符绝不写最终键。
- 206 起点校验 `content_range_start==Some(offset)`（428-431）。
- `read_cached` 解密后再校验 SHA-256，失败删除缓存并置 `failed/E_BLOB_CORRUPT`，不返回错误明文（697-733）。

## E. 失败 / 重试 — PASS
403/404/409/422 永久 `failed`、不再自动调用（435-439、541-547，用例 9 证）；网络/离线/5xx → `pending` + 退避（412-444、525-539），指数 1s→60s、±20% jitter、`max_attempts=8`（514-523、528）；`next_retry_at` 用注入 `Clock`（533-535）；每次 `sync_state` 单条 autocommit UPSERT（164-171），`process` 无 `BEGIN` 大事务。

## F. 状态 / 可见 / 导出 — PASS（F2 见 findings）
`DownloadState.state` 覆盖 pending/downloading/ready/failed/blocked/blocked_online/evicted（59-60）；`list_states`/`export_states_json`（188-207）可用；`att_prefetch` 开关 + `prefetch_all` 仅 normal live 行（279-314）；「需在线」「被服务端拒绝」以 `E_NEED_ONLINE`/`E_INTERNAL_ATTACHMENT` reason 码暴露并由导出 JSON 带出（用例 11）。

## G. 配额 / GC — PASS（F4 见 findings）
默认 `cache_quota_bytes=2GiB`（50）；LRU 用 `last_used_at`（646-651、773）；引用计数查 live attachment 行（777-786），`gc` 不删被引用（用例 8）；`read_cached` 更新 `last_used_at`（704-706）。

## H. desktop 接线 — PASS（F1/F5 见 findings）
新增块 `desktop/src-tauri/src/lib.rs:433-593`：Bearer + `Range: bytes=n-`、状态/`Content-Range`/`Retry-After` 透传；token 只进内存，仅 `eprintln!` 连接错误，不落日志；3 个命令 `attachment_enqueue/process/states` 已注册（1664-1666）；`attachment_process` 的 MasterKey 经 `Boot.manager → ProfileManager.store.load_key`（533-548），非前端传参。

## I. 命令与结果（本 verifier 实跑）
- `cargo test -p crm-core --test s9_attachment_client` → **11 passed; 0 failed; 0 ignored**（0.45s），与 SUMMARY 一致。
- `cargo fmt --all --check` → **exit 0**。
- `cargo test --manifest-path desktop/src-tauri/Cargo.toml` → **未跑**：主会话并行跑 desktop 测试，避免争锁（按指派记录；未独立核验 SUMMARY 的 lib 8/8）。
- 未跑 `cargo test --workspace` / `full-gate.sh` / web/static（按指派避免争锁）。

## Findings

| F | 严重度 | 文件:行 | 问题 | 证据 / 复现 |
|---|---|---|---|---|
| F1 | 一般 | `desktop/src-tauri/src/lib.rs:456-470` | `http_blob_reply` 恒置 `complete:true`，且 `read_to_end` 遇截断直接 Err 丢字节。真实网络中断永远产生不了 partial，`Range` 续传只在 mock 的 `complete=false` 下可达（每次实际从头重下，不丢数据，但「断点续传」在真实 HTTP 下失效） | 查看 456-478；用例 1 仅脚本化 `complete:false`。修法：按 `Content-Length`/206 已收长度返回 `complete=false`+部分 body |
| F2 | 一般 | `core/src/attachment_client.rs:397` | `downloading` 状态只被统计、从不写入（全文件仅 397 一处），UI 无「下载中」态 | `grep -n '"downloading"' core/src/attachment_client.rs` 仅 1 处 |
| F3 | 一般 | `core/src/attachment_client.rs:435-439` | 所有 403 一律永久 failed；design §5:249 要求 `403 E_RATE_LIMITED` 走退避重试，401 先 refresh 一次。当前 401 落入 `_` 分支被当瞬时错误重试 8 次，均与设计不符 | 构造 403 `details.reason=E_RATE_LIMITED` 或 401 回复即可复现 |
| F4 | 一般 | `core/src/attachment_client.rs:40、50` | `cache_quota_bytes` 只定义/默认，全仓无读取点；无「超配额按 LRU 淘汰」逻辑，`gc` 只清无引用项，缓存可无上限增长 | `grep -rn cache_quota_bytes core/src` 仅结构体与 Default |
| F5 | 一般 | `desktop/src-tauri/src/lib.rs:511-593` | 只接 3 命令，未暴露 `read_cached`/`read_internal_online`：桌面端目前**无法真正读取**普通附件离线内容或 internal 在线内容（仅测试可达） | 命令清单与 invoke_handler 1664-1666 |
| F6 | 一般 | `core/src/attachment_client.rs:736-768` | `read_internal_online` 未校验 `row.is_internal`，admin 对普通附件调用会用「内部」通道绕过本地缓存/GC；无安全泄露，但语义可收紧 | 调用 `read_internal_online(normal_id)` 返回内容且不写缓存 |

## 残余风险（区分阻断/非阻断）
- **对后续 UI/真实网络为阻断（B3 验收口径内非阻断）**：F1 真实 HTTP 续传不可达；F5 桌面无读取命令，内部附件「在线查看」/普通附件「离线打开」尚未打通。
- **非阻断**：未做真实 server HTTP 端到端与 kill -9 演练（ATT-51 仅以「无明文残留」间接覆盖）；`process` 并发为单轮取 `max_concurrent` 条、未起线程；GC 只清 `att_cache` 登记项，孤儿 blob 未扫；internal admin 在线时状态停留 `pending` 而非专门态；`read_partial` 全量解密入内存（200MB 上限下峰值偏高）；LRU 无配额淘汰（F4）。

## 建议（不阻断收口）
F1/F5 建议在 B4 或 UI 单元前修；F3 的 `E_RATE_LIMITED` 例外、F4 配额淘汰、F2 `downloading` 写入可作为小修一并处理。收口前请主会话独立复核 desktop 测试结果。
