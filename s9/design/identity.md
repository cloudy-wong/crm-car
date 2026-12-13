# S9.0A 身份 / 租户 / 权限设计

> 基线 tag `s8.4d`（`c4a69d9`）。本文只描述 S9-A 多用户改造，不改 S8.4 既有行为。
> 引用只写 `文件:行号`，不复制需求原文；需求 ID 见 `requirements/X-brief.md`。

## 1. 范围与已确认决策

本设计覆盖：用户管理 API/UI、`user/team/role` 身份同步、桌面多 profile、本地权限/掩码对齐、
`owner_id/team_id` 受控同步、离线拒绝、单用户库迁移、威胁模型。

已确认决策（`s9/STATE.md` §1，不再讨论）：

| 项 | 决策 |
|---|---|
| 隔离 | 一人一 profile、一进程一活 profile；切换账号必须退出；首登联网；profile 解锁密码独立 |
| 管理 | 仅 admin 开号；Web 管理 UI；无邮件找回/2FA/SSO；最后 admin 保护 |
| 权威 | `user/team/role` 以 server 为权威；桌面离线不得开号/改身份 |
| 权限 | 本地 RBAC/scope/字段掩码与 server 对齐；server 每请求重新裁决 |
| 归属 | `owner_id/team_id` 受控同步；离线被拒不静默回滚，标 `rejected(server)` + 原因 |
| 角色 | 5 个系统角色只读（admin/director/manager/rep/viewer），S9 不做角色编辑器 |

## 2. 现状与差距

| 能力 | 现状 | 差距 |
|---|---|---|
| 表结构 | `team/role/user` 已有（`migrations/0001_init.sql:13-76`）；`device/session/password_history` 已有（`:577-610`）；`audit_log`（`:454-471`）；`change_log`（`:534-548`）；`cache_epoch`（`:626-630`） | 无需新建业务表；需补管理索引与幂等键复用 |
| 认证 | `POST /auth/login`、lock 5 次/15min（`server/src/auth.rs:197-270`）；device token 校验（`:150-178`） | 无改密后强制吊销、无会话列表/撤销 |
| 路由 | 业务路由见 `server/src/http.rs:71-136`；`/auth/me` 在 `:183` | **无 `/admin/users`、`/admin/teams`、`/admin/audit`** |
| 角色写入 | 仅 `set_user_role`（`core/src/store/mod.rs:557-607`） | 无建号/禁用/解锁/重置密码/设备撤销 |
| 权限 | 角色矩阵 `core/src/rules.rs:10-57`；scope `:64-71`；字段可见性 `:114-123`；掩码 `:136+`；转交校验 `:77-93` | 无身份 epoch、无 owner/team 变更的受控入口 |
| 同步 | push 幂等（`core/src/sync.rs:153-180`）、逐条校验（`:182+`）、pull（`:791-803`）；本地驱动表 `migrations/0003_sync_client.sql:13-31` | 身份不走业务 `table_for`；需专用 `GET /sync/identity`、应用顺序与 FK 处理 |
| Web | 页面仅 accounts/pipeline/dashboard/import/conflicts/settings（`web/src/App.tsx:10-86`）；token 只在内存（`web/src/api.ts:145-172`） | 无用户管理页；无 admin 路由守卫 |
| 桌面 | 单主密钥引导 `desktop/src-tauri/src/keyboot.rs:1-120`；活动库单例 `lib.rs:365-377` | 无 profiles 目录、无 per-profile 密钥、无跨进程单实例锁、无端口隔离 |
| 审计 | `write()` 同事务审计（`core/src/store/mod.rs:234-266`） | `audit_log.action` CHECK 无用户管理动作，需复用现有枚举（见 §3.2） |

## 3. 方案

### 3.1 数据结构与迁移 0004（仅补索引/不改 22 表列）

