# S9.A5 独立验收记录（3 轮：FAIL → FAIL → PASS）

- 实现分支：`s9/a5-permissions`；commit `ffcafff`（首版）、`434ff2a`（第 1 轮修复）、`2c84bfa`（第 2 轮 F3 修复）
- 第 1 轮 verifier：**FAIL**（1 严重 + 3 一般）
- 第 2 轮 verifier：**FAIL**（F1/F2 关闭；F3 未关闭，新增阻塞级回写缺陷）→ 按链规则停链
- 用户明确恢复后：修 F3 → 第 3 轮 verifier **PASS** → 合并 master、tag `s9.a5`
- 合并提交：`ae1729d`（merge --no-ff）

## 第 1 轮

独立复跑：core `s9_permissions` 5/0、server `s9_permissions_http` 9/0、`full-gate a5 --skip-desktop` PASS
（workspace 247/0、web 30/0、tsc/fmt/static/verify 全 0）。

已核对：6 个指定用例名齐全且走真实 HTTP+DB 断言；掩码重构与旧行为逐分支等价（r016 全绿）；
改动 7 文件均在白名单；无迁移/密钥入证据。

Findings：
1. [严重] Web 401 无限循环：`permissionAwareFetch` 对任何 401（含 `/auth/me` 自身）排队刷新，
   `refreshPermissions` 无单飞守卫，refresh 失败不清 token；session 撤销后会持续重试且不回登录页。
2. [一般] `epoch_mismatch` 无发射点（死代码）。
3. [一般] Web 渲染仍硬编码字段可见性，未消费 `permissions.fields`。
4. [一般] `fields.amount` 单值无法表达实体差异（商机 vs 合同）。
5. [建议] `s9_a5_mask_rep` 本人手机全码仅经 `export.csv` 验证，HTTP `/contacts/:id` 未覆盖。

处置：退回实现者修复 1 次（F1 必修，F2/F3 尽量）。

## 第 2 轮

独立复跑：core 5/5、server 9/9、web 30/30、tsc 0、`full-gate a5 --skip-desktop` PASS（workspace 247）。

- **F1 关闭**：用真实 ApiClient + `permissionAwareFetch` 复现撤销会话——10 并发 401 仅触发
  `/auth/me` 1 次、总请求 22、空闲 1s 增 0、token 清空；日志 `verify2-f1-sim.log`。
- **F2 关闭**：删除假触发；epoch 变化改为每次成功 `/auth/me` 后 `permissionsChanged` 比较。
- **F3 未关闭**：修复引入阻塞级回写缺陷：
  - `web/src/mask.ts:53-56` 用 contact 的 `fields.mobile` 位裁剪 account 的 `phone`；
  - `web/src/App.tsx:600/614` 详情以掩码值初始化 `phone`，保存时**无条件**回写；
  - `core/src/store/accounts.rs:426-428` 对 `patch.phone` 直接落库。
  - 后果：rep（scope=team）修改同 team 他人客户任一字段，会把真实手机号写成 `********5678`。
  - 最小修复：详情表单记录 `initialPhone`，仅当用户实际改动 phone 时才放入 patch。
- [一般] owner 全码判定仅比较 `owner_id`，缺 server 的 `in_scope`（`App.tsx:394/411`）。
- [一般] epoch 仅在成功 `/auth/me` 后检出；持续聚焦且无 401/403 时不主动刷新。

## 证据（git 忽略）

`s9/evidence/a5/verify-*.log`、`verify2-*.log`（含 core/server 定向测试、full-gate、F1 复现、掩码复现）。

## 第 3 轮（`2c84bfa`，F3 修复后）

独立复跑：core 5/5、server 9/9（6 个指定用例全 ok）、web 30/30、tsc 0、
`full-gate a5 --skip-desktop` PASS（workspace 247/0；fmt/static/verify 全 0）。
`179bcd5..HEAD` 仅 7 文件，全在白名单；无迁移、无密钥入日志。

- **F3 关闭**：`App.tsx:585-609` 用 `initialRef`（name/phone/industry）做基线，patch 只含实际改动键；
  全仓仅 `App.tsx:608` 调 `updateAccount`；phone 未改必不上送。`mask.ts:45-53` 不再把 contact 的
  `fields.mobile` 套到 account.phone，server 行 `_masked` 原样保留（Node 17 断言覆盖不二次裁剪/不解锁）。
- **owner 全码**：`ownerFullAllowed` 复刻 `owner_id==actor && in_scope`；all/self/team 真、team_tree
  本地无 path 取保守 tail4、未知 false；不会解锁 server 掩码值。
- **F1/F2 仍关闭**：401 单飞/清会话、epoch 比较未被破坏。

非阻塞 findings：
1. [建议] `ownerFullAllowed/maskMobile` 暂无生产调用点、无单测（Web 无联系人手机页）。
2. [建议] 清空 phone 发 null，但 server `AccountPatch.phone: Option` 视为未提供而不清空（白名单外，已记录）。
3. [建议] 手机全码仍只经 `export.csv` 验证，HTTP `/contacts/:id` 未覆盖。
4. [建议] 分支缺 REVIEW/CONTEXT（在 master）；合并时 SUMMARY add/add 冲突取分支版本并补本轮记录。
5. [确认] account.phone 按 server 行显示全码（需求字段表仅 contact.mobile 掩码），非口径回归。

结论：**PASS**，合并 master、tag `s9.a5`。

## 恢复步骤（已执行）

1. `git switch s9/a5-permissions`。
2. 修 F3（phone 仅实际编辑时回写 + owner `in_scope`），复跑定向测试与 `full-gate a5 --skip-desktop`。
3. 起 fresh verifier；PASS 后 merge/commit/tag `s9.a5`，再按链规则排 A6。
