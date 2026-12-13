# S9.A3 身份同步（user/team/role）— 单元证据（退回修复第 1 轮）

结论：**PASS**（core 7/7、server 1/1、A1 回归 21/21、workspace 224/0、full-gate PASS、static ok=true）。

## F1–F5 处置

| 项 | 处置 | 位置 |
|---|---|---|
| **F1 严重** 子树 path 未进 change_log | 已修：descendants 循环内对 path 实际变化的 child 同事务 `append_identity_change("team", child, Upsert)`，payload 为 UPDATE 后整行快照；`updated != child_old_path` 防止重复追加 | `core/src/store/admin.rs:1616-1641`（append 在 1625–1637） |
| F1 用例 | 新增 `s9_a3_subtree_move_downlink`：父改名→since 拉取→child 新 path 在 change_log、apply 后本地 path 更新、identity:global 递增 | `core/tests/s9_identity_sync.rs:560-616` |
| **F2** epoch 响应越白名单 | 已做回退实验：回退 `:998/1068/1180` 后 `cargo test -p crm-server --test s9_user_admin` → **`s9_a1_last_admin_ok` FAILED**（`server/tests/s9_user_admin.rs:346 permissions_epoch 递增`），因 `/auth/me` 返回 max(permission, identity:global) 而响应仅 permission。**依据“用例证明必要”保留 max() 改动**并在此说明 | `core/src/store/admin.rs:998,1068,1180` |
| **F3** team 删除墓碑 | 边界确认：A1 **无 DELETE 团队端点**（仅 `GET/POST /admin/teams`、`PATCH /admin/teams/:id`），无删除写路径；停用走 `active=0` upsert，`deleted_at` 保持 NULL。不硬造 DELETE | `server/src/http.rs:167-170`；`core/src/store/admin.rs` 无 delete_team |
| **F4** ROLE_FIELDS 缺列 | 已补 `row_version`、`deleted_at` | `core/src/sync.rs:929-938` |
| **F5** 管理写 change_log 断言 | 新增 `s9_a3_admin_writes_change_log`：reset_password(must_change_pwd=1)、unlock(upsert+rv 递增)、team 停用(active=0)、user delete(op=delete、entity_deleted_at=now、payload.deleted_at=now) | `core/tests/s9_identity_sync.rs:618-681` |

## 测试计数（0 failed）

| 命令 | 结果 |
|---|---|
| `cargo test -p crm-core --test s9_identity_sync` | **7 passed / 0 failed** |
| `cargo test -p crm-server --test s9_identity_sync` | **1 passed / 0 failed** |
| `cargo test -p crm-server --test s9_user_admin` | **21 passed / 0 failed** |
| `cargo test --workspace` | **224 passed / 0 failed** |
| `bash s9/scripts/full-gate.sh a3 --skip-desktop` | **S9 GATE PASS**（static ok=true、verify_report exit=0、web 30/30、fmt 通过） |

## 证据
`s9/evidence/a3/{SUMMARY.md, core-test.log, server-test.log, server-admin-regression.log, workspace.log, static.log, full-gate.log, verify_selftest.log, verify_report.log, web_test.log, web_tsc.log, fmt.log}`。

## 风险/边界（未变项）
1. `/auth/me` 的 `permissions_epoch` 取 max(permission, identity:global)（F2 已由 A1 用例证明必要），与设计“identity:user ?? global”略有偏差。
2. `identity_apply` 删除为整行墓碑 upsert（规避 R-002 检查），依赖整行 delete payload。
3. role 无管理写路径；downlink 用例用 append_change 补 role 行验证顺序。
4. 无团队 DELETE 端点（F3）；>500 人分页、真实 TCP 双端联调不在本单元范围。
