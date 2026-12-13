# S9.A1 用户管理 API · 证据摘要

- 单元：S9.A1（分支 `s9/a1-user-admin`，基于 master；未提交/未合并，由顶层集成）
- 结论：**完成**。迁移可逆、管理 API 全量实现、20 个正反例测试全绿、全量门禁 PASS。

## 改动清单

| 文件 | 行号范围（约） | 内容 |
|---|---|---|
| `migrations/0004_identity_admin.sql` | 1–11 | 仅加 5 个索引 + `PRAGMA user_version=4`；不改 22 表列、不建新表 |
| `migrations/0004_identity_admin.down.sql` | 1–7 | 逆序 DROP INDEX + `user_version=3` |
| `core/src/store/mod.rs` | 7–9、29–38 | 注册 0004 到 MIGRATIONS + `pub mod admin;`（未改既有逻辑） |
| `core/src/store/admin.rs` | 1–1755 | 全部管理域 SQL/事务/审计/epoch/幂等/投影 |
| `server/src/admin.rs` | 1–420 | `/admin/*` HTTP 解析（原始 Bytes → 422）、admin 守卫、幂等外壳、调用 store |
| `server/src/lib.rs` | 1 | `pub mod admin;` |
| `server/src/http.rs` | 4、139–172 | 仅新增 `/admin/...` 路由；既有 `permissions` 路由不动 |
| `server/src/auth.rs` | 57–67、101–110、149–158 | require_ready 加 `E_PASSWORD_CHANGE_REQUIRED`；撤销 session/device 返回 401 + `E_SESSION_REVOKED` |
| `server/tests/s9_user_admin.rs` | 1–1515 | 20 个验收用例 |
| 既有测试版本断言（最小版本号维护） | `core/tests/s2_migration.rs` 143–150/182/213、`core/tests/s8_backup.rs` 115、`core/tests/smoke.rs` 8 | 3/4 迁移数量与 user_version/schema_version 由 3 → 4；未放宽或删除任何断言 |

## API 清单（全部 Bearer + role.code=admin；403 在目标查询前）

- `GET /admin/users?q=&status=&team_id=&limit=&cursor=` → `{items,next_cursor}`
- `POST /admin/users` → 201 `{user,temp_password,must_change_pwd:true}`
- `GET /admin/users/:id` → `{user,sessions,devices,last_audit}`
- `PATCH /admin/users/:id` → `{user,permissions_epoch}`
- `DELETE /admin/users/:id` → `{deleted,permissions_epoch}`
- `POST /admin/users/:id/status` → `{user,permissions_epoch}`
- `POST /admin/users/:id/reset-password` → `{temp_password,must_change_pwd,revoked_sessions}`
- `POST /admin/users/:id/unlock`、`POST /admin/users/:id/sessions/revoke`（`{session_id}`/`{all:true}`）
- `DELETE /admin/users/:id/devices/:device_id`
- `GET/POST /admin/teams`、`PATCH /admin/teams/:id`（停用即删除语义：有 active 用户/子团队 → 409 `E_TEAM_HAS_USERS`）
- `GET /admin/roles`（只读）、`GET /admin/audit?actor_id=&action=&entity_type=&from=&to=&limit=&cursor=`
- 幂等：写端点 `Idempotency-Key` → `sync_applied. change_id=admin:<key>`，24h 重放原 status/body，不重复建号/审计。

## 测试

命令：`cargo test -p crm-server --test s9_user_admin` → **21 passed / 0 failed**
用例：create_ok、create_denied、dup_login、last_admin_disable、last_admin_ok、disable_active_owner、
reset_revoke、list_filter、team_cycle、team_depth、team_has_users、roles_readonly、audit_query、
idempotent、no_secret_projection、unlock、revoke_device、first_login_change、validation_no_400、
migration_reversible、last_admin_permissions_route。

## 复验：旧权限路由 last-admin 绕过修复（verifier 第 1 次退回）

- `core/src/store/mod.rs:577-614`：`set_user_role` 增加 last-admin guard（唯一 active admin 被降级 →
  409 `CONFLICT` + `details.reason=E_LAST_ADMIN`，状态不变，写 `permission_change,user,denied,E_LAST_ADMIN` 审计）；
  `core/src/store/admin.rs:353` 开放 `active_admin_count`。
- `server/src/http.rs:1534-1544`：旧 `PATCH /admin/users/:id/permissions` 非 admin → 403 + `details.reason=DENIED`
  并写 denied 审计；admin 判定移到目标查询之前。
- `server/tests/s9_user_admin.rs:356`：新增 `s9_a1_last_admin_permissions_route`（唯一 admin 旧路由 409/角色不变/
  denied 审计；两个 admin 时旧路由降级成功；非 admin 403 + DENIED 审计）。
- 复验：`cargo test -p crm-server --test s9_user_admin --test r016_permissions` → 21 + 3 passed / 0 failed；
  full-gate PASS。verifier 原始证据 `s9/evidence/a1/verify-last-admin-bypass.log` 已复测不再复现。

## 门禁结果

命令：`bash s9/scripts/full-gate.sh a1 --skip-desktop` → **S9 GATE PASS**
- `cargo test --workspace`：216 passed / 0 failed（含 21 个 A1 用例）
- `pnpm --dir web test` 20/20；`web tsc` ok；`cargo fmt --all --check` ok
- `python3 scripts/static_check.py --repo .`：ok=true（14 项）
- `verify.py --selftest` ok；`verify.py --report` 硬错误 0（247 处测试登记）
- 日志：`s9/evidence/a1/{cargo_test,web_test,web_tsc,fmt,static,verify_selftest,verify_report}.log`（gitignore）

## 已知边界 / 风险

1. 临时密码在 `sync_applied.result_json` 中保留 24h 以支持建号幂等重放（design §3.1 契约），期间具备 DB 读权限者可见；到期后不再重放。
2. `DELETE /admin/users/:id` 仅做 last-admin 保护 + 吊销会话/设备；`E_OWNER_HAS_ACTIVE_RECORDS` 只按 design 在**禁用**时校验（删除守卫未扩展）。
3. 团队"删除"由 `PATCH {active:false}` 表达（design 无 `DELETE /admin/teams` 路由）；子团队按全部未删除子行计数。
4. 未实现自降权单独拒绝（仅 last-admin 兜底）；未实现 owner 转交入口（A6 范围）。
5. 响应投影仍返回 `team_path`/`role_code` 等展示字段；`failed_attempts/locked_until` 仅 DB 可查（按白名单不投影）。
6. 管理入口只接受 `active|disabled`；`locked` 仅由登录失败/解锁流程产生（否则 422 `E_STATUS_INVALID`）。
7. 请求体用原始 Bytes 自解析，JSON 语法错误也返回 422 `E_VALIDATION`（无 400）。
