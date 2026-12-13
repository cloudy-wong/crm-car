# S9.A5 本地权限 / 掩码对齐 — 实现摘要

> 最终状态（2026-12-14）：第 3 轮独立验收 **PASS**；已合并 master（merge `ae1729d`）、tag `s9.a5`。
> 两轮 FAIL 的 F1（401 循环）、F2（epoch 死分支）、F3（掩码手机回写）均已关闭；
> 残余边界见 `REVIEW.md` 与本文“已知边界”。

## 完成结论

完成（full-gate PASS）。`/auth/me` 增加统一权限快照；本地预判/字段判定与 server 同口径；
掩码语义未改；token 绑定 actor 与 denied 审计经 HTTP 用例验证；降权后下一次请求即时裁剪。

- 分支：`s9/a5-permissions`
- commit：`S9.A5: 权限/掩码对齐`；修复轮 `S9.A5 修复：401 刷新防循环/快照消费`
  → `S9.A5 修复2：掩码手机不回写/owner in_scope`（hash 见 `git log -3`）

## verifier 修复（第 3 轮）

- **F3（严重）掩码手机回写**：`AccountDetail` 记录 `initialRef`（name/phone/industry 基线），
  保存时只把**实际改动**的字段放进 patch；phone 未改动则省略，清空（trim 为空）才发送
  `null`。不做“看起来像掩码就丢弃”的启发式判断。
- **F3 账户 phone 语义**：`sanitizeAccount` 不再把联系人 `fields.mobile` 套到 `account.phone`；
  server 行带 `_masked` 时原样保留（不二次裁剪、不误解锁），返回全码即展示全码。
  因此 Web 不会上送未由用户编辑的掩码值。
- **owner 全码 in_scope**：账户渲染不再用 `owner_id == user.id` 单独判定；新增
  `ownerFullAllowed(account, user)` 复刻 `scope_allows`（all/self/team 同 team；
  team_tree 本地无 path，仅同 team 可判，子树取保守值）。`maskMobile` 的第三参改为
  `ownerFullAllowed`，调用方必须先过该判定；Web 目前无联系人手机渲染，账户 phone 走
  server 行语义，不再存在 owner 放宽点。

## verifier 修复（第 2 轮）

- **F1（严重）401 无限循环**：`permissionAwareFetch` 跳过 `/auth/me`、`/auth/refresh`、
  `/auth/login` 自身；`App.refreshPermissions` 增加单飞守卫（同一时刻只一次）与非鉴权失败
  5s 退避；`reloadProfile` 返回 401/403 时清空内存 token/user/cachedRole/scope 并
  `setLogged(false)` 回登录页。本地未推送队列在 server/desktop 侧，不被清理。
- **F2 epoch_mismatch 死分支**：删除该触发分支；epoch 不一致由每次成功 `/auth/me` 后
  `permissionsChanged` 比较检测（即“每次重拉即检测”），不再保留假触发。
- **F3 快照消费**：`sanitizeAccount/renderAccountCell/maskMobile` 接受
  `permissions.fields`，`tax_no/mobile/internal_note` 按
  `full|tail4|masked|hidden|owner_full_otherwise_*` 裁剪；App 列表/详情/搜索传入快照与
  owner 判定。字段缺失（旧 server）时退回既有角色默认值。
- **F4/F5**：实体差异与 export 既有口径只记录边界，不改 server/export。

## 做了什么

1. **统一权限快照**：`/auth/me` 在既有字段上新增
   `permissions:{modules_hash,fields:{tax_no,mobile,amount,internal_note,internal_attachment}}`；
   `permissions_epoch == identity_epoch == max(permission, identity:global)`（沿用 A3 口径）。
   `modules_hash` 是角色 × M1–M12 × CRUDXBF 矩阵的 sha256 指纹；字段位取值
   `full|tail4|masked|hidden|owner_full_otherwise_tail4|owner_full_otherwise_hidden`。
2. **本地预判**：`rules::precheck_write/precheck_allows` 复用 `role_can` + `scope_allows`；
   拒绝返回 denied（调用方据此提示、不入队）。`permission_snapshot` 提供桌面能力位结构。
