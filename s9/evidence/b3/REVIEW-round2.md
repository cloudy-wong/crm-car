# S9.B3 附件客户端 — delta 复核（round 2）

> 基线 `f5751b8` → 新 commit `df1555b`（父 `f5751b8`，分支 `s9/b3-attachment-client`，未 merge/tag）。
> 只读复核；仅写本文件。`REVIEW.md` 未改。

## 结论：**PASS**

6 项一般 finding 均有真实代码修改，无严重回归；11 个既有用例仍全绿、fmt 干净。新增 1 项需移交的数据边界（internal base64 IPC，非阻断 B3 收口）与 1 项覆盖缺口（delta 无回归用例）。

## delta 白名单
`git show df1555b --stat`：`core/src/attachment_client.rs`、`desktop/src-tauri/src/lib.rs`、`s9/evidence/b3/FIX.md` — 均在白名单内；无 `Cargo.lock`/migrations/server/web 改动。`base64 = "0.22"` 为 desktop 既有依赖，故未动 lock。

## F 逐条状态

| F | 状态 | 证据（df1555b 后） |
|---|---|---|
| F1 | **PASS** | `desktop/src-tauri/src/lib.rs:460-486`：`read_to_end` 改为 64KiB 循环 `read`；`Err(_)` 置 `complete=false` 并保留已收 `body`，不再丢字节。`attachment_client.rs` 的 `apply_body` 在 `complete=false` 时写加密 partial 并 `pending`，下一轮以 `offset=prefix.len()` 发 `Range`。真实 HTTP 续传路径成立（仍无端到端用例） |
| F2 | **PASS** | `attachment_client.rs:422-426` 在下载前写 `state=downloading` 并 autocommit；`:375` eligible 条件改为 `pending || downloading`，崩溃后 `downloading` 无 `next_retry_at` 会被再次选中重试。UI 可导出该态 |
| F3 | **PASS** | `attachment_client.rs:443-451`：403 且 `details.reason=="E_RATE_LIMITED"` → `temporary_failure`（指数退避）；其余 403/404/409/422 仍 `permanent_failure`。`reason_from_body` 优先取 `details.reason`，可命中 |
| F4 | **PASS（部分）** | `attachment_client.rs:104` 新增 `GcReport.quota_exceeded`；`:834` 以 `bytes_after > cache_quota_bytes` 计算。配额首次被使用，但仍是**只报告不淘汰**：引用中的 blob 按设计不删，未引用项仍由 `gc` 全清（FIX.md 已声明边界） |
| F5 | **PASS** | `attachment_read_cached`、`attachment_read_internal` 新增并注册（`desktop/src-tauri/src/lib.rs:586-641、1738-1740`）；`active_profile_key` 抽公共函数，`attachment_process`/`read_internal` 均经 ProfileManager 取 MasterKey；`read_cached` 用 `local.db.key()`（Db 以 profile key 打开，同源，与既有 enqueue/states 一致）。`read_internal_online` 仍未写 Files/partial/cache，internal 不落盘语义未破 |
| F6 | **PASS** | `attachment_client.rs:763-768`：`!row.is_internal` 时返回 `E_INTERNAL_ATTACHMENT` 校验错误，普通附件只能走 `read_cached` |

## 新增/残余风险

1. **internal base64 IPC（一般；对后续查看器单元为阻断）**：`attachment_read_internal` 把完整明文经 `bytes_base64` 传入 WebView（`desktop/src-tauri/src/lib.rs:618-641`）。满足「无持久文件」，但不满足 design §4.4「只经 memfd/管道流式交给查看器」；明文进入 JS 堆，可能被 devtools/内存转储/日志插件看到。仍需在查看器单元改 memfd/管道，B3 内部不落盘结论不变。
2. **delta 无回归用例（一般）**：`git show df1555b --name-only` 无测试文件；F2/F3/F6 的新分支、F1 的桌面读取循环、F5 的两个命令均无自动化覆盖。11 个旧用例全过只证明未回归，不证明新逻辑正确。建议补 3 条 core 单测（downloading 写入与重试、403 `E_RATE_LIMITED` 退避、非 internal 调 `read_internal_online` 被拒）。
3. **F1 边界（一般）**：`read` 的任何 `Err`（含 `Interrupted`）都按连接中断处理；立即断连会产生空 partial 文件（读取 offset=0，无正确性影响）；未按 `Content-Length`/206 交叉校验，短包最终靠 SHA-256 兜底；响应仍整包入内存（200MB 峰值）。
4. **F5 密钥一致性（观察，非新增）**：`attachment_read_cached` 走 `local.db.key()` 而非 `active_profile_key`；若某 profile 的 DB key 与 ProfileManager key 未来分叉，则解密失败。当前 `init_local_db` 用同一 key 打开 Db，风险低。
5. **F4 语义**：`quota_exceeded` 不触发任何淘汰动作；仅 UI/监控可见。与「引用中不淘汰」一致，但「超配额 LRU 淘汰」仍未实现。

## 命令与结果

- `cargo test -p crm-core --test s9_attachment_client` → **11 passed; 0 failed; 0 ignored**（0.38s；编译阶段因主会话 build lock 等待约 3m05s）。
- `cargo fmt --all --check` → **exit 0**。
- desktop 测试未独立跑（主会话并行 full-gate）；`base64` 依赖与新增命令的编译由 FIX.md 声明，建议主会话以 desktop 测试结果复核注册签名。
- 未跑 workspace / full-gate（按指派）。

## 收口意见
delta 修复真实、无严重回归，**维持 PASS**。合并前建议：(a) 主会话确认 desktop 测试绿；(b) 记录 internal base64 IPC 为后续查看器单元的阻断项；(c) 补上述 3 条回归用例（可放 B3 收口后小修，不阻断本次门禁）。
