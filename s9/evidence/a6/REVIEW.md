# S9.A6 归属 / 转交 / 离线拒绝 — 独立验收 REVIEW

- 评审角色：独立 verifier（fresh 上下文，不采信实现者自述）
- 分支/目录：`s9/a6-owner-transfer` · `/mnt/persistent/DSH NEXT/CRM-Car`
- 基线：`master` = `5739c0e`（A6 全部改动为未提交工作区改动；`git diff master...HEAD` 为空）
- 只读：未修改业务代码/测试，未 commit/merge/tag；仅写本文件
- 日期：2026-12-14

## 结论

- Round 1：**FAIL**（存在可导致越权/伪造归属成功、以及静默丢更新的问题；见 F1/F2）
- **Round 2（最终）：PASS**（F1/F2/F3 已修复并有针对性用例；残余 F4/F6/F7/F8 为不阻断项，见文末「Round 2 复核」）

## Findings

### F1 [严重] 跨团队转交可被客户端 `team_id` 绕过（越权 + 伪造归属成功）

- 文件：`core/src/store/mod.rs:464-475`（`target_team` 优先取 `input.team_id`，再 `validate_transfer`）；`core/src/sync.rs:171-176`（push 侧同口径）；`core/src/sync.rs:1841-1863`（`resolve_conflict` 同口径）。
- 问题：`validate_transfer` 的「目标团队」使用了客户端可控的 `team_id`，而不是目标用户真实所属团队。`rep`（team A）把本人在 team A 的客户转交给 team B 的 `rep_b`，同时伪造 `team_id=team A`：
  - `validate_transfer` 看到 `target_team_path == actor.team_path` → 放行（同团队分支）；
  - `scope_allows` 检查的是**当前**记录 owner/team（仍为 rep/team A）→ 放行；
  - 最终 SQL 写入 `owner_id=rep_b`、`team_id=team A`，跨团队归属被成功伪造；`rep_b`（scope=self）随后可按 owner 访问该 team A 记录。
- 证据：既有 R-007 实现 `core/src/store/accounts.rs:726-730,759` 用的是 `target.team_path` / `target.team_id`（目标用户真实团队），A6 新实现偏离了这一正确口径，属于安全回归。
- 复现（代码路径，只读评审未新增用例）：
  - HTTP：`PATCH /accounts/<acc>/owner`，`rep` token，body `{"owner_id":"<rep_b>","team_id":"<team_a>","base_row_version":1}`。期望 403（message 含「跨团队」），实际会 200 且 owner 变为 `rep_b`。
  - core 等价：`store::transfer_owner(&mut db, &rep, &now, "account", &acc, OwnerTransfer{ owner_id: rep_b.id, team_id: Some(team_a), reason: None, base_row_version: Some(1) })`。
- 现有用例为何未发现：`core/tests/s9_owner_transfer.rs:179-199`、`server/tests/s9_owner_transfer.rs:124-131` 的跨团队用例都未带 `team_id`（走了 `None` 分支），因此只覆盖了「不伪造团队」的正路。

### F2 [严重] 缺少 `base_row_version` 时不做乐观锁、不进 conflict 表（静默丢更新）

- 文件：`server/src/http.rs:450-458`（`base_row_version: Option<i64>` + `#[serde(default)]`）；`core/src/store/mod.rs:381`、`439`（`if let Some(base) = input.base_row_version` 才检查）；合同分支 `core/src/store/mod.rs:408-421`（对父客户固定 `base_row_version: None`）。
- 问题：请求体不带 `base_row_version` 时直接转交成功，不检测期间是否有人修改该行，也不写 `conflict` 表；合同端点即便校验了合同版本，转交父客户时仍用 `None`，父客户并发修改会被静默覆盖。这与 A6 任务「body `{owner_id,team_id?,reason?,base_row_version}`」「`base_row_version` 不匹配 → 409」以及本次验收口径「缺失/不匹配 → 409 + conflict 表」不符，属于「同步不静默丢数据」约束的缺口。
- 复现：
  - `PATCH /accounts/<acc>/owner`，body `{"owner_id":"<同团队用户>"}`（无版本号）→ 返回 200 并更新（期望 409 + conflict 行）。
  - 或先由他人更新该行（row_version+1），再不带版本号转交，旧版本被静默覆盖。
