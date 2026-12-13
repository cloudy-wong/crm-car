# S9.A6 归属 / 转交 / 离线拒绝 — 实现证据

- 分支：`s9/a6-owner-transfer`（由主会话创建；本 worker 未 merge/tag/commit）
- 基线：tag `s9.a5`；工作目录 `/mnt/persistent/DSH NEXT/CRM-Car`
- 日期：2026-12-14

## 1. 改动文件

| 文件 | 位置 | 改了什么 |
|---|---|---|
| `core/src/rules.rs` | 78、102 | 新增 `E_OWNER_INACTIVE/E_OWNER_DENIED/E_OWNER_SCOPE` 业务码；`validate_transfer` 非 active→422、跨团队→403，业务码放 `details.reason`；`owner_reason/owner_error` 助手 |
| `core/src/store/mod.rs` | 279、364 | 新增 `OwnerTransfer` + `transfer_owner` 受控写入助手：目标 active、同团队 rep 允许、跨团队仅 director/admin 或 team_tree；`base_row_version` 不匹配→409 + conflict 表（`conflict_fields=["owner_id","team_id"]`）；审计 + change_log；合同端点等价转交所属客户 |
| `core/src/sync.rs` | 129、191、1981、2029、2085 | push 归属受控校验（拒绝返回 `E_OWNER_*` 并写 denied 审计）；`audit_owner_forge` 普通 upsert 自报忽略审计；`rejected_items/retry_rejected/discard_rejected`；冲突裁决归属同样过转交规则；`allowed_fields` 纳入归属字段 |
| `server/src/http.rs` | 87、364、388、528、1526 | 新增 `PATCH /accounts|opportunities|contracts|tasks/:id/owner`；普通 `PATCH /accounts/:id` 检测并忽略 `owner_id/team_id` + denied 审计；`GET /sync/rejected`、`POST /sync/rejected/:entity/:id/{retry,discard}` |
| `web/src/api.ts` | 76、406、412 | `RejectedItem/OwnerEntity/OwnerTransferInput`；`transferOwner`、`listRejected`、`retryRejected`、`discardRejected` |
| `web/src/App.tsx` | 2、911-950 | 冲突页新增“被服务端拒绝”红点列表：展示原因、保留本地内容、重新提交、放弃并拉 server 版本；归属冲突提示服务端裁决并审计 |
| `web/src/i18n.ts` | 87、338 | **白名单外**：新增 A6 文案键（R-017 既有测试 `App.tsx 无硬编码中文` 强制要求；见 §5） |
| `core/tests/s9_owner_transfer.rs` | 新 | 5 个 core 验收用例 |
| `server/tests/s9_owner_transfer.rs` | 新 | 2 个 HTTP 验收用例 |

## 2. 验收用例

| 用例 | 断言 | 结果 |
|---|---|---|
| `s9_a6_owner_ok` | manager 在 scope 内转交 account/opportunity/task + 合同随客户：200/成功，owner/team 更新、row_version+1、审计含 owner_id 与原因、change_log 存在 | PASS |
| `s9_a6_owner_cross_team` | rep 跨团队转交：403，message 含「跨团队」，`details.reason=E_OWNER_DENIED`，归属/团队不变，denied 审计存在 | PASS |
| `s9_a6_owner_inactive` | disabled 目标：422 `E_OWNER_INACTIVE`，数据不变；错误 `base_row_version`：409 且 conflict 表有 owner_id/team_id，数据不变 | PASS |
| `s9_a6_owner_client_forge` | HTTP 普通 upsert 自带 owner_id/team_id：200 但归属不变、其他字段写入、denied 审计含 owner_id/team_id 且 reason 含「转交端点」 | PASS |
| `s9_a6_rejected_visible` | 离线改归属 push→`sync_entity.state='rejected'`、`last_error='E_OWNER_DENIED'`，`rejected_items` 可见且展示本地 owner，本地内容保留、服务端归属不变、服务端 denied 审计存在 | PASS |
| `s9_a6_rejected_no_silent` | 被拒后 pull 服务端改名：本地归属/团队不回滚、记录不删除、其他字段合并、状态仍 rejected；`retry_rejected` 回 idle 后可再推送；`discard_rejected` 取回 server 归属并清错 | PASS |
| `s9_a6_owner_http_transfer`（补充） | HTTP 200/403/422/409 四态 + 四类实体端点；409 写 conflict；合同端点转交所属客户 | PASS |

计数：core `8 passed / 0 failed`；server `3 passed / 0 failed`（11 条 A6 用例）。

verifier 第 1 轮退回后新增：`s9_a6_owner_team_id_bypass`、`s9_a6_owner_missing_version`、
`s9_a6_rejected_retry_after_fix`（core）、`s9_a6_owner_http_bypass_and_missing_version`（server）。

## 3. 门禁