```sql
-- 0004_identity_admin.sql（可逆）
CREATE INDEX ix_user_status ON user(status) WHERE deleted_at IS NULL;
CREATE INDEX ix_user_role   ON user(role_id) WHERE deleted_at IS NULL;
CREATE INDEX ix_session_user ON session(user_id, created_at);
CREATE INDEX ix_device_user  ON device(user_id, revoked_at);
CREATE INDEX ix_audit_at     ON audit_log(at);
PRAGMA user_version = 4;
```

- 身份实体直接复用 `user/team/role/device/session`，**不建映射表**；迁移期映射仅用于旧单用户库（§6）。
- 管理操作幂等键复用 `sync_applied`：key=`admin:<Idempotency-Key>`，`result_json` 存首次响应；
  重复请求返回原响应，不重复建号/审计。
- `audit_log.action` 不扩枚举：用户管理写 `create/update/permission_change/delete`，
  以 `entity_type` ∈ `user|team|role|session|device` 区分；拒绝写 `result=denied`、`reason`=错误码。

### 3.2 用户管理 API 契约（server，全部要求 Bearer + role=admin）

| 方法/路径 | 请求要点 | 成功 | 主要错误 |
|---|---|---|---|
| `GET /admin/users?q=&status=&team_id=&limit=50&cursor=` | 过滤/分页 | 200 `{items:[user],next_cursor}`；`user` 不含 `password_hash` | 403 `DENIED` |
| `POST /admin/users` | `{login,display_name,email,role_id,team_id,manager_id?,locale?}` | 201 `{user,temp_password,must_change_pwd:true}` | 422 `VALIDATION` + `details.reason=E_DUP_LOGIN/E_DUP_EMAIL/E_TEAM_INACTIVE/E_ROLE_INVALID`；409 `CONFLICT` 仅唯一约束已落库时 |
| `GET /admin/users/:id` | — | 200 `{user,sessions,devices,last_audit}` | 404 `NOT_FOUND` |
| `PATCH /admin/users/:id` | 同上可子集；`role_id/team_id/status` 触发 epoch | 200 `{user,permissions_epoch}` | 409 `CONFLICT`（`details.reason=E_LAST_ADMIN`）；422 同上 |
| `POST /admin/users/:id/status` | `{status:"active"\|"disabled"}` | 200 `{user}` | 409 `CONFLICT`（`details.reason=E_LAST_ADMIN`）；409 `CONFLICT`（`details.reason=E_OWNER_HAS_ACTIVE_RECORDS`） |
| `POST /admin/users/:id/reset-password` | `{}` | 200 `{temp_password,must_change_pwd:true,revoked_sessions:n}` | 403 `DENIED` |
| `POST /admin/users/:id/unlock` | `{}` | 200 `{user}`（清 failed_attempts/locked_until） | 404 `NOT_FOUND` |
| `POST /admin/users/:id/sessions/revoke` | `{session_id?}\|{all:true}` | 200 `{revoked:n}` | 404 `NOT_FOUND` + `details.reason=E_SESSION_NOT_FOUND` |
| `DELETE /admin/users/:id/devices/:device_id` | — | 200 `{revoked:1}`；写 `revoked_at` | 404 `NOT_FOUND` |
| `GET /admin/teams`、`POST /admin/teams`、`PATCH /admin/teams/:id` | `{name,parent_id?,leader_id?,active?}` | 200/201 `{team,path}` | 422 `VALIDATION`（`E_TEAM_CYCLE/E_TEAM_DEPTH`）；409 `CONFLICT`（`details.reason=E_TEAM_HAS_USERS`） |
| `GET /admin/roles` | — | 200 `{items:[{id,code,name,scope,is_system}]}`；只读 | — |
| `GET /admin/audit?actor_id=&action=&entity_type=&from=&to=&limit=50&cursor=` | 只追加表查询 | 200 `{items,next_cursor}` | 403 `DENIED` |

统一约束：

1. **最后 admin**：目标 `role.code=admin && status=active` 且为最后一个时，`disable/删除/降级/locked` 一律
   409 `CONFLICT`，`details.reason=E_LAST_ADMIN`。