3. **掩码口径不变**：`mask_entity_json` 重构为调用同一 `local_field_mode` 规则表，
   行为与 S4/R-016 实测一致（viewer 税号全掩码/手机尾 4；rep 税号尾 4、仅本人+scope 手机全码；
   合同金额/内部备注/内部附件仅 admin/director/manager）。无 server 语义变更、无迁移。
4. **离线缓存边界**：只缓存 server 已裁剪行；不可见字段本地不存在，重复裁剪不会还原（测试覆盖）。
   不可见字段写入沿用既有 `hidden_write_fields` + `audit(result=denied)` 路径。
5. **刷新触发（Web/桌面共用能力位）**：
   - `web/src/mask.ts`：`PermissionSnapshot` 类型、`permissionSnapshotOf`、`permissionsChanged`
     （epoch/modules_hash/fields 任一变化）、`shouldRefreshPermissions`（focus ≥5min）、
     `permissionAwareFetch`（401→`refresh_401`、403→`denied` 触发快照重拉，跳过 auth 自身）。
   - `web/src/App.tsx`：登录、401、DENIED、窗口聚焦 ≥5min 触发 `reloadProfile`（单飞 + 失败退避）；
     权限变化时重挂载页面，按新掩码重新拉取（R-016）；401/403 清会话回登录页；
     `AccountDetail` 按字段 dirty 提交，phone/name/industry 未改动不发送。
6. **Web 展示**：列表/详情/搜索经 `mask.ts` 的 `sanitizeAccount/renderAccountCell`，并消费
   `/auth/me.permissions.fields`（税号/手机/内部备注）；冲突页只显示字段名、不显示值。
   冲突页只显示字段名、不显示值，无泄漏面。

## 改动文件（路径:行号）

- `core/src/rules.rs:249-447`：`FieldMode`、`modules_fingerprint`、`local_field_mode`、
  `field_permissions`、`permissions_block`、`PermissionSnapshot`、`precheck_write/allows`；
  `151-214`：`mask_entity_json` 改为复用同一规则表（行为等价）。
- `server/src/http.rs:231`：`/auth/me` 接线 `permissions` 快照（epoch 由既有 A3 逻辑下发）。
- `web/src/mask.ts:22-246`：权限快照类型、字段能力位消费（sanitize/render/maskMobile）、
  账户 phone 不走联系人 fields.mobile、ownerFullAllowed（scope_allows 复刻）、
  epoch/modules_hash 变化判定、刷新触发与 fetch 包装（跳过 auth 自身）。
- `web/src/App.tsx:1-20,36-100,255-440,585-625`：单飞刷新/失败退避/401/403 清会话、
  登录+聚焦刷新、权限变化重挂载、列表/详情快照消费、详情表单 dirty 字段提交。
- `core/tests/s9_permissions.rs`（新）：5 用例。
- `server/tests/s9_permissions_http.rs`（新）：9 用例。

## 测试命令与计数

| 命令 | 结果 |
|---|---|
| `cargo test -p crm-core --test s9_permissions` | 5 passed / 0 failed |
| `cargo test -p crm-server --test s9_permissions_http` | 9 passed / 0 failed |
| `cargo test --workspace`（full-gate） | 247 passed / 0 failed |
| `pnpm --dir web test` | 30 passed / 0 failed（7 files） |
| `pnpm --dir web exec tsc --noEmit` | exit 0 |
| `cargo fmt --all --check` | exit 0 |
| `cargo fmt --manifest-path desktop/src-tauri/Cargo.toml --check` | exit 0 |
| `python3 scripts/static_check.py --repo .` | ok=true, checked=14, failures=[] |
| `bash s9/scripts/full-gate.sh a5 --skip-desktop` | **PASS**（cargo/web/tsc/fmt/static/verify 全 exit 0） |

