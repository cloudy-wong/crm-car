# S9.B3 上下文与决策

## 范围

- 仅 B3 客户端：下载队列、按需/预取、断点续传、并发预算、退避、SHA-256 校验、离线排队、内部附件方案 C 的客户端侧、本地加密缓存、配额/GC、桌面命令接线。
- 不做：server 端点、迁移/新表、web、真实端到端演练、memfd 查看器。

## 读取的文件

1. `s9/prompts/units/b3.md`
2. `s9/design/attachments.md` §3.2/§3.3/§3.4/§4.4/§5/§7（矩阵 ATT-40/41/42/51）
3. `core/src/ports.rs`、`core/src/files.rs`、`core/src/crypto.rs`（`encrypt_attachment`/`decrypt_attachment`/`storage_key_for`）
4. `core/src/foundation.rs`（`Clock`/`AppError`/`sha256_hex`/`FixedClock`/`parse_iso`）
5. `core/src/store/mod.rs`（`Db`）、`core/src/store/accounts.rs`（`create_account` 返回枚举）
6. `migrations/0001_init.sql`（attachment DDL）、`migrations/0003_sync_client.sql`（sync_state）、`migrations/0005_attachments_blob.sql`
7. `core/src/testkit.rs`（Fixture/actors/tempdir）、`core/src/profile.rs`（`ProfileManager::active/load_key`）
8. `desktop/src-tauri/src/lib.rs`（`Local`/`with_local`/`Boot`/`invoke_handler`/`start_local_server`）
9. `server/src/attachments.rs::content`、`server/src/http.rs` 路由（确认 `GET /attachments/:id/content` 与 reason 映射）

## 关键决策

| 决策 | 理由 |
|---|---|
| 状态全部放既有 `sync_state`，不建 `attachment_transfer` 表 | 任务硬要求「不新增表/迁移」；B2 设计里的 0006 客户端表在本单元冻结为 sync_state JSON |
| 每次 UPSERT 单条 autocommit | 避免长事务/长写锁；客户端单线程 |
| partial 仍用 `Files` 逻辑键 + 分块 AES-GCM | DB 无绝对路径（K1/K3），partial 无明文；AAD 绑 hash/idx/offset 防拼接 |
| internal 永不写 Files | 方案 C：客户端无 CEK；admin 在线只内存返回 |
| 非 admin enqueue 也写 `blocked` 状态 | UI 可见并留原因；`process` 不会调用 transport |
| hash 不符先立即重下 ≤2 次 | 覆盖「坏包重下成功」，第 3 次 failed 防死循环 |
| GC 删除所有无 live 引用的缓存项 | 满足用例 8 的墓碑回收；被引用项按计数保留，配额上限下不删引用 |
| `read_internal_online(id, transport)` 带 id | API 任务书漏写 id；单客户端服务多附件，必须显式定位 |
| 桌面 token 仅命令参数内存使用 | 不写日志/不落盘；`HttpAttachmentTransport` 只有 `server/token/online` 字段 |

## 工具调用与 token 估算

- 读取：提示词+设计 2 次、代码/迁移/桌面 6 次、CRUD 签名确认 3 次。
- 编辑：ports/files/lib、attachment_client、测试、desktop、修复 4 次。
- 门禁：定向测试 2 次、desktop 测试 1 次、workspace 后台 1 次、fmt 2 次。
- 估算：约 30–35k tokens（含编译输出），工具调用约 20 次（≤25）。
