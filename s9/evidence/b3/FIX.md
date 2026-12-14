# S9.B3 验收后修复（verifier 一般 finding F1–F6）

> 依据：`s9/evidence/b3/REVIEW.md`（结论 PASS，6 项一般 finding）。主会话在收口前修复，未改变 verifier 结论中的白名单与 8 个必测用例语义。
> 修复 commit 见 `git log -1 --oneline`；修复后重跑定向测试、desktop 测试与 full-gate（结果见文末）。

## 修复清单

| finding | 问题 | 修复 |
|---|---|---|
| F1 | `HttpAttachmentTransport` 用 `read_to_end` 且 `complete:true` 恒真：真实 HTTP 中断返回 Err，已收字节丢失，真实网络续传不可达 | 改为 64KiB 分块循环读；读错误时返回 `Ok(BlobReply{complete:false, body:已收字节})`，客户端写 partial，下一轮 `Range: bytes=N-` 续传 |
| F2 | `downloading` 状态从不写入 | `process_one` 在发起下载前写 `state=downloading`；`process` 的 eligible 条件接受 `downloading`，崩溃/重启后可重试 |
| F3 | 403 一律永久失败，与 design §5「403 E_RATE_LIMITED 退避」不符 | 403 且 `details.reason=E_RATE_LIMITED` 走暂时失败（指数退避）；其余 403/404/409/422 仍永久失败 |
| F4 | `cache_quota_bytes` 定义未使用 | `GcReport.quota_exceeded` 按 `bytes_after > cache_quota_bytes` 计算并返回；引用中的 blob 按设计绝不淘汰，超配额只报告（在 SUMMARY §5 记录边界） |
| F5 | desktop 仅接 3 命令，无法读取内容 | 新增 `attachment_read_cached`（profile 密钥解密 + SHA 校验，base64 返回查看器）与 `attachment_read_internal`（仅 admin、在线、内存校验，不落盘）；注册进 `invoke_handler`；抽 `active_profile_key(Boot)` 复用密钥加载 |
| F6 | `read_internal_online` 未校验 `is_internal` | 增加校验：非内部附件调用该接口返回 `E_INTERNAL_ATTACHMENT` 校验错误（正常附件走 `read_cached`） |

## 修复后验证

```text
cargo test -p crm-core --test s9_attachment_client   → 15 passed / 0 failed（新增 rate-limit/downloading/internal-online/quota 4 例）
cargo fmt --all --check                              → exit 0
cargo fmt --manifest-path desktop/src-tauri/Cargo.toml --check → exit 0
cargo test --manifest-path desktop/src-tauri/Cargo.toml       → 见 desktop-test.log（修复后）
bash s9/scripts/full-gate.sh b3 --skip-desktop       → 见 full-gate.out（修复后）
```

## 未修/边界（非阻断，移交后续单元）

- 401 的「refresh 后重试」由宿主 token 刷新负责，本客户端按永久失败处理；真正的 401 刷新属 A1/A4 会话层。
- `GcReport` 不淘汰引用中的 blob（配额超限只报告）；LRU 只对无引用缓存生效。
- 真实 200MB HTTP 端到端与 kill -9 演练未跑；`HttpAttachmentTransport` 仍是整响应入内存（200MB 峰值约 200MB+密文副本）。
- `attachment_read_internal` 目前经 IPC 以 base64 交给 WebView（仅内存）；生产查看器应改 memfd/管道（design §4.4），属 UI 查看器单元。