2. **建号/重置**：server 生成 16 字符临时密码，仅响应体返回一次；存 Argon2id(m=64MB,t=3,p=4)；
   `must_change_pwd=1`、`pwd_changed_at=now`、写 `password_history`；重置时吊销全部 `session` 与 `device`。
3. **禁用**：吊销全部 session+device；若其名下存在未终结数据（account/opportunity/task 未 deleted 且 owner_id=该用户），
   返回 409 `CONFLICT`、`details.reason=E_OWNER_HAS_ACTIVE_RECORDS` 并附各类计数；必须先在转交入口转出。
4. **审计事件**（全部同事务，失败即回滚）：

| 操作 | action | entity_type | result | reason |
|---|---|---|---|---|
| 建号 | create | user | success | — |
| 改资料 | update | user | success | 字段名列表 |
| 改角色/团队/状态/重置密码/撤销会话/设备 | permission_change | user/session/device | success | 变更摘要（不含密码/token） |
| 最后 admin 拒绝 | permission_change | user | denied | `E_LAST_ADMIN` |
| 越权访问管理 API | permission_change | user | denied | `DENIED` |

5. **响应投影**：所有 `user` JSON 固定白名单，绝不返回 `password_hash/failed_attempts/locked_until`。
6. **错误契约与现有实现一致**：`error` 取 `ErrorCode::as_str()`（`core/src/foundation.rs:366-378`），
   HTTP 由 `http_status()` 决定（`:380-390`）：`VALIDATION/REQUIREMENT` 422、`DENIED` 403、
   `NOT_FOUND` 404、`CONFLICT` 409、`UNAUTHORIZED` 401、`LOCKED` 423、`INTERNAL` 500；**无 400**。
   领域原因放 `details.reason`（`E_DUP_LOGIN/E_LAST_ADMIN/E_OWNER_*` 等），不新增顶层错误码枚举。
7. 错误体统一 `{error,message,details}`（`server/src/error.rs:38-43`；Web 读 `body.error`，`web/src/api.ts:169`）。

UI 契约（Web，React）：

- 路由：`settings` 页增加「用户管理」tab；仅 `role=admin` 渲染；直接访问非 admin 显示 403 空态。
- 列表列：login/display_name/role/team/status/last_login_at/设备数；行操作：编辑、重置密码、
  禁用/启用、解锁、撤销会话、撤销设备、查看审计。
- 建号/重置成功后一次性弹层显示临时密码，提供复制，关闭后不再可取（服务端不存明文）。
- 最后 admin 的禁用/降级按钮 disabled，tooltip `E_LAST_ADMIN`；尝试强改由服务端 409 兜底。
- 所有 403/409/422 展示 `error` + 中文 message + `details.reason`；403 不泄露目标是否存在。

### 3.3 身份同步（user/team/role）

- **只下行**：server 是唯一写入方。桌面 push 身份实体一律 `PushStatus::Rejected`，
  reason `E_IDENTITY_SERVER_AUTHORITY`；不建 conflict（非并发问题）。
- **拉取**：新增 `GET /sync/identity?since=<seq>`，返回 `{seq,epoch,roles,teams,users}`；
  数据源仍是 `change_log`（`:534-548`），过滤 `entity in ('role','team','user')`。
  `payload` 用显式白名单投影，**不含** `password_hash/failed_attempts/locked_until`。
- **应用顺序**（客户端单事务）：role → team（按 `path` 段数升序，父先子后）→ user；
  缺 FK 的记录暂存 `sync_identity_stage`（复用 `sync_state` 前缀 `identity:stage:`），
  下次拉取重试；3 次仍失败 → `sync_state('identity:error')` + UI 警告，不丢数据。
- **删除**：`deleted_at` 墓碑；team 删除前 server 校验无 active 用户/子团队
  （409 `CONFLICT`，`details.reason=E_TEAM_HAS_USERS`）。