验收用例名（精确）：
- `s9_a5_actor_self`：rep push 后 change_log.device_id = 该 token 的 session device，审计 actor=rep。
- `s9_a5_actor_forged`：body `actor_id`/`device_id` 伪造被忽略，审计与 updated_by 仍为 token 用户。
- `s9_a5_mask_rep`：rep 本人客户税号尾 4、内部备注缺失、本人手机全码（导出路径）。
- `s9_a5_mask_same_team`：rep(team) 读同团队他人：税号尾 4、手机尾 4（断言不得全码）。
- `s9_a5_mask_viewer_denied`：viewer 写金额被 server 拒绝（rejected），不落库，`audit(result=denied)`。
- `s9_a5_epoch_refresh`：降权后 epoch 递增、字段位/指纹变化，下一次请求立即全掩码（R-016）。
- `s9_a5_snapshot_me`：快照结构、两 epoch 同值、A1–A4 既有字段不回归。
- `s9_a5_local_snapshot_consistency`：同一实体/同一 actor，本地 `local_field_mode` 与 server 返回一致。
- `s9_a5_hidden_write_ignored`：rep(team) 写他人商机金额被静默忽略 + denied 审计、不落库。
- core 另含 `s9_a5_permission_snapshot`、`s9_a5_local_precheck`、`s9_a5_local_mask_parity`、`s9_a5_offline_cache_boundary`。

## 证据路径

- `s9/evidence/a5/cargo_test.log`（workspace 247）
- `s9/evidence/a5/core_s9_permissions.log`、`server_s9_permissions_http.log`
- `s9/evidence/a5/web_test.log`、`web_tsc.log`
- `s9/evidence/a5/fmt.log`、`fmt_desktop.log`
- `s9/evidence/a5/static.log`、`verify_selftest.log`、`verify_report.log`
- full-gate 汇总：`bash s9/scripts/full-gate.sh a5 --skip-desktop` → `S9 GATE PASS · a5`

## 风险 / 未覆盖 / 需决策

1. **viewer 字段级“静默忽略”不可达**：viewer 在 M1 只有 `R`，任何写请求都会在 M7 整体拒绝
   （`rejected` + denied 审计 + 不落库），不是“忽略该字段后成功”。字段级忽略路径用
   `rep(team)` 写同团队他人商机金额验证（唯一具备 U 且字段不可见的组合）。
   若要求 viewer 也“忽略后成功”，需改 RBAC/写路径，超出 A5 白名单，需主会话裁定。
2. **快照 `fields.amount` 的 owner 语义**：rep 为 `owner_full_otherwise_hidden`（商机）；
   合同金额对 rep/viewer 一律隐藏，由 `local_field_mode(entity="contract")` 与 server 保证。
   UI 若直接用 `fields.amount` 控制合同列需按 entity 再判定。字段位是字符串枚举（设计未规定取值）；
   桌面/Web 的本地判定函数已按该枚举解析，若后续评审要求布尔位再统一。
3. **本地预判未接队列入队点**：A5 只交付能力位/判定函数（`precheck_write`）；
   `core/src/sync.rs` 的入队与桌面调用点不在白名单，未接线。需 A6/整合判断是否补。
4. **F4 金额实体差异**：`permissions.fields.amount` 是单值（商机 owner 例外）；合同金额对
   rep/viewer 一律隐藏，由 `local_field_mode(entity="contract")` 与 server 保证。
   Web 的 `sanitizeAccount` 只消费 account 字段，金额展示仍依赖 server 裁剪 + 实体规则。
5. **F5 导出既有口径**：`server/src/export.rs` 对 viewer 主联系人手机输出全掩码，
   与联系人 `mask_entity_json` 的尾 4 不完全一致；属 S7 既有行为，A5 未改（白名单外）。
6. **Web 新增刷新逻辑无 JS 单测**：`web/src/*.test.ts(x)` 不在白名单，未新增用例；
   由 tsc + 既有 30 用例 + HTTP/core 用例覆盖。F2 已删除 `epoch_mismatch` 假分支，
   epoch 变化由每次成功 `/auth/me` 后的 `permissionsChanged` 检测。
7. **清空 phone 的 server 行为**：Web 已按要求发送 `null`，但 `AccountPatch.phone` 是
   `Option<String>`（null 反序列化为 None），当前 store 会当作“未提供”而不清空。
   若要真正清空需改 `core/src/models.rs`/`store/accounts.rs`（白名单外），本单元未改。
8. `--skip-desktop`：desktop 测试未在本单元重跑；A4 基线 desktop 8 passed。