| 命令 | exit | 输出摘要 |
|---|---|---|
| `cargo test -p crm-core --test s9_owner_transfer` | 0 | 8 passed; 0 failed |
| `cargo test -p crm-server --test s9_owner_transfer` | 0 | 3 passed; 0 failed |
| `cargo test --workspace` | 0 | 258 passed; 0 failed（`s9/evidence/a6/cargo_test.log`） |
| `pnpm --dir web test` | 0 | 7 files / 30 tests passed（`web_test.log`） |
| `pnpm --dir web exec tsc --noEmit` | 0 | 无输出（`web_tsc.log`） |
| `cargo fmt --all --check` | 0 | 无 diff（`fmt.log`） |
| `cargo fmt --manifest-path desktop/src-tauri/Cargo.toml --check` | 0 | 无 diff（`fmt_desktop.log`） |
| `python3 scripts/static_check.py --repo .` | 0 | `ok=true, checked=14, failures=[]`（`static.log`） |
| `python3 kit/scripts/verify.py --selftest` | 0 | ok（`verify_selftest.log`） |
| `python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .` | 0 | `hard_failures=[]`, `warnings=[]`（`verify_report.log`） |
| `bash s9/scripts/full-gate.sh a6 --skip-desktop` | 0 | `S9 GATE PASS · a6` |

## 4. 未测 / 边界

- **Web UI 无新增 vitest**：白名单未包含 web 测试文件，仅以 `tsc` + 既有 30 条 Web 用例回归；红点列表交互未做真实浏览器自动化。
- **合同端点语义**：`contract` 表无 `owner_id/team_id`，`/contracts/:id/owner` 等价转交其所属客户，审计落在 `account`；返回合同快照并附继承的 owner/team。已在测试中覆盖。
- **`/sync/rejected` 数据源是本地库 `sync_entity`**：自托管 server 上通常为空，桌面进程内本地 server 才有数据；未做真实桌面双端联调。
- **离线重试**：`retry_rejected` 把 `push_cursor` 回退到该实体最早本地变更，下一轮仍由 server 规则裁决；若权限/目标未变会再次 rejected。
- **放弃并拉 server 版本**：使用最后一次 pull 的服务端基线快照覆盖本地同步字段，随后下一次 pull 再刷新；在“从未成功 pull 过”的极端场景下基线可能偏旧。
- **本地账号映射**：远端不存在的 owner 按 pull 的 `map_ownership` 同口径映射到当前 actor，避免单人桌面/迁移期本地 ULID 被误判为越权转交。
- **普通 upsert 白名单**只覆盖 HTTP `PATCH /accounts/:id` 与 sync push；其他实体（opportunity/contract/task）目前没有通用 HTTP PATCH，未做伪造入口测试。
- 未跑真实 TCP 双端（`server/examples/s8_4_sync.rs`），core 用例使用 DirectTransport，HTTP 用例使用 `crm_server::router`。

## 5. 白名单偏差说明

- 修改了 `web/src/i18n.ts`（不在白名单）：A6 新文案若直接写在 `App.tsx` 会触发既有 R-017 测试 `App.tsx 含硬编码中文` 失败；为保持既有门禁不放宽，按项目 i18n 规范把文案加入 zh-CN/en-US 资源。无业务逻辑改动。

## 6. verifier 第 1 轮修复（F1-F3，附 F5）

| Finding | 修复点 | 新增/更新用例 |
|---|---|---|
| F1 跨团队可被 `team_id` 绕过 | `core/src/store/mod.rs:477` 权限判定只用目标用户真实团队 `target.team_id`；客户端 `team_id` 仅作一致性断言（不一致 422）。`core/src/sync.rs:129-205` push 与 `resolve_conflict` 同步改为目标真实团队，并强制把 `team_id` 覆盖为目标团队 | `s9_a6_owner_team_id_bypass`（core）、`s9_a6_owner_http_bypass_and_missing_version`（server） |
| F2 缺 `base_row_version` 仍 200 | `core/src/store/mod.rs:382/450`：缺失或不等一律 409 + 写 conflict（`missing_base_row_version=true`）；合同端点改用父客户当前 `row_version`（`:414`） | `s9_a6_owner_missing_version`（core，含 account+contract）、`s9_a6_owner_http_bypass_and_missing_version`（server） |
| F3 retry 命中旧 Rejected 缓存 | `core/src/sync.rs:278`：`PushStatus::Rejected` 不再写入 `sync_applied` 幂等缓存，重试可重新裁决 | `s9_a6_rejected_retry_after_fix`（core，目标移入本团队后 retry 成功、state=idle） |
| F5（顺手）审计模块/时钟 | `core/src/sync.rs:200` 审计模块按实体取 M1/M3/M4/M5；`insert_owner_conflict` 改用传入 `now` | 既有用例覆盖 |

F4（Web 红点列表在独立 server 部署下为空）未在本次修复范围内，保留为已记录边界（§4）。
