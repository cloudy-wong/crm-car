# S9.A3 身份同步 — 独立验收记录

> 验收者：fresh verifier（只读，不修改代码）；两轮均独立复跑测试，不采信实现者摘要。
> 基线 master `f9600bb`；分支 `s9/a3-identity-sync`。

## 第 1 轮：FAIL

独立复跑结果：core 定向 5/5、server 定向 1/1、workspace 222/0、static ok=true；
但代码审查发现 1 条严重问题，按契约退回 worker 修复 1 次。

| # | 级别 | 发现 | 处置 |
|---|---|---|---|
| F1 | 严重 | `core/src/store/admin.rs:1616-1625` 父团队改名/移动时，子团队 path 只 raw `UPDATE`，未 `append_identity_change`；change_log 缺子团队新 path，客户端全量重拉也修不回来（永久过期） | 第 2 轮已修 + 新用例 |
| F2 | 一般 | `admin.rs:998/1068/1180` 三处 epoch 响应改动超出白名单“仅 append_change” | 回退实验证明 A1 用例需要，保留并留档 |
| F3 | 一般 | team“删除”只有 active=0，无 `deleted_at` 墓碑 | 核实 A1 无 DELETE 端点，属边界，不硬造 |
| F4 | 建议 | `ROLE_FIELDS` 缺 `row_version/deleted_at` | 第 2 轮已补 |
| F5 | 一般 | 缺 reset/unlock/delete/team 停用的 change_log 断言 | 第 2 轮已补 |

## 第 2 轮：PASS

独立复跑：`cargo test -p crm-core --test s9_identity_sync` **7 passed**；
`cargo test -p crm-server --test s9_identity_sync` **1 passed**；
`cargo test --workspace` **224 passed / 0 failed**；
`git diff master --stat` = 4 files +668/−5，另有 `server/src/identity.rs`、两个测试文件未跟踪（均在授权范围）。

逐项复核：

1. **F1 闭环**：`admin.rs:1616-1641` 在同一事务内对每个 path 实际变化的 child 追加 change_log；
   `LIKE old_path||'%'` 覆盖多层子树；`id<>target` + path 变化判断避免重复。
   `s9_a3_subtree_move_downlink` 用改名后的 since 拉取，缺修复即失败。
2. **F2 必要性成立**：A1 `s9_a1_last_admin_ok`（`server/tests/s9_user_admin.rs:346`）断言 `/auth/me`
   的 `permissions_epoch` 递增；回退 3 处后该用例必败，故 max(permission, identity:global) 属必要接线，
   已在 `SUMMARY.md` 与 `STATE.md` 记录。
3. **F3**：A1 仅 PATCH active=0，无 DELETE 团队端点，接受为边界。
4. **F4**：`sync.rs:929-938` 已补两列。
5. **F5**：`s9_a3_admin_writes_change_log` 对 reset(must_change_pwd=1)/unlock/team 停用/user delete
   的 change_log 字段断言成立；同事务性由代码审查与单事务 API 形态保证。
6. **共享逻辑**：`table_for`、业务 push/pull/apply 未改；身份拒绝仅覆盖 user/team/role，
   不建 conflict、不落表、重复 change_id 幂等。
7. **投影安全**：role/team/user 显式白名单；password/token 仅出现在注释与本地镜像占位，
   测试断言可失败（逐字段不存在）。

## 残余建议（不阻断）

1. `s9_a3_subtree_move_downlink` 只覆盖单层子树，建议后续补孙团队与“已同步镜像再更新”场景。
2. F2 保留的 3 处 epoch 响应属白名单偏差，合并时由主会话显式授权（本文件即记录）。
3. F5 未直接证明同事务，当前证据足够，后续可用故障注入强化。

结论：**PASS**（主会话 `bash s9/scripts/full-gate.sh a3 --skip-desktop` 复跑亦为 S9 GATE PASS）。
