# S9.0A 设计复审记录（第 2 轮）

- 评审者：verifier-0a（fresh、只读）；对象：design/identity.md（303 行）、SUMMARY.md（46 行）
- 上轮结论 FAIL（5 条 Finding）；本轮结论：**PASS**（5 条均已修复；2 处措辞建议，不阻塞）

## 5 条 Finding 复核

| # | 上轮问题 | 结论 | 复核证据 |
|---|---|---|---|
| F1 | 手机/税号掩码口径 | 已修复 | §3.5 L170-173 与 `core/src/rules.rs:152-177` 实测一致：viewer 手机尾 4、税号全 `********`；rep 仅 `owner_id==actor.user_id && in_scope` 全码，同 team 他人尾 4；新增反例 `s9_a5_mask_same_team`（§7 L264）成立 |
| F2 | 错误体/状态码 | 已修复 | §3.2 L92-96：`{error,message,details}`、`VALIDATION/REQUIREMENT` 422、无 400、E_* 降为 `details.reason`；对齐 `server/src/error.rs:38-43`、`core/src/foundation.rs:366-390`、`web/src/api.ts:169` |
| F3 | table_for 身份冲突 | 已修复 | §3.3 L126-127 明确身份不复用 `table_for`，走独立 `identity_apply` 与白名单；§9 A3 L298 不改 `table_for`/push/pull/apply；push 身份仍 Rejected（L109） |
| F4 | owner vs R-007 | 已修复 | §3.5 L176-183 直接复用 `rules::validate_transfer`（:77-93）：rep 同团队允许、跨团队 403 DENIED、目标非 active 422、版本不匹配 409；与 `core/tests/r007_transfer.rs:6-16` 一致 |
| F5 | A5 无落点/epoch | 已修复 | §3.3 L118-122 补 `permissions_epoch`/`identity_epoch` 同值兼容与刷新时机；§9 A5 L300 补 actor 取 token、忽略 body `actor_id`、denied 审计记本人 |

## 剩余建议（不阻塞）

- **[建议]** §3.5 L170 句首“viewer 手机/税号尾 4 位”与括注“税号全 `********`”矛盾，建议改为“viewer 手机尾 4 位、税号全掩码”，避免 A5 误实现。
- **[建议]** §3.3 L117 team 删除仍写 `409 E_TEAM_HAS_USERS`，未按新契约写 `409 CONFLICT + details.reason`（§3.2 表已正确）。

## 计数与卫生

- 矩阵 34 条 = 17 正 + 17 反（awk 核对），与 SUMMARY 一致；新增反例位于 §7。
- `git status --short` 仍仅 `?? s9/design/identity.md`、`?? s9/evidence/0a/`（本文件在目录内）。
- `python3 scripts/static_check.py --repo .` → exit=0，`{"ok":true,"checked":14,"failures":[]}`。
- 未读 `crm-car-design/`；未改设计/代码；未 commit/tag。

## 证据

- 行号对照：`rules.rs:152-177`、`error.rs:38-43`、`foundation.rs:366-390`、`api.ts:169/181`、`r007_transfer.rs:6-16`、`http.rs:71-136/183`
- 第 1 轮记录已被本文件覆盖（未提交）
