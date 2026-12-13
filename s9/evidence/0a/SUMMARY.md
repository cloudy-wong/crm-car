# S9.0A 设计摘要（身份/租户/权限）

## 产出

- `s9/design/identity.md`（9 章，约 250 行）
- `s9/evidence/0a/SUMMARY.md`（本文件）
- 按 lead 指令只写这两份；未改 `s9/STATE.md`、未写 `CONTEXT.md`、未 commit/tag。

## 关键决策

1. **不建身份映射表**：直接复用 `user/team/role/device/session`，迁移 0004 只加索引；管理操作幂等复用 `sync_applied`（前缀 `admin:`）。
2. **身份只下行**：`GET /sync/identity?since=` 从 `change_log` 过滤身份实体，客户端按 role→team(父先子后)→user 应用；桌面 push 身份一律 `Rejected(E_IDENTITY_SERVER_AUTHORITY)`，不建 conflict。
3. **权限 epoch 复用 `cache_epoch`**：`identity:user:<id>` + `identity:global`；保留现有 `/auth/me.permissions_epoch` 并加同值 `identity_epoch` 别名，客户端 `?? ` 回退；安全仍由 server 每请求裁决。
4. **管理 API 统一 `/admin/*`**：users/teams/roles/audit；last-admin 409 `E_LAST_ADMIN`；禁用有在途数据的用户 409 `E_OWNER_HAS_ACTIVE_RECORDS`，必须先转交。
5. **审计不扩枚举**：复用 `create/update/permission_change/delete` + `entity_type=user|team|role|session|device`，拒绝写 `result=denied`、`reason`=错误码，避免重建 `audit_log`。
6. **profile 结构**：`profiles/<ulid>/` 独立密钥、device token、游标、端口（18000+crc32%1000）、flock 单实例；切换必须退出；profile 解锁密码只校验本地 Argon2id。
7. **归属受控**：`PATCH /accounts/:id/owner` 等专用端点复用 `validate_transfer`（含 rep 同团队转交）；普通 upsert 禁自报 `owner_id/team_id`；被拒 `sync_entity.state='rejected'` + 原因 + UI 红点，不静默回滚。
8. **威胁模型诚实边界**：防其他 OS 用户与误用；**同 uid 进程/恶意软件防不住**（可读 0600、取 Secret Service、ptrace），需 FDE+锁屏。

## 验收矩阵计数

- 覆盖需求：EXECUTION-CONTRACT S9-A 10 条 + 本单元 9 项任务，共 19 项。
- 用例：34 条（正例 17、反例 17）；除威胁模型/矩阵评审两个设计项只列正例外，其余需求均 ≥1 正 + 1 反。
- 结果列全部为「待实现」；用例 ID 前缀 `s9_a1_/s9_a2_/s9_a3_/s9_a4_/s9_a5_/s9_a6_`。

## 与现有实现的差距

- 无 `/admin/users|teams|audit` 路由（`server/src/http.rs:71-136`）；仅 `set_user_role`（`core/src/store/mod.rs:557`）。
- `sync` 的 `table_for` 不含 `user/team/role`（`core/src/sync.rs:182+`）；无身份应用顺序/FK 处理。
- Web 无用户管理页（`web/src/App.tsx:10-86`）；token 仅内存（`web/src/api.ts:145`）。
- 桌面为单主密钥/单库（`desktop/src-tauri/src/keyboot.rs:1-120`、`lib.rs:365-377`），无 profiles/flock/端口隔离。
- `audit_log.action` CHECK 无用户管理动作，已用现有枚举规避。

## 未决问题 / 风险

1. `Idempotency-Key` 24h 复用 `sync_applied` 需确认清理策略（建议随 change_log 保留窗口）。
2. team 树移动的 epoch 扇出规模（30 人可接受；>500 人需分页/批量）。
3. 旧客户端固定 admin actor（S8.4）必须在 A5 端到端切 token 绑定，否则审计失真。
4. 迁移期旧库无 admin 用户时的建号临时密码分发方式需在 A4 明确（一次性弹窗/环境变量）。
5. 是否允许 admin 编辑 `role.permissions_json`：本设计定为不做（矩阵硬编码在 `core/src/rules.rs:10-57`）。

## 证据路径

- 设计：`s9/design/identity.md`
- 摘要：`s9/evidence/0a/SUMMARY.md`
- 后续实测证据目录：`s9/evidence/s9.a1/`、`s9.a2/`、`s9.a3/`、`s9.a4/`、`s9.a5/`、`s9.a6/`
