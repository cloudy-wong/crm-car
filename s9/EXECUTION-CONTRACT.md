# S9 执行契约

> 本文件是 S9 的施工契约，与根目录 `AGENTS.md` 同时生效；冲突时以用户最新指令和根 `AGENTS.md` 为准，并在 `STATE.md` 记录。
> 基线与隔离：从 tag `s8.4d`（`c4a69d9`）开始；S9 代码改动不得破坏 S8.4 的既有行为。

## 1. 已确认需求

### S9-A 多用户
1. 管理员开号 + **Web 用户管理 UI**；仅 admin 可开号；无邮件找回/2FA/SSO。
2. 身份同步：`user/team/role` 以 server 为权威同步到桌面（或经迁移期映射表）；不允许桌面离线开号。
3. 桌面 **一人一 profile、一进程一活 profile**；profile 独立 SQLCipher 密钥、设备 token、同步游标；切换账号必须退出当前 profile。
4. 首次登录联网；profile 解锁密码独立于 server 密码；之后可离线。
5. 按登录用户切换同步 actor/token；push 的 `actor_id`、审计、denied 必须是本人，不再固定 admin。
6. 本地权限与 server 对齐：角色、scope（self/team/team_tree/all）、字段掩码（金额/税号/手机/内部备注）、权限 epoch/刷新。
7. `owner_id/team_id` 受控同步：仅 admin/director/manager 在 scope 内可改，目标必须 active，客户端不能自报；归属冲突进 UI。
8. 离线写入被 server 拒绝时：保留本地、标 `rejected(server)` + 原因，不静默回滚。
9. 迁移：现有单用户库迁入 admin profile；其他用户首次登录建空 profile 并从 server 拉取。
10. 最后一个 admin 不能被禁用/降权/删除；所有用户管理操作写审计。

### S9-B 运行边界
1. **30 人并发**：SQLite 调优 + 压测；基准硬件 4 核/8G/SSD；30 虚拟用户、30 分钟 soak；达标即停，不默认上 Postgres。
2. **附件二进制同步**：全部附件；元数据同步、blob 按需下载、断点续传、SHA-256 校验、内容寻址去重、离线排队、单文件 200MB、GC/墓碑。
3. **内部附件（方案 C）**：server 持有 CEK，admin 下载时 server 解密流式返回；桌面/其他设备**不保存可离线解密的内部附件**；admin 离线也看不到内部附件。
4. **异地容灾 B 档**：加密快照到 S3 兼容对象存储 + SFTP；RPO 15min、RTO 2h；15 分钟快照 + 每日全量 + 保留策略；密钥与 SQLCipher 主密钥分开、管理员离线保管/恢复码，丢失不可恢复；季度恢复演练；无现成异地目标，需一并设计 MinIO 自建方案。

## 2. 非目标

- 2FA/SSO、邮件找回、Windows/Android、HA 自动切换、跨地域双活。
- 附件全量预取/完整镜像。
- 默认迁移 Postgres（仅当 30 人压测不达标再单独立项）。
- 修改 `requirements/` 或 `specs/`。
- 读取/提交 `crm-car-design/`（用户私有，除非明确授权）。

## 3. 仓库与隔离

- S9 编排文件只放 `s9/`；业务代码按阶段分支修改。
- **默认串行**：一个代码单元同一时间只有一个 worker；同一会话不跨两个代码单元。
- 分支命名：代码单元 `s9/<unit>`，如 `s9/a1-user-admin`，从当前 master 开；设计单元（0A/0B/0C）只改 `s9/` 文档，可直接在 master 提交，避免为纯文档制造合并。
- 可选受控并行：只有两个单元互不共享文件、且都通过主会话批准时才用 `git worktree`；worktree 放 `s9/worktrees/<unit>`（已 git 忽略），禁止在 worktree 内再起 worktree。
- 共享 `core/src/store/`、`migrations/`、`core/src/sync*.rs`、`server/src/http.rs` 的改动必须串行。
- 每个代码单元结束必须：跑门禁 → 证据落盘 → 更新 `STATE.md` → 合并/提交 → 打 `s9.<unit>` tag。未收口不得进下一单元。
- 不修改根 `docs/STATUS.md`、`deliverables/施工与验收报告.md`，直到 `S9.12 整合` 单元；S9 过程状态只写 `s9/STATE.md`。这样不会和旧工作流互相干扰。

## 4. 质量门禁

每个代码单元至少：

```bash
cargo test --workspace
pnpm --dir web test
pnpm --dir web exec tsc --noEmit
cargo fmt --all --check
cargo fmt --manifest-path desktop/src-tauri/Cargo.toml --check
python3 scripts/static_check.py --repo .
python3 kit/scripts/verify.py --selftest
python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .
```

涉及桌面壳：`cargo test --manifest-path desktop/src-tauri/Cargo.toml`。
涉及真实进程/同步：对应 `scripts/s9_*.sh` 或既有 `s8_4_*` 脚本。
全量门禁可用 `bash s9/scripts/full-gate.sh <unit>`；日志写 `s9/evidence/<unit>/`，上下文只留摘要。

通过标准：
- 0 failed；静态审计 `ok=true`；verify 硬错误 0、警告 0（或警告在证据中逐条解释）。
- 新增行为有正反例，不只 happy path。
- 迁移可逆、只追加表不变、跨模块 UPDATE 不出现。
- 独立验收子代理 PASS。

## 5. 安全与数据规则

- 密码：Argon2id；长度 ≥12；临时密码 + 首登强制改密；不落明文；不把 token/密钥写进日志/证据。
- 设备 token：每人每设备独立；可撤销；服务端只存 SHA-256。
- 本地 profile 密钥：Secret Service / 恢复码；不同 profile 不同密钥；退出即锁定/关闭。
- 服务端最终裁决：RBAC/scope/字段可见性/状态机/业务规则；本地只做预判与乐观展示。
- 同步不静默丢数据：拒绝/冲突必须可见、可追溯、可导出。
- 附件：传输 TLS；静态 AES-256-GCM；内部附件按方案 C；不因同步绕过 403。
- 备份：加密后上传；密钥分离；恢复演练在干净主机。

## 6. 提交与 tag

- 提交信息：`S9.<unit>: <一句话>`。
- tag：`s9.0a`、`s9.0b`、`s9.0c`、`s9.a1`…`s9.b3`，最终 `s9`。
- 只有一个单元通过门禁+验收后才提交；未通过不提交、不打 tag。
- 不提交：`s9/worktrees/`、`s9/evidence/**/*.log`、临时库、密钥、恢复码。

## 7. 失败处理

- 同一单元实现失败最多退回 1 次；第 2 次仍失败 → 停，写 `STATE.md` 阻塞原因、证据、下一步，向用户报告。
- 不靠“下轮补”结束单元；要么过门禁，要么记录失败。
- 发现需求冲突/不可实现 → 先写 `STATE.md` 与设计文档，再问用户，不擅自扩范围。