- 相关：`core/tests/s9_owner_transfer.rs:246-271` / `server/tests/s9_owner_transfer.rs:165-190` 只覆盖「版本不匹配」，未覆盖「版本缺失」。

### F3 [一般] 离线「重新提交」无法真正重新裁决

- 文件：`core/src/sync.rs:211-225`、`260-275`（按 `change_id` 缓存 `PushResult`）；`core/src/sync.rs:2029-2083`（`retry_rejected` 只重置 state 并回退 push_cursor，不生成新 `change_id`）。
- 问题：`retry_rejected` 后，同一 `change_id` 再次 push 会命中服务端缓存，直接返回旧的 `Rejected`；即使目标用户已启用/权限已调整，也不会重新裁决成功。测试 `s9_a6_rejected_no_silent` 只断言「仍 rejected」，未验证「条件变化后重试可成功」。
- 影响：`重新提交` 按钮对「权限/目标已修复」的场景实际无效（功能缺口，非数据丢失）。

### F4 [一般] Web 拒绝列表数据源在独立 server 部署下恒为空（「UI 可见」未真正证明）

- 文件：`server/src/http.rs:1526-1532`（`GET /sync/rejected` 读 server 侧 `sync_entity`）；`core/src/sync.rs:1981-1986`。
- 问题：`sync_entity` 是**客户端同步表**，服务端 push 路径不写它；浏览器 Web 连自托管 server 时该表通常为空 → `ConflictsPage` 红点列表永远为空。只有桌面进程内 server 与本地同步库共用时才可能有数据（SUMMARY §4 已自述）。核心用例只测 `sync::rejected_items` 函数，未做真实 UI/集成验证。
- 影响：验收「UI 可见」未被端到端证明；建议在桌面内嵌 server 场景补集成用例。

### F5 [轻微] 审计模块硬编码 M1 / 冲突时间不走注入时钟

- `core/src/sync.rs:203`：`audit_owner_forge` 对所有实体固定 `"M1"`（opportunity 应为 M3、task M5、contract M4），审计模块归属不准确。
- `core/src/store/mod.rs:356`：`insert_owner_conflict` 用 `crate::foundation::utc_now_iso()` 而非传入的 `now`，与全仓 Clock 端口口径不一致（测试可注入时间时冲突行时间会漂移）。

## 门禁（亲自运行，非采信日志）

| 命令 | exit | 计数 / 摘要 |
|---|---|---|
| `cargo test -p crm-core --test s9_owner_transfer` | 0 | 5 passed; 0 failed |
| `cargo test -p crm-server --test s9_owner_transfer` | 0 | 2 passed; 0 failed |
| `cargo test --workspace` | 0 | 254 passed; 0 failed |
| `pnpm --dir web test` | 0 | 7 files / 30 tests passed |
| `pnpm --dir web exec tsc --noEmit` | 0 | 无输出 |
| `cargo fmt --all --check` | 0 | 无 diff |
| `python3 scripts/static_check.py --repo .` | 0 | `ok=true, checked=14, failures=[]` |

## 白名单判定