- **权限 epoch**：`cache_epoch` 增加 `identity:user:<id>` 与 `identity:global`；
  role/team/status/manager 变更、team 树移动时递增。**兼容现有字段名**：`/auth/me` 继续返回
  `permissions_epoch`（`web/src/api.ts:181` 已读），同值别名 `identity_epoch`；`/sync/identity` 返回
  `identity_epoch`。客户端读 `permissions_epoch ?? identity_epoch`；两者都缺时每次登录/401 全量刷新。
  刷新时机：登录、401 refresh 后、请求返回 `DENIED`、`/sync/identity` 的 epoch 与本地不一致、窗口重新聚焦（≥5min）。
- **冲突**：身份无行级冲突；本地镜像被 server 覆盖。业务行保留旧 `owner_id` 指向禁用用户时，
  UI 显示「归属已禁用」，由 §3.5 转交流程处理。
- **复用口径**：`since/seq` 严格递增（`core/src/sync.rs:791-803`）；`change_id` 幂等沿用
  `sync_applied`（`:551-555`）；不新增游标表。身份**不复用** `table_for` 及 push/pull/apply 共享分支，
  走独立 `identity_apply` 与白名单投影；桌面 push 身份仍在入口拒绝，避免与业务实体混淆。

### 3.4 桌面 profile 与多用户

目录（`$XDG_DATA_HOME` 缺省 `~/.local/share`）：

```text
crm-car/
  profiles/<ulid>/{profile.json(0600), crm.db, master.key(可选，0600), .lock}
  config/active-profile        # 只存 ulid
  runtime/active.lock          # flock，进程生命周期持有
```

`profile.json` 字段：`profile_id,user_id,login,display_name,role_code,scope,server_url,
device_id,port,sync_since,identity_epoch,key_source,unlock_salt,unlock_hash,created_at,last_used_at`。

- **一人一 profile**：`user_id` 唯一索引；重复登录同一用户复用；不同用户不同目录/密钥。
- **一进程一活 profile**：启动即 `flock(runtime/active.lock, LOCK_EX|LOCK_NB)`；失败返回
  `E_PROFILE_LOCKED` 并聚焦已有窗口，不打开第二个库。
- **独立密钥**：Secret Service `service=crm-car, account=profile:<ulid>`；不可用时
  回退 `profiles/<ulid>/master.key`（0600），沿用 `keyboot.rs:68-120` 的分级策略；
  不同 profile 密钥不共享、不迁移。
- **独立 device token**：Secret Service `crm-car/device:<ulid>`，server 只存 SHA-256（`0001_init.sql:582`）。
- **独立游标**：`sync_state` 在各自 `crm.db` 内，互不影响。
- **独立端口**：`port = 18000 + (crc32(profile_id) % 1000)`，占用则 +1 最多 20 次，写回
  `profile.json`；仅绑 `127.0.0.1`，本地 API 必须带 profile token。
- **登录/切换/退出**：
  1. 首登（联网）：`POST /auth/login`（带 `device_id?`）→ 创建 profile 目录与密钥 → 设置
     **profile 解锁密码**（Argon2id，独立于 server 密码）→ 注册设备 → 拉 identity → 拉业务变更。
  2. 已建 profile：启动显示解锁框；解锁后若 token 过期则静默 refresh；离线则只读并标 `offline`。
  3. 退出：`POST /auth/logout` → 关闭 DB、清内存 token、释放 flock、清空 active-profile。
  4. 切换：先退出再登录另一账号；**不**在同一进程打开第二个 profile。
- **profile 解锁密码独立**：只校验本地 `unlock_hash`，不联网；忘记时用恢复码重包主密钥
  （`core/src/crypto.rs` 现有恢复码能力），不重置 server 密码。

### 3.5 本地权限/掩码、owner/team 受控同步

- **权限快照**：`/auth/me` 返回 `{role,scope,permissions_epoch,identity_epoch,permissions:{modules_hash,fields:{tax_no,mobile,amount,internal_note,internal_attachment}}}`；
  桌面与 Web 都用同一快照渲染，不各自硬编码。
- **本地预判**：离线写前用快照做 `role_can/scope_allows` 预判（`core/src/rules.rs:10-71`）；
  预判通过才入队，预判拒绝直接提示，不入队。
