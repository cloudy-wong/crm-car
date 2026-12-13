# S9.A1 独立验收记录

- 验收者：fresh verifier（只读），2 轮；日期 2026-12-13。
- 设计依据：`s9/design/identity.md` §3.1/§3.2/§4/§5/§7；任务 `s9/TASKS.md` §S9.A1。

## 第 1 轮：FAIL（1 严重）

- 严重：旧 `PATCH /admin/users/:id/permissions` 无 last-admin 守卫。空库仅 1 个 active admin 时调
  `{"role_code":"rep"}` 返回 200，随后 `/auth/me` 变 rep、管理面 403 永久锁死。
  证据 `s9/evidence/a1/verify-last-admin-bypass.log`。
- 其余必查项通过：owner 保护 + 计数、reset/disable 吊销、401 `E_SESSION_REVOKED`、
  投影无 hash、审计同事务、0004 仅索引可逆、幂等重放、无 400、团队环/深度、角色只读。
- 门禁：定向 20 passed；workspace 215 / 0；web 20/20；static 14 ok；verify hard=0。

## 第 2 轮：PASS

- 实测旧路由：唯一 active admin → 409 + `details.reason=E_LAST_ADMIN`，角色不变，denied 审计 1 条；
  建第二个 admin 后同路由降级 → 200。证据 `s9/evidence/a1/verify2-last-admin-bypass.log`。
- 定向 `cargo test -p crm-server --test s9_user_admin --test r016_permissions`：21 + 3 passed / 0 failed。
- 全量：workspace 216 / 0；web 20/20；tsc/fmt 0；static 14 ok；verify hard=0。
- guard 位置 `core/src/store/mod.rs:580-613`；旧路由 403+DENIED+审计 `server/src/http.rs:1535-1546`；
  回归用例 `server/tests/s9_user_admin.rs:356`。

## Findings

1. [严重，已修] 旧 permissions 路由绕过 `E_LAST_ADMIN`；已加 store 层守卫、denied 审计、回归测试。
2. [一般，接受] 幂等 `sync_applied.result_json` 明文存临时密码 24h：符合 §3.1“重放首次响应”，
   与“服务端不存明文”存在张力；上线前在 S9.12 安全复核。
3. [建议] `revoke_sessions(all=true)` 审计 entity_type=session 但 entity_id 用 user_id。
4. [建议] 测试缺口：禁用即吊销 session+device、团队移动子树 path、旧路由反例（已补）、
   down 4→3 断言；自降权未单独拒绝（仅 last-admin 兜底）。
5. [建议] 吊销设备后同 device_id 重新注册会撞主键（旧逻辑）。

## 结论

**PASS**。可合并 master、打 tag `s9.a1`；残留风险不阻塞 A1，已记录在 `STATE.md` §5。