- 合规：`core/src/rules.rs`、`core/src/store/mod.rs`、`core/src/sync.rs`、`server/src/http.rs`、`web/src/App.tsx`、`web/src/api.ts`、两个新测试文件、`s9/evidence/a6/*` 均在白名单或允许范围内。
- **W-1（可接受偏差，不算 F）**：`web/src/i18n.ts` 不在白名单，但既有 R-017 测试 `web/src/i18n.test.ts:9-21` 强制 zh-CN/en-US 键一致且生产 TSX 无硬编码中文；本次只新增 10 个 A6 文案键（两种语言各 10 条，全部被使用），必要且最小。
- **W-2（范围说明，不算 F）**：`server/src/http.rs` 新增 `/sync/rejected*` 三个端点，严格说超出「仅转交/白名单接线」字面；但属于 A6「离线拒绝可见/重试/放弃」的必需接线，文件本身在白名单内。
- 未触碰 `requirements/`；未删改既有测试断言（`git status` 无既有 test 文件改动）；未发现静默回滚既有行为（254 条 workspace 用例全绿）。

## 未测 / 覆盖缺口

- 未做真实浏览器 UI 自动化（红点列表、重试/放弃按钮）；仅 `tsc` + 既有 30 条 Web 用例回归（白名单未含 web 测试文件）。
- 未跑真实 TCP 双端同步（core 用 `DirectTransport`，server 用 `crm_server::router`）。
- `team_tree` manager 子树外转交 403 未单测（且 F1 可绕过）。
- push 侧目标 disabled → `E_OWNER_INACTIVE` Rejected 未单测（代码分支存在）。
- `base_row_version` 缺失路径、合同端点对父客户并发更新的冲突未单测（F2）。
- `resolve_conflict` 的归属裁决未单测；其 `team_id` 处理同样受 F1 影响。
- 补充说明：`s9_a6_owner_ok` 是 core 直调用例，不验 HTTP 200；HTTP 200 由补充用例 `s9_a6_owner_http_transfer` 覆盖（用例存在，接受）。

---

# Round 2 复核（F1/F2/F3 修复后）

- 复核时间：2026-12-14
- 工作区仍为未提交状态；改动文件集与 Round 1 相同（7 个既有白名单文件 + 2 个新测试 + 证据）
- **结论：PASS**（F1/F2/F3 已修复且有用例；残余 F4/F6/F7/F8 不阻断）

## F1 复核：已修复

- `core/src/store/mod.rs:477`：`let target_team = target.team_id.clone();` —— 权限判定只用**目标用户真实团队**；`:479-489` 跨团队仍返回 403（message 含「跨团队」）。
- `core/src/store/mod.rs:494-513`：`input.team_id != target_team` → 422「team_id 必须与目标用户所属团队一致」+ denied 审计 + 数据不变。
- push 同口径：`core/src/sync.rs:170-173` 团队取 `user.team_id`；`:513-521` apply 时 `team_id` 强制写成目标真实团队。
- resolve_conflict 同口径：`core/src/sync.rs:1861-1868` 用真实团队校验，并对 account/opportunity `apply.insert("team_id", target_team)` 强制覆盖。
- 新用例：
  - `core/tests/s9_owner_transfer.rs:274-303`（rep 伪造 `team_id=本团队` 跨团队 → 403、owner/team 不变、denied 审计）；
  - `server/tests/s9_owner_transfer.rs:265-311`（HTTP 同攻击 → 403、owner/team/row_version 不变；缺版本 → 409 + conflict 行）。
  - 两例都真实携带 `team_id` 攻击并断言数据副作用，非形式断言。
- 判定：**F1 关闭**。

## F2 复核：已修复

- `core/src/store/mod.rs:451-474`：`input.base_row_version.is_none() || base != current_rv` → 409 + `insert_owner_conflict(...)`（真实 INSERT conflict，`conflict_fields=["owner_id","team_id"]`，`now` 走注入时钟）；`details.missing_base_row_version` 标记缺失。
- 合同分支 `core/src/store/mod.rs:383-403` 同逻辑；转交父客户前先校验合同版本，`:414-429` 读父客户当前 `row_version` 并传 `Some(parent_rv)`。
- 新用例：
  - `core/tests/s9_owner_transfer.rs:305-348`（`s9_a6_owner_missing_version`：account + contract，断言 409、missing 标记、conflict 行含 owner_id/team_id、数据与 row_version 不变）；
  - `server/tests/s9_owner_transfer.rs:265-311`（HTTP account 缺版本 → 409 + conflict + 数据不变）。