- **server 最终裁决**：每次请求 `load_user` + `mask_entity_json`（`server/src/http.rs:31-66`、`rules.rs:136+`）；
  本地快照过期不影响安全，最多显示旧按钮。
- **掩码口径**（`core/src/rules.rs:152-177` 实测）：viewer 手机尾 4 位、税号全掩码（`core/src/rules.rs:158-161`）；
  rep **仅当 `owner_id==actor.user_id && in_scope`** 时手机全码，其余（**含同 team 他人**）尾 4 位；
  rep 税号一律尾 4 位；合同金额/内部备注/内部附件仅 admin/director/manager 可见。
  A5 **不改此口径**，只把同一规则搬到本地预判与 UI 提示；若后续要改，单独立项并同时改 server 与测试。
- **离线缓存边界**：只缓存 server 已裁剪后的行；被移除字段本地不存在，离线不可“还原”；
  内部附件不进本地（0B 方案 C）；掩码字段更新若 server 判 denied，静默忽略并写审计（约束 6）。
- **owner/team 变更**：新增 `PATCH /accounts/:id/owner`（及 opportunity/contract/task 同类端点），
  body `{owner_id,team_id?,reason?,base_row_version}`；权限判定**直接复用** `rules::validate_transfer`
  （`core/src/rules.rs:77-93`，与 `core/tests/r007_transfer.rs:6-16` 一致）：
  目标必须 `active`；**同团队转交 rep 也允许**（仍受模块 U 与 scope 约束）；跨团队仅 director/admin，
  或 scope=`team_tree` 且目标团队在本人子树内。错误：目标非 active → 422 `VALIDATION`
  `details.reason=E_OWNER_INACTIVE`；跨团队无权限 → 403 `DENIED`（message 含「跨团队」）；
  `base_row_version` 不匹配 → 409 `CONFLICT` 并进 conflict 表。
  客户端**不得**在普通 upsert 里自报 `owner_id/team_id`（server 对这两个字段做“仅转交端点可写”白名单）。
- **离线拒绝 UX**：push 返回 `Rejected` 时，`sync_entity.state='rejected'`（`0003_sync_client.sql:24-27`）
  + `last_error`=`E_OWNER_DENIED|E_OWNER_INACTIVE|E_OWNER_SCOPE`（同步层原因码，不是 HTTP `error`）；
  UI 红点列表展示「被服务端拒绝」，
  可查看原因、重新提交、放弃并拉取 server 版本；**不静默回滚、不丢本地内容**。

## 4. 权限与安全（含威胁模型）

服务端最终裁决项：登录/锁定、RBAC 模块矩阵、scope、字段可见性、owner/team 合法性、状态机、审计。
本地只做预判和显示，任何本地缓存都不作为授权依据。

威胁模型（同机）：

| 威胁 | 防护 | 防不住（明确写清） |
|---|---|---|
| 其他 OS 用户读 profile | 目录 0700、文件 0600、Secret Service 按 login keyring 隔离、端口仅 loopback | — |
| 同 uid 其他进程/恶意软件 | 密钥只经 Secret Service/恢复码；日志与证据脱敏；token 不落明文 | **防不住**：同 uid 可读 0600、可请求 Secret Service、可 ptrace/读内存；需要 FDE + 终端锁屏 + OS 账户隔离 |
| 同 uid 读其他 profile | 每 profile 独立密钥/密钥项/端口 token；应用层不打开两个库 | **防不住**：同 uid 可在 keyring 中取到其他 profile 密钥；profile 隔离是“防误用/防串数据”，不是安全边界 |
| 端口被本机进程访问 | 127.0.0.1 + per-profile token | 同 uid 可读 profile.json 获取端口/token |
| 剪贴板 | 敏感值不自动复制；显式复制 60s 后清空；掩码值不可复制 | 剪贴板管理器/同 uid 进程可读 |
| 日志/审计泄露 | 密码/token/税号/手机不写日志；审计存 id 与字段名 | 磁盘取证需 FDE |
| 备份/迁移包 | 加密 + 密钥分离（0C） | 恢复码丢失不可恢复 |

