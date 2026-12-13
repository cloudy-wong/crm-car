# S9.A2 独立验收记录（verifier 报告留档）

- 单元：S9.A2 用户管理 UI；分支 `s9/a2-user-admin-ui`；基线 tag `s9.a1`
- 验收者：fresh verifier（只读代码 + 独立复跑门禁；不采信实现者摘要）
- 结论：**PASS**
- 时间：2026-12-13

## 复跑证据

| 命令 | 结果 |
|---|---|
| `pnpm --dir web test` | 7 files / 30 passed / 0 failed；A2 10 用例 `web/src/s9_user_admin.test.tsx:121-341` |
| `pnpm --dir web exec tsc --noEmit` | exit 0 |
| `python3 scripts/static_check.py --repo .` | ok=true, failures=[] |
| `bash s9/scripts/full-gate.sh a2 --skip-desktop` | `S9 GATE PASS · a2`；cargo 216 passed / 0 failed；verify hard_failures=[] warnings=[] checked=58 |

## 必查项结论

1. **admin-only / 403**：`web/src/AdminUsers.tsx:643-649` 非 admin 仅 `role=alert` 空态；`:461-520` 两个 effect 均 `if(!isAdmin)return`；测试 `web/src/s9_user_admin.test.tsx:158-160` 断言 `listUsers/listTeams/listRoles` 未被调用且不渲染目标数据。
2. **临时密码一次性**：16 字符弹层、关闭后 DOM 消失、reset 显示 `revoked_sessions`、复制按钮，均有对应测试（`:164-186`）。
3. **last-admin**：`AdminUsers.tsx:531` + `:825-848` 禁用/降级/删除按钮 disabled 且 `title=E_LAST_ADMIN`；`:485-494` 用 `listUsers({status:"active",limit:200})` 统计 active admin；409 兜底错误横幅 `:50-67`。
4. **错误契约**：403/409/422 统一展示 `error + message + details.reason`；`last_admin_409_fallback`、`errors_details_reason` 用例覆盖。
5. **列表/筛选/分页**：7 列齐全；q/status/team、limit/cursor 均发到 API；设备数由 `getUser` 的 `devices` 统计，单行失败显示 `—`。
6. **i18n**：`admin.*` zh/en 86/86 键一致（`i18n.ts:158-243/399-484`）；AdminUsers.tsx 中文字符 0 处；en-US 渲染用例真实。
7. **无直连 SQL/fetch**：AdminUsers/App 无 `fetch(`/`XMLHttpRequest`/SQL 关键字/sqlite；`api.ts` 15 个 admin 方法全走 `this.request`（`:493-568`），路径与 `server/src/http.rs:142-171` 一致。
8. **回归**：`App.tsx:815` Settings 默认 tab 仍为 custom；既有 20 用例仍过（30-10）；package.json/pnpm-lock、server/core/migrations 无 diff。
9. **测试真实性**：10 个必测 ID 全部存在且断言非空转。

## Findings

1. [一般] `AdminUsers.tsx:485-494` 把 active-admin 统计与列表放进同一 `Promise.all`，次级请求失败会整页不渲染（无独立降级）；`limit=200`，active 用户 >200 时可能低估 admin 数而偏保守禁用。最小修复：次级请求独立 catch 并补失败用例。
2. [一般] last-admin 时行内「降级」按钮已禁用，但编辑弹窗角色下拉 `:170-177` 仍可改为非 admin 并保存，仅靠 server 409 兜底。
3. [建议] 测试缺口：`list_filter` 只测 q/status 未测 team；设备数只断言元素存在未断言计数与失败 `—`；空/加载态、复制按钮、403 API 错误横幅无断言。
4. [建议] 审计弹层（`:624-631`）取 `entity_type=user` 最新 50 条后客户端按 `entity_id` 过滤；A1 无 `entity_id` 参数，老记录可能为空。
5. [建议] 存在 React `act()` 警告；`last_audit` 类型声明含 `actor_device/entity_type/entity_id/field_changes`，但 A1 `last_audit_json` 未返回，类型略失真（UI 未使用）。

## 未测项（不阻塞）

team 筛选、设备数失败态、空/加载态、真实剪贴板降级、16 字符长度显式断言、last-admin 统计失败降级、审计 50 条上限——均无自动化测试；影响为相应回归不会被发现。

## 范围确认

verifier 仅新增/刷新 `s9/evidence/a2/verify-*.log` 并按脚本复跑刷新门禁日志，未改源码、package、server/core/migrations。