- 判定：**F2（缺失/不匹配路径）关闭**。见残余 F6：合同端点父客户版本锁定仅「读当前值再回传」，对客户端陈旧值无效（规格层缺口，非本次 F2 验收路径）。

## F3 复核：已修复

- `core/src/sync.rs:276-280`：`if result.status != PushStatus::Rejected { remember_result(...) }` —— Rejected 不再写 `sync_applied` 幂等缓存，同 change_id 重推会重新裁决。
- 新用例 `core/tests/s9_owner_transfer.rs:583-678`（`s9_a6_rejected_retry_after_fix`）：先 rejected=1；把 `rep_b` 移入本团队后 `retry_rejected` + sync → rejected=0、服务端接受 owner=rep_b、客户端 state=idle、本地归属不回滚。
- 判定：**F3 关闭**。

## 回归与白名单

- `git status` / `git diff --stat`：仍只有 `rules.rs`、`store/mod.rs`、`sync.rs`、`http.rs`、`App.tsx`、`api.ts`、`i18n.ts` + 2 个新测试；**无新增白名单外改动**，`requirements/` 未动，既有测试文件未改。
- `store::transfer_account`（`core/src/store/accounts.rs`）未被修改（`git status` 未列），R-007 回归在 workspace 全量中通过。
- A6 原 6 条用例断言未被放宽（逐条复核：owner_ok / cross_team / inactive / client_forge / rejected_visible / rejected_no_silent 均保留并断言数据副作用）；新用例为增量。
- W-1（`web/src/i18n.ts`）仍为必要最小偏差，判定不变；W-2（`/sync/rejected*` 接线）不变。

## Round 2 门禁（亲自运行，非采信日志）

| 命令 | exit | 计数 / 摘要 |
|---|---|---|
| `cargo test -p crm-core --test s9_owner_transfer` | 0 | 8 passed; 0 failed |
| `cargo test -p crm-server --test s9_owner_transfer` | 0 | 3 passed; 0 failed |
| `cargo test --workspace` | 0 | 258 passed; 0 failed |
| `pnpm --dir web test` | 0 | 7 files / 30 tests passed |
| `pnpm --dir web exec tsc --noEmit` | 0 | 无输出 |
| `cargo fmt --all --check` | 0 | 无 diff |
| `python3 scripts/static_check.py --repo .` | 0 | `ok=true, checked=14, failures=[]` |

## 残余（不阻断）项

- **F4（一般，沿用 Round 1）**：`GET /sync/rejected`（`server/src/http.rs:1526-1532`）读 server 侧 `sync_entity`，独立 server 部署恒空；Web 红点列表未做端到端验证。
- **F6（一般，新增）**：合同端点 `core/src/store/mod.rs:414-429` 的父客户版本是「读当前 `row_version` 再作为 base 传回」，恒等于当前值，无法检测客户端陈旧；合同版本匹配但父客户已被并发转交时仍会静默覆盖。API 未提供父客户 base 版本，属规格层缺口；建议后续加 `parent_base_row_version` 或让合同 `row_version` 随父归属变更递增，并补并发用例。
- **F7（轻微，新增）**：push 仅在 `to_apply` 含 `team_id` 时强制覆盖（`core/src/sync.rs:509-521`）；若客户端只改 owner 不改 team，团队列可能与目标用户真实团队不一致（HTTP 转交端点无此问题）。
- **F8（轻微，新增）**：`core/src/sync.rs` `push_one` 顶部「已按 change_id 缓存」注释已过时；Rejected 不缓存后，重复推送同一拒绝会重复写 denied 审计（无数据风险）。