## 5. 失败 / 冲突 / 重试 / 幂等

- **API 幂等**：管理写操作支持 `Idempotency-Key`，24h 内重复返回原响应（`sync_applied` 前缀 `admin:`）。
- **push 幂等**：`change_id` 重复直接返回缓存结果（`core/src/sync.rs:161-176`）。
- **重试**：网络/5xx 指数退避 1s→60s、最多 8 次；401 先 refresh 一次再重试；403/rejected 不自动重试。
- **冲突**：业务行 `base_row_version` 不匹配 → `conflict` 表 + UI 裁决（沿用 S8.4-B）；
  owner 冲突额外标记 `conflict_fields=["owner_id","team_id"]`。
- **会话失效**：session 被撤销 → 下一次请求 401 `UNAUTHORIZED`（`details.reason=E_SESSION_REVOKED`）；
  客户端清 token 回登录页，
  本地未推送队列保留。
- **profile 锁**：第二进程 `E_PROFILE_LOCKED`，退出码 3，不触碰库。
- **身份拉取失败**：保留旧快照，UI 标 `identity_stale`，业务同步暂停（避免用旧权限写入）。

## 6. 迁移与回滚

现有单用户库 → admin profile：

1. 停应用；`VACUUM INTO profiles/<ulid>/crm.db`（保留原库不动）。
2. 生成 `profile.json`：`user_id`=库中唯一 admin、`server_url`、`key_source`、`identity_epoch`；
   把旧 `master.key` 关联到该 profile（Secret Service 项或移动后的 0600 文件）。
3. 校验：`PRAGMA integrity_check=ok`、`user_version=4`、admin 用户存在且唯一、22 表计数非空、
   `audit_log` 可插入（触发器只追加）。
4. 写 `config/active-profile`；启动即进入 admin profile，首次联网刷新 identity。
5. 失败则删除新 profile 目录、保留原库与密钥，写 `migration.log`，应用回退旧单用户路径。

其他用户：**不迁移**。首次登录建空 profile（无旧库），先拉 identity，再按 scope 分页拉业务数据，
游标写 `sync_state`，可中断续拉；迁移期若旧库无 admin 用户，启动时强制建 admin（一次性临时密码 + 首登改密）。

回滚：删除 `config/active-profile` 与 profile 目录，恢复原库路径与密钥；server 侧只多出审计与 identity
change_log 行（只追加，不回滚）。

## 7. 验收矩阵

> 设计期无实测，结果列一律「待实现」。证据目录 `s9/evidence/<unit>/`。

