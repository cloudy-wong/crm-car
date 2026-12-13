# S9 路线图（14 个会话单元）

> 一个单元 = 一个独立会话上下文。默认串行；只有 `S9.0A/0B/0C` 三个**只读设计**可并行。
> 代码单元共享文件时绝不并行；受控并行代码默认关闭。

## 阶段总览

```
S9.0A 身份/租户/权限设计 ─┬─> A1 用户管理 API -> A2 UI
                          └─> A3 身份同步 -> A4 桌面 profile -> A5 权限对齐 -> A6 归属/拒绝
S9.0B 附件设计 ───────────────────────────────> B2 附件服务端/协议 -> B3 附件客户端
S9.0C 容灾设计 ───────────────────────────────> B4 容灾实现
A5 + B2 ─> B1 30 人并发（压测在 A5 后；B2 不阻塞 B1）
所有单元 ─> S9.12 整合、报告、tag s9
```

## 单元清单

| 单元 | 标题 | 产出 | 依赖 | 门禁/证据 | tag |
|---|---|---|---|---|---|
| **S9.0A** | 身份/租户/权限设计 | `design/identity.md`：用户管理、身份同步、profile、权限缓存、迁移、威胁模型 | 无 | 设计评审（独立 verifier） | `s9.0a` |
| **S9.0B** | 附件同步设计 | `design/attachments.md`：blob 协议、CEK/方案 C、断点续传、GC、权限 | 无 | 设计评审 | `s9.0b` |
| **S9.0C** | 容灾设计 | `design/dr.md`：S3/SFTP、密钥托管、保留、演练、RTO 2h 步骤 | 无 | 设计评审 | `s9.0c` |
| **S9.A1** | 用户管理 API | server：用户 CRUD、角色/团队、临时密码、禁用、撤销会话/设备、审计、last-admin 保护 | 0A | 新增 `server/tests/s9_user_admin.rs`；全量门禁 | `s9.a1` |
| **S9.A2** | 用户管理 UI | Web：admin 用户管理页；403/只读；i18n；组件测试 | A1 | `web/src/s9_user_admin.test.tsx`；全量门禁 | `s9.a2` |
| **S9.A3** | 身份同步 | 协议扩展 `user/team/role`（或映射表）、顺序/FK、权限 epoch、冲突策略 | 0A/A1 | `core/tests/s9_identity_sync.rs`；全量门禁 | `s9.a3` |
| **S9.A4** | 桌面 profile/多用户 | 一人一 profile、独立密钥/token/端口、登录/切换/退出、迁移、锁 | A3 | `core/tests/s9_profiles.rs` + desktop 手测/脚本 | `s9.a4` |
| **S9.A5** | 权限/掩码对齐 | 本地 RBAC/scope/字段掩码/权限刷新；与 server 口径一致 | A4 | `s9_permissions.rs` + HTTP 对照 | `s9.a5` |
| **S9.A6** | 归属/转交 + 离线拒绝 | `owner_id/team_id` 受控同步；冲突；`rejected(server)` UX | A5 | `s9_owner_transfer.rs` + e2e | `s9.a6` |
| **S9.B1** | 30 人并发 | 读池/WAL/busy_timeout/短事务；29+1 虚拟用户 30min；P95/错误率报告 | A5 | `scripts/s9_load.sh` + `deliverables/evidence/s9-load.json` | `s9.b1` |
| **S9.B2** | 附件服务端/协议 | blob 上传/下载/分块/校验/去重/CEK/方案 C/GC/权限/备份 | 0B/A5 | `server/tests/s9_attachments.rs` + 真实 TCP | `s9.b2` |
| **S9.B3** | 附件客户端 | 桌面按需下载/断点续传/离线排队/内部附件屏蔽/预取 | B2 | `core/tests/s9_attachment_client.rs` + desktop 手测 | `s9.b3` |
| **S9.B4** | 容灾实现 | S3+SFTP 加密快照、保留、密钥托管、MinIO 自建、恢复演练、监控 | 0C/B2 | `scripts/s9_dr_drill.sh` + 恢复清单 | `s9.b4` |
| **S9.12** | 整合与报告 | 合并、全量门禁、主 `STATUS`/报告 §4/§8/§10/§11、tag `s9` | 全部 | `s9/scripts/full-gate.sh` + `verify.py` | `s9` |

## 每单元的建议上下文

- 设计单元：读 `STATE`、`CONTRACT`、`design/` 现状、2–5 个相关源码文件；产出 1 份设计文档 + ≤500 字摘要。
- 代码单元：读 `STATE`、`CONTRACT`、对应设计节、6–10 个目标文件（带行号范围）；产出代码 + 测试 + 证据摘要。
- 验收单元：只读 diff + 门禁日志；不读全仓。

## 并行策略

| 可并行 | 条件 | 示例 |
|---|---|---|
| 只读设计 | 不改代码 | 0A/0B/0C 同时起 3 个设计子代理 |
| 只读审计 | 不改代码 | 安全/迁移/性能评审 |
| 受控代码 | 文件不重叠、主会话批准、独立 worktree | 仅在前端与脚本等独立文件时考虑，默认不做 |

**不可并行**：`core/src/store/`、`migrations/`、`core/src/sync*.rs`、`server/src/http.rs`、`web/src/App.tsx` 的修改；A3 与 A4/A5/A6 串行。

## 超单元拆分（防上下文爆）

单元过大时先拆，不硬塞一个会话：

| 原单元 | 拆分 |
|---|---|
| A4 桌面 profile | A4a profile/密钥/锁/端口；A4b 登录/切换/迁移 |
| B2 附件服务端 | B2a 上传/下载/校验/分块；B2b CEK/方案 C/GC/权限 |
| B4 容灾 | B4a S3/SFTP/保留/加密；B4b 恢复演练/监控/MinIO |

触发条件：预计 >8 个文件、跨 2 个模块、含 2 个迁移、或预计 >20 次工具调用。

## 里程碑

| 里程碑 | 完成标志 |
|---|---|
| M1 身份可用 | A1/A2/A3 通过；admin 可开号、Web 登录、桌面拉到身份 |
| M2 多用户桌面 | A4/A5/A6 通过；rep/manager/admin 三视角、转交、离线拒绝 |
| M3 边界达标 | B1/B2/B3/B4 通过；30 人压测、附件、容灾演练 |
| M4 交付 | S9.12 全量门禁+报告+tag `s9` |
