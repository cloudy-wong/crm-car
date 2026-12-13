# S9.A2 用户管理 UI · 证据摘要

- 单元：S9.A2（分支 `s9/a2-user-admin-ui`，基于 master tag `s9.a1`）
- 结论：**完成**。Settings 增加「用户管理」tab，接通 A1 全部 `/admin/*` 接口；非 admin 仅 403 空态且不发起任何列表请求；临时密码一次性弹层；最后 admin 三按钮（禁用/降级/删除）UI 禁用 + 服务端 409 兜底；错误统一展示 `error + message + details.reason`；30 个 web 测试全绿；全量门禁 PASS。

## 改动清单（白名单内）

| 文件 | 行号范围（约） | 内容 |
|---|---|---|
| `web/src/api.ts` | 133–244 | 追加 `AdminUser/AdminSession/AdminDevice/AdminTeam/AdminRole/AdminAudit` 与输入补丁类型；`status` 为 `active\|disabled\|locked`，字段与 A1 投影一一对应 |
| `web/src/api.ts` | 486–568 | 追加 15 个 admin 方法：`listUsers/createUser/getUser/updateUser/setUserStatus/resetPassword/unlockUser/revokeSessions/revokeDevice/deleteUser/listTeams/createTeam/updateTeam/listRoles/listAudit`；全部走 `this.request`，`listUsers/listAudit` 用 `URLSearchParams` 只带非空参数 |
| `web/src/AdminUsers.tsx` | 1–925 | 新建：admin 列表（7 列 + 操作列）、q/status/team 筛选、cursor 分页、建号/编辑/重置/禁用启用/解锁/降级/删除（二次确认）/撤销会话/撤销设备/审计弹层、403 空态、错误横幅 |
| `web/src/App.tsx` | 1–6、814–913 | 仅新增 import 与 `SettingsPage` 的两个 tab；默认 `custom`（自定义字段）不变，仅 `tab==="users"` 挂载 `<AdminUsers/>` |
| `web/src/i18n.ts` | 158–243、399–484 | 追加 `admin.*` 键，zh-CN/en-US 键完全一致 |
| `web/src/styles.css` | 44–66 | 追加 `.admin-tabs/.admin-table/.modal/.modal-backdrop/.admin-forbidden` 等最小样式 |
| `web/src/s9_user_admin.test.tsx` | 1–342 | 新建 10 个组件测试，覆盖任务包全部 ID |
| `s9/evidence/a2/*.log` | — | 全量门禁日志 |

## A1 接口缺口的替代实现（不改 server）

1. **设备数**：A1 列表投影没有 `device_count`。加载当前页后对每行调用 `getUser(id)`，取 `devices.filter(d => !d.revoked_at).length`；单行失败显示 `—`，不阻断整页（`AdminUsers.tsx:499-510`）。这是既有 API 的 N+1 替代实现，用户量大时可考虑后续在列表投影加 `device_count`。
2. **最后 admin 统计**：每次列表加载后额外调用 `listUsers({status:"active",limit:200})`，按 `role_code==="admin"` 计数；`activeAdminIds.length<=1` 时禁用目标的禁用/降级/删除按钮并 `title="E_LAST_ADMIN"`。
3. **删除**：按主会话澄清使用 A1 已提供的 `DELETE /admin/users/:id`，`api.ts` 追加 `deleteUser` 返回 `{deleted,permissions_epoch}`；行操作「删除」二次确认后调用，最后 admin 时同样 disabled + `title=E_LAST_ADMIN`。
4. 团队/角色 CRUD：`createTeam/updateTeam` 已按任务包接线到 ApiClient，但 A2 UI 契约未要求团队管理界面，本单元只消费 `listTeams` 做筛选，未新增团队管理面板（不扩范围）。

## 验收用例（`web/src/s9_user_admin.test.tsx`）

- `s9_a2_admin_ui_ok`：admin 列表 7 列 + 建号成功弹层显示 `temp_password`
- `s9_a2_admin_ui_403`：`cachedRole="rep"` → 403 `role=alert`，`listUsers/listTeams/listRoles` 均未被调用，不泄露目标信息
- `create_temp_password_once`：关闭弹层后 `queryByText(tempPassword)` 为 null
- `reset_revoke_modal`：`revoked_sessions=3` 在弹层显示
- `last_admin_disabled`：唯一 active admin 的禁用/降级/删除 3 个按钮 `disabled` 且 `title=E_LAST_ADMIN`
- `last_admin_409_fallback`：`setUserStatus` 抛 409 `E_LAST_ADMIN` → 横幅展示 `CONFLICT` + reason
- `errors_details_reason`：create 422 `E_DUP_LOGIN` → 同时出现 `VALIDATION`、message、`E_DUP_LOGIN`
- `list_filter`：q/status 进入 `listUsers` 参数，下一页带 `cursor=C2`
- `i18n_zh_en`：`admin.*` 键 zh/en 均存在且不同，en-US 渲染英文
- `no_direct_sql_fetch`：AdminUsers/App 无 `fetch(`、`XMLHttpRequest`、SQL 关键字、`sqlite`；api.ts admin 区段无 `this.fetcher` 且 15 个方法均含 `this.request`

## 门禁结果（真实运行）

命令：`bash s9/scripts/full-gate.sh a2 --skip-desktop` → **S9 GATE PASS · a2 · logs=s9/evidence/a2**

| 检查 | 结果 |
|---|---|
| `cargo test --workspace` | **216 passed / 0 failed**（`cargo_test.log`） |
| `pnpm --dir web test` | **30 passed / 0 failed**，7 个测试文件（`web_test.log`） |
| `pnpm --dir web exec tsc --noEmit` | exit 0（`web_tsc.log`） |
| `cargo fmt --all --check` / desktop fmt | exit 0（`fmt.log` / `fmt_desktop.log`） |
| `python3 scripts/static_check.py --repo .` | `ok=true`，`failures=[]`（`static.log`） |
| `verify.py --selftest` | `{"ok": true, "selftest": "good accepted / bad rejected"}` |
| `verify.py --report ...` | `ok=true`，`hard_failures=[]`，`warnings=[]`，checked=58（`verify_report.log`） |

## 风险 / 未覆盖

- **最后 admin 判定口径**：依赖 `status:"active"` 列表前 200 条，active 用户 >200 时可能低估 admin 数而误禁用按钮；服务端 409 `E_LAST_ADMIN` 为最终裁决，UI 展示兜底。
- **设备数 N+1**：每页最多 50 次 `getUser`，A1 列表无 `device_count`；仅在用户管理页触发。
- **降级按钮语义**：选择角色列表中第一个非 admin 角色直接提交 `updateUser`；未加二次确认（删除已按要求二次确认），后续可补。
- **团队管理 UI**：ApiClient 已具备 `createTeam/updateTeam`，但本单元未做团队 CRUD 面板（不在 A2 UI 契约内）。
- 测试全部 mock ApiClient，不依赖真实网络/时钟；真实浏览器剪贴板降级路径未在 jsdom 覆盖（仅手动提示分支实现）。