| 需求 | 用例 ID | 类型 | 命令或操作 | 预期结果 | 证据路径 |
|---|---|---|---|---|---|
| S9-A1 / 0A-1 | s9_a1_create_ok | 正 | `cargo test -p crm-server s9_a1_create_ok` | 201，返回一次性临时密码，must_change_pwd=1，audit(create,user) | s9/evidence/s9.a1/ |
| S9-A1 | s9_a1_create_denied | 反 | rep 调 `POST /admin/users` | 403 DENIED，audit(result=denied)，无新行 | s9/evidence/s9.a1/ |
| S9-A1 | s9_a1_dup_login | 反 | 重复 login 建号 | 422 VALIDATION + details.reason=E_DUP_LOGIN，仅 1 行 | s9/evidence/s9.a1/ |
| S9-A10 | s9_a1_last_admin_disable | 反 | 禁用唯一 active admin | 409 CONFLICT + details.reason=E_LAST_ADMIN，状态不变，audit denied | s9/evidence/s9.a1/ |
| S9-A10 | s9_a1_last_admin_ok | 正 | 两个 admin 时禁用其一 | 200，permissions_epoch 递增 | s9/evidence/s9.a1/ |
| S9-A1 | s9_a1_disable_active_owner | 反 | 禁用仍有未终结客户的用户 | 409 CONFLICT + details.reason=E_OWNER_HAS_ACTIVE_RECORDS + 计数 | s9/evidence/s9.a1/ |
| S9-A1 | s9_a1_reset_revoke | 正 | 重置密码 | 200，旧 session/device 全失效，401 UNAUTHORIZED + details.reason=E_SESSION_REVOKED | s9/evidence/s9.a1/ |
| 0A-1 UI | s9_a2_admin_ui_ok | 正 | admin 打开 settings/users | 列表+建号弹层，临时密码仅显示一次 | s9/evidence/s9.a2/ |
| 0A-1 UI | s9_a2_admin_ui_403 | 反 | rep 直接访问 /admin/users | 403 空态，无数据泄露 | s9/evidence/s9.a2/ |
| S9-A2 | s9_a3_identity_downlink | 正 | server 建 user，桌面 pull | `/sync/identity` 返回，顺序 role→team→user，本地可见 | s9/evidence/s9.a3/ |
| S9-A2 | s9_a3_identity_push_reject | 反 | 桌面 push user 变更 | Rejected E_IDENTITY_SERVER_AUTHORITY，无 conflict | s9/evidence/s9.a3/ |
| S9-A2 | s9_a3_team_fk_order | 正 | 先建子团队再建用户 | 缺父时暂存，下轮成功，无 FK 错误 | s9/evidence/s9.a3/ |
| S9-A2 | s9_a3_epoch_bump | 正 | 改角色/团队 | identity:user:<id> 递增，`/auth/me` 的 permissions_epoch 与 identity_epoch 同值 | s9/evidence/s9.a3/ |
| S9-A3 | s9_a4_profile_isolation | 正 | 两用户各登录一次 | 两目录、两密钥、两 token、两游标、端口不同 | s9/evidence/s9.a4/ |
| S9-A3 | s9_a4_second_instance | 反 | 同 profile 启第二进程 | 退出码 3 E_PROFILE_LOCKED，库文件未被写 | s9/evidence/s9.a4/ |
| S9-A3 | s9_a4_switch_requires_exit | 反 | 未退出直接切账号 | 拒绝并提示先退出 | s9/evidence/s9.a4/ |
| 0A-3 | s9_a4_unlock_pwd_local | 正 | 断网后用 profile 密码解锁 | 进入只读，不请求 server | s9/evidence/s9.a4/ |
| S9-A4 | s9_a4_first_login_online | 反 | 无 profile 且断网首登 | 拒绝并提示需联网首登 | s9/evidence/s9.a4/ |
| S9-A5 | s9_a5_actor_self | 正 | rep 登录后 push | change_log.device_id/token 属该 rep，审计 actor=rep | s9/evidence/s9.a5/ |
| S9-A5 | s9_a5_actor_forged | 反 | body 伪造 actor_id | 被忽略，审计仍为 token 用户 | s9/evidence/s9.a5/ |
| S9-A6 | s9_a5_mask_rep | 正 | rep 读本人负责客户 | 手机全码、税号尾 4 位、内部备注缺失 | s9/evidence/s9.a5/ |
| S9-A6 | s9_a5_mask_same_team | 反 | rep 读同团队他人客户 | 手机尾 4 位（不得全码）、税号尾 4 位 | s9/evidence/s9.a5/ |
| S9-A6 | s9_a5_mask_viewer_denied | 反 | viewer 写金额字段 | 静默忽略 + audit(denied)，不落库 | s9/evidence/s9.a5/ |
| S9-A6 | s9_a5_epoch_refresh | 正 | 降权后下一次请求 | 立即按新权限裁剪（R-016） | s9/evidence/s9.a5/ |
| R-007 / S9-A7 | s9_a6_owner_ok | 正 | manager 在 scope 内转交 | 200，owner/team 更新，审计 | s9/evidence/s9.a6/ |
| S9-A7 | s9_a6_owner_cross_team | 反 | rep 跨团队转交 | 403 DENIED（message 含「跨团队」），不变 | s9/evidence/s9.a6/ |
| S9-A7 / R-015 | s9_a6_owner_inactive | 反 | 转交给 disabled 用户 | 422 VALIDATION + details.reason=E_OWNER_INACTIVE | s9/evidence/s9.a6/ |
| S9-A7 | s9_a6_owner_client_forge | 反 | 普通 upsert 自带 owner_id | server 以白名单拒绝/忽略，写审计 | s9/evidence/s9.a6/ |
| S9-A8 | s9_a6_rejected_visible | 正 | 离线改归属被拒 | sync_entity=rejected + reasons(E_OWNER_*)，UI 红点，本地内容保留 | s9/evidence/s9.a6/ |
| S9-A8 | s9_a6_rejected_no_silent | 反 | 被拒后拉取 | 不自动覆盖本地、不静默删除 | s9/evidence/s9.a6/ |
| S9-A9 | s9_a4_migrate_legacy | 正 | 旧单用户库启动 | 生成 admin profile，integrity ok，数据计数一致 | s9/evidence/s9.a4/ |
| S9-A9 | s9_a4_migrate_rollback | 反 | 迁移校验失败 | 回滚旧库路径，原库不变 | s9/evidence/s9.a4/ |
| 0A-6 | s9_a4_threat_doc | 正 | 评审 §4 表 | 同 uid 防不住项逐条列明 | s9/evidence/s9.0a/ |
| 0A-8 | s9_a4_matrix_review | 正 | 本表逐行核对 | 每需求 ≥1 正 + 1 反 | s9/evidence/s9.0a/ |

覆盖：EXECUTION-CONTRACT S9-A 10 条 + 本单元 9 项；正例 17、反例 17。
其中「威胁模型」「矩阵评审」是设计评审项，只列正例；其余需求均 ≥1 正 + 1 反。

## 8. 风险、边界与不做项

- **不做**：自定义角色/权限编辑器；邮件找回、2FA/SSO；Windows/Android 多 profile；
  跨设备 profile 同步；同 uid 恶意进程防护；离线开号。
- **边界**：profile 隔离只防误用/串数据，不防同 uid；server 不可达时不能首登/拉身份；
  identity 全量拉取在大团队（>500 人）需分页，本期按 30 人规模设计。
- **依赖**：A1→A2；A1/A3→A4→A5→A6；A5 是 B1 压测前置；内部附件可见性依赖 0B 方案 C。
- **风险**：旧客户端仍固定 admin actor（S8.4 行为）→ S9-A5 必须端到端改 token 绑定；
  `audit_log.action` CHECK 不含新动作 → 已用现有枚举规避，避免重建表；
  team 树移动触发大量 epoch 递增 → 用单条 `identity:global` + 子树用户批量更新，事务内完成。

## 9. 分阶段实现建议

| 单元 | 落地内容 | 出口 |
|---|---|---|
| A1 | `0004` 索引；`server/src/admin.rs`（新）；`/admin/users|teams|roles|audit`；last-admin；审计 | `server/tests/s9_user_admin.rs` 正反例全绿 |
| A2 | `web/src/AdminUsers.tsx` + api 方法；403/禁用态；i18n | `web/src/s9_user_admin.test.tsx` |
| A3 | `GET /sync/identity` + 专用白名单投影；不改 `table_for`/push/pull/apply 共享逻辑；顺序/FK/epoch；桌面 mirrors | `core/tests/s9_identity_sync.rs` |
| A4 | profile 目录/密钥/token/端口/flock；登录/切换/退出；迁移 | `core/tests/s9_profiles.rs` + 桌面脚本 |
| A5 | push 的 actor 一律取 token 绑定用户（忽略 body `actor_id`），denied 审计记本人；`permissions_epoch` 下发与兼容；本地预判；掩码对照（含同团队手机尾 4 位） | `s9_permissions.rs` + HTTP 对照 |
| A6 | owner/team 专用端点；白名单；rejected UX；冲突裁决 | `s9_owner_transfer.rs` + e2e |

顺序：A1 → A2 与 A3 可并行（不共享文件）；A4 → A5 → A6 串行。
