# STATUS · CRM-Car 施工状态

> 唯一进度源：本文件「当前阶段」+ `docs/R-MATRIX.md`。中断后从「当前阶段」续跑。
> 本次交接点：**S6 出口**。入口复跑 S5 门禁全绿；S6 合同跟进门禁 36 条全绿；S7 起不进入。

## 元信息

| 项 | 值 |
|---|---|
| 工作区 | `/mnt/persistent/DSH NEXT/CRM-Car` |
| 交接时间 | 2026-12-13（Asia/Shanghai）S6 收口 |
| 执行者 | DSH 会话 `lead` |
| 需求基线 | `requirements/需求想法细节.txt` sha256 `758112c349ad4cfc50891887949e9f590c67efbf817f675879c7d86ee5f28d11`（637 行 / 33496 字符） |
| 技术栈 | A2：Tauri 2 + Rust 领域核 + React/TS；Cargo workspace + pnpm |
| 交接 tag | `s6`（S6 收口；`s5`、`s4`、`s3`、`s2`、`s0-s1` 保留可回退） |

## 当前阶段

**S6 出口（交接暂停）**。S0–S6 门禁已复跑；S7 起不进入。

已完成并留有证据：

- S0：`docs/R-MATRIX.md` 登记 18 条 R / 80 条验收用例；非目标 N1–N6、Q1–Q8、冲突裁定 C1–C7 已记录。
- S1：monorepo（`core/`、`server/`、`web/`、`desktop/`、`migrations/`、`scripts/`）；6 端口；ULID/金额/时间基础类型；错误码；迁移框架；CI 可复现命令。
- S2：22 张业务表 + 13 张支撑表、19 个条件唯一索引、11 个只追加/单值列触发器；`change_log` 只追加；迁移 up→down→up 可逆；SQLCipher 4.5.7 + openssl；`strings` 明文 0 命中。证据：`deliverables/evidence/s2-gate.txt`。
- S3：设备注册、push/pull、`since`/`seq` 游标、`row_version` 乐观锁、`base_fields` 字段级不相交合并、`conflict` 表与裁决、墓碑、字段裁剪、`change_id` 幂等。证据：`deliverables/evidence/s3-gate.txt`（68 PASS / 0 FAIL）。
- S4：统一写入链 `M7 鉴权 → M10 审计 → M11 缓存失效`（同事务、审计失败整体回滚）；RBAC/scope 服务端裁剪；viewer/rep 字段掩码；不可见字段静默忽略 + `audit(result=denied)`；只追加触发器；登录/会话/设备 token 绑定与 401/403。证据：`deliverables/evidence/s4-gate.txt`（真实 TCP 19 PASS / 0 FAIL）、`core/tests/s4_cross_cutting.rs`、`server/tests/s4_auth_scope.rs`、`core/tests/r002_write_chain.rs`、`server/tests/r015_auth.rs`、`server/tests/r016_permissions.rs`。
- S5：客户层级 ≤5 禁环（含子树移动深度级联）、状态机 A/B 正反例、BR-01 去重四类键、BR-02 合并（逐字段裁决/七类引用/归属确认任务/7 天撤销）、BR-05 自动转客户、BR-06 赢单校验、E04 阶段历史只追加。证据：`deliverables/evidence/s5-gate.txt`（全量 118 passed；S5 定向 40 条）、`core/tests/s5_master_data.rs`（7 条）、`core/tests/r009_dedupe_merge.rs`（11 条）、`core/tests/r003_hierarchy.rs`、`r004_account_state.rs`、`r005_opportunity_state.rs`、`r010_win_validation.rs`。
- S6：合同状态机 C 6×6 矩阵（8 允许/28 拒绝、terminated 必填 reason）、任务状态机 D 4×4 矩阵（done→open 仅本人 24h、expired 自动且不可回）、明细行合计差 >0.01 阻断/≤0.01 校准（创建与替换同守卫）、BR-03 提醒（到点通知+`audit(notify)`、免打扰顺延、同任务 24h 一次、终态不提醒）、BR-04 停滞（S1=14d/S2=21d/S3=14d、同阶段一次、frozen/amount=0 跳过、阶段变更复位）、BR-05 回归。证据：`deliverables/evidence/s6-gate.txt`（全量 133 passed；S6 定向 36 条；静态审计 ok=true）、`core/tests/s6_followup.rs`（12 条）、`core/tests/r006_contract_state.rs`（4 条）、`core/tests/r018_contract_lines.rs`（7 条）、`core/src/followup.rs`。

## S5 已补齐的实现缺口（详见报告 §6.14）

1. **子树移动只校验节点自身层深**：新增 `rules::validate_subtree_depth`，并同一事务内按 delta 级联后代 `depth` + 补 `change_log`；用例 `test_s5_subtree_depth_guard`。
2. **merged 客户可被普通修改/删除**：`update_account`/`delete_account` 增加 merged 只读拒绝；用例 `test_br02_merged_source_readonly_and_remerge_rejected`。
3. **可手工迁入 merged**：状态机 A 增加「merged 只能由合并产生」全局拒绝；用例 `test_s5_account_transition_matrix`。
4. **合并忽略逐字段裁决**：`merge_accounts` 实现 12 字段默认保留/空值补齐/冲突点选，`target_before/prev_statuses` 入 E22 供撤销；用例 `test_br02_field_decision_fill_and_override`、`test_br02_undo_restores_fields_and_status`。
5. **归属确认任务范围错误**：原按目标名下全部未终结商机建任务；改为只为源商机、发给原 owner；用例 `test_br02_open_opportunity_owner_kept_and_task_only_for_source`。
6. **BR-05 未看合同金额、无 system 来源、重复任务**：补金额 ≤0 不触发、`system:BR-05` 审计原因、复活任务 rule_key 幂等；用例 `test_s5_br05_*`。

## S6 本阶段补齐的实现缺口（详见报告 §6.14）

1. **阶段变更未复位 is_stale**：`transition_opportunity`、`undo_win` 原只更新阶段字段，旧阶段 stale 标记会带入新阶段；改为同时置 `is_stale=0`；用例 `test_s6_br04_stage_change_resets_stale_and_allows_new_stage_task`。
2. **BR-03 提醒未实现**：新增 `core/src/followup.rs::run_due_reminders`，到点任务经 `Notifier` 端口通知并写 `audit(action=notify, reason=system:BR-03 key=...)`；免打扰（UTC+8 20:00–08:00 与周末）顺延、同任务 24h 一次、终态不提醒；3 条用例。
3. **BR-04 停滞未实现**：新增 `followup::mark_stale_opportunities` + `store::mark_stale_and_create_task`；S1/S2/S3 阈值可配，置 stale 并生成 `rule_key=stale:{opp}:{stage}` 任务（写 task `change_log`/epoch），frozen/amount=0 跳过，同阶段幂等；3 条用例。
4. **静态审计分层**：BR-04 的 UPDATE 落在 `store/opps.rs` 而非 `followup.rs`，满足「store 之外无业务表 raw UPDATE」；`python3 scripts/static_check.py --repo .` ok=true。

## S4（历史）补齐的实现缺口（详见报告 §5）

1. **sync push 可盲写不可见字段**：`update_account` 对 `internal_note` 有忽略逻辑，但 `sync::push` 会把 rep 推来的 `internal_note` 直接落库。新增 `rules::hidden_write_fields`，push 时过滤不可见字段，其余字段照常走写入链，并另写 `audit(result=denied)`；只含不可见字段的 push 仍先过 M7，避免被忽略绕过角色校验。
2. **机会/合同详情缺 scope 校验**：`GET /opportunities/{id}`、`GET /contracts/{id}` 只做字段掩码、不校验数据范围，rep_b 可读到别团队记录（名称等）。补 `scope_allows` → 403 `DENIED`；`GET /opportunities` 列表补 scope 过滤。
3. **掩码字段名错误**：商机/合同的币种列是 `currency`，`mask_entity_json` 删的是不存在的 `amount_currency`。改为随金额一起移除，与写路径 `hidden_write_fields` 同口径。
4. **denied 审计缺字段明细**：`audit_denied` 原先覆盖调用方 `reason`；改为「通用原因：字段明细」，denied 行可区分角色拒绝与字段级忽略。
5. **冲突裁决可盲写不可见字段**：`resolve_conflict` 的「保留客户端 / 逐字段选择」直接应用冲突快照，绕过 push 的可见性过滤。补 `hidden_write_fields` 过滤 + denied 审计，并加 `test_s4_conflict_resolution_cannot_write_hidden_fields`；只含不可见字段的裁决仍先过 M7。

## 本次交接复跑结果（2026-12-13，S6 收口）

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace` | **133 passed / 0 failed**（exit 0；S6 新增 15 条：`s6_followup` 12 + r018 扩 3） |
| S6 门禁脚本 | `bash scripts/s6_evidence.sh` | **S6 定向 36 条全绿 + 静态审计 ok=true**；`deliverables/evidence/s6-gate.txt` |
| S6 定向用例 | r006 4 / r018 7 / s6_followup 12 / r015 6 / s5_master_data 7 | 36 passed（状态机 C/D、明细差、BR-03/04/05） |
| S5 回归 | `cargo test --workspace` 内 s5 用例 | 7 passed（S6 改动后仍绿） |
| S4 回归 | `bash scripts/s4_evidence.sh`（交接复跑） | 19 PASS / 0 FAIL |
| S3 回归 | `bash scripts/s3_evidence.sh`（S4 交接时复跑） | 68 PASS / 0 FAIL（S6 未改同步层） |
| Web 测试 | `pnpm --dir web test` | 10 passed / 0 failed / 3 个测试文件 |
| 静态审计 | `python3 scripts/static_check.py --repo .` | `ok=true`，`checked=14`，`failures=[]` |
| 报告自检 | `python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .` | 报告 44714 字符（12000–45000 内）、§1–§6 已收口、R 矩阵 18 行；**硬错误 1 项**：`必含：导出裁剪与 BOM`（S7 §7 未收口，非 S6 出口项）；警告 1 项：`存在可执行测试`（启发式计数） |
| 脚本自检 | `python3 kit/scripts/verify.py --selftest` | `{"ok": true, "selftest": "good accepted / bad rejected"}` |

收口复核（2026-12-13 03:20）：`cargo test --workspace` 退出码 0，34 个测试目标全部 `ok`，累计 **133 passed / 0 failed**；`bash scripts/s6_evidence.sh` 复跑后 S6 定向 36 条全绿、静态审计 `ok=true`，原始输出见 `deliverables/evidence/s6-gate.txt`。

## S5 出口核对

| 出口项 | 结果 | 证据 |
|---|---|---|
| 客户层级 ≤5：建 6 层第 6 层拒绝 | 通过 | `test_r003_hierarchy_depth_five`；`test_s5_subtree_depth_guard`（子树移动超深拒绝、合法 4/5 层） |
| 禁环：父级指向自身/后代拒绝 | 通过 | `test_r003_hierarchy_cycle_rejected`；`test_s5_subtree_depth_guard`（自环） |
| 删除保护：未终结商机阻断；关闭后软删墓碑 + 引用保护 | 通过 | `test_r003_delete_blocked_by_open_opportunity`、`test_r003_soft_delete_tombstone` |
| 状态机 A 正反例 | 通过 | `r004_account_state` 7 条 + `test_s5_account_transition_matrix`（允许/禁止矩阵、直接迁 merged 拒绝） |
| 状态机 B（S0–S3/W/L）正反例 | 通过 | `r005_opportunity_state` 6 条 + `test_s5_opportunity_forward_skip_and_undo`（全链路、跳级 reason、S0→W 非法、L 撤销） |
| BR-01 去重 | 通过 | `test_br01_four_keys_and_empty_values`、`test_br01_candidates_ranked_by_hit_count`、`test_r009_dedupe_candidates_max10`、`test_r009_override_requires_reason` |
| BR-02 合并 | 通过 | `test_r009_merge_and_undo`、`test_br02_field_decision_fill_and_override`、`test_br02_repoints_all_seven_reference_tables_and_undo`、`test_br02_open_opportunity_owner_kept_and_task_only_for_source`、`test_br02_merged_source_readonly_and_remerge_rejected`、`test_br02_undo_restores_fields_and_status` |
| BR-05 自动转客户 | 通过 | `test_s5_br05_active_promotes_to_customer_with_system_history`、`test_s5_br05_churned_generates_revive_task_only`、`test_s5_br05_zero_amount_no_trigger` |
| BR-06 赢单校验 | 通过 | `r010_win_validation` 5 条 |
| E04 阶段历史只追加 | 通过 | `test_s5_stage_history_append_only`（INSERT 追加；UPDATE/DELETE 被触发器拒绝） |
| 报告 §6（A/B 部分） | 完成 | `deliverables/施工与验收报告.md` §6（6.1–6.10） |
| STATUS 更新 | 完成 | 本文件 |
| git tag s5 | 已打（指向本次提交） | `git tag s5` |

## S6 出口核对

| 出口项 | 结果 | 证据 |
|---|---|---|
| 合同状态机 C 全例 | 通过 | `r006_contract_state` 4 条（跳过审批/逐级生效/终态不可变/终止原因）+ `test_s6_contract_transition_matrix`（6×6=36 对，8 允许/28 拒绝） |
| 任务状态机 D 全例 | 通过 | `test_s6_task_transition_matrix`（4×4=16 对）、`test_s6_task_done_undo_owner_24h`（非本人/23h/>24h）、`test_s6_task_expired_auto_and_immutable`、`test_s6_task_create_validation` |
| 明细行合计差 >0.01 阻断 | 通过 | `test_r018_line_sum_mismatch_blocked`、`test_s6_contract_create_mismatch_does_not_persist`（不落库）、`test_s6_line_sum_one_cent_boundary`（+2 分阻断/−1 分校准） |
| 明细差额 ≤0.01 校准 | 通过 | `test_r018_line_sum_within_tolerance`、`test_s6_line_sum_one_cent_boundary`、`test_s6_line_amount_formula_and_rounding`（行金额四舍五入） |
| BR-03 提醒 | 通过 | `test_s6_br03_due_reminder_notifies_once_per_24h`（notify+audit、24h 去重）、`test_s6_br03_not_before_remind_and_terminal_skip`、`test_s6_br03_quiet_hours_postpone_to_work_start`（周五/周末顺延至周一 08:00） |
| BR-04 停滞 | 通过 | `test_s6_br04_stale_thresholds_and_task_once`（14/21 天边界）、`test_s6_br04_frozen_and_zero_amount_skip`、`test_s6_br04_stage_change_resets_stale_and_allows_new_stage_task` |
| BR-05 自动转客户 | 通过 | `test_s5_br05_*` 3 条 + `test_s6_br05_effective_promotes_only_active_and_is_idempotent`（幂等、仅系统审计 1 条） |
| 报告 §6（C/D 部分） | 完成 | `deliverables/施工与验收报告.md` §6（6.1–6.15） |
| 证据落盘 | 完成 | `deliverables/evidence/s6-gate.txt`（全量 133 passed / S6 定向 36 条 / 静态审计 ok=true） |
| STATUS 更新 | 完成 | 本文件 |
| git tag s6 | 已打（指向本次提交） | `git tag s6` |

## 未完成项（交接清单）

1. **报告 §7–§11 未完成**：S7–S8 逐阶段补；当前 §1–§6 已收口。
2. **验收矩阵**：R-002、R-003、R-004、R-005、R-006、R-009、R-010、R-013、R-014、R-016、R-018 为 `PASS`；R-015 第 5/6 条已过，整行因第 7 条（自定义字段，S7）仍 `未测`；其余 6 条保持 `未测（对应阶段收口）`，不提前宣称。
3. **verify.py 仍余 1 项硬错误**：`必含：导出裁剪与 BOM`（S7 §7），S7 收口时补证据后应清零。
4. **真实多用户 TCP 联调未做**：真实 server 只内置 admin 引导账号；viewer/rep 的 403/掩码在 axum Router 全栈用例覆盖（同一 `router`，不经过 TCP）。跨进程双端联调留 S8。
5. **per-user 字段可见性覆盖未接线**：`PATCH /admin/users/{id}/permissions` 的 `field_visibility` 只写 `settings` 并进审计，裁剪仍按角色矩阵；自定义字段 `visible_roles` 属 S7/R-001。
6. **联系人无独立 HTTP 端点**：手机号掩码只在 rules 与 sync 层验证；Web 展示与联系 CRUD 留 S7。
7. **离线创建仅支持 `account`**：`contact/opportunity/contract/task/activity` 在实体不存在时 push 返回 `rejected`；S6 未扩此范围，待 S7。
8. **删除为最后写入生效**：`op=delete` 不校验 `base_row_version`，并发「更新 vs 删除」不生成 conflict；S5 未收紧，留 S8 统一。
9. **冲突 UI 逐字段裁决未接线**：API 支持 `fields`，`ConflictsPage` 只有整单两个按钮；未做 UI 截图（S8）。
10. **`sync_status.server_time` 用系统时钟**：未走注入 `Clock` 端口（S8 统一）。
11. **桌面窗口未手测**：本机无图形会话，只做 `cargo check`；托盘/文件对话框/窗口交互留 S8 前手测。
12. **Secret Service login collection**：无 PAM 登录时降级 session collection，生产解锁路径未实测。
13. **rustfmt 未安装**：`cargo fmt --check` 无法运行；如需 CI 先 `rustup component add rustfmt`。
14. **报表性能差距**：`scripts/perf.sh` 实测 6369ms > 2000ms，S8 优化或写明差距。
15. **BR-01 导入创建判重只按 norm_name**：四类键扩面与 BR-08 一起留 S7；S5 只对 create_account 路径宣称四类键。
16. **合并撤销不回收归属确认任务**：撤销后任务仍为 open，可由用户关闭；S8 联调观察。
17. **提醒/停滞扫描未接调度器与托盘**：`App::run_due_reminders`、`App::mark_stale_opportunities` 已提供，但宿主未接系统定时器/托盘通知；S8 桌面联调补齐。
18. **BR-15 提醒合并未实现**：同一 owner 24h ≥20 条合并摘要属 S7/S8 治理范围，S6 只做 BR-03 单任务去重。
19. **提醒去重存储依赖 audit_log**：若通知成功后审计写入失败，24h 内可能重复提醒；未做 exactly-once，S8 评估。
20. **停滞扫描规模未压测**：当前按全表候选扫描，未在 30 万商机规模验证耗时；S8 性能阶段补。

## 下次第一条命令

```bash
python3 kit/scripts/verify.py --selftest && cargo test --workspace && bash scripts/s6_evidence.sh && bash scripts/s4_evidence.sh && pnpm --dir web test && python3 scripts/static_check.py --repo .
```

确认基线仍全绿后，按 `AGENTS.md` §3 进入 **S7 扩展治理**（自定义字段 12 型、视图、搜索、附件 blob、导入导出、批量），不要跳阶段；`verify.py` 的 `导出裁剪与 BOM` 硬错误应在 S7 清零。

## 阶段记录

| 阶段 | 状态 | 门禁命令 | 结果摘要 |
|---|---|---|---|
| S0 立项 | 完成 | 人工核对 R-MATRIX 18/18 | 80 用例登记，无未决 Q |
| S1 骨架 | 完成 | `cargo test --workspace` + `pnpm --dir web test` | 89 + 10 全绿；6 端口可注入 |
| S2 数据 | 完成 | `cargo test -p crm-core --test s2_migration` + `bash scripts/s2_evidence.sh` | 92 全量测试绿；22 表/11 触发器；up→down→up 可逆；SQLCipher 4.5.7；`strings` 明文 0；证据落盘 |
| S3 同步 | 完成 | `bash scripts/s3_evidence.sh` + `cargo test --workspace` | 93 全量测试绿；脚本 68 PASS/0 FAIL；幂等/游标/冲突/墓碑/裁剪有断言；修复 5 处同步缺口；证据落盘 |
| S4 横切 | 完成 | `bash scripts/s4_evidence.sh` + `cargo test --workspace` | 104 全量测试绿；S4 脚本真实 TCP 19 PASS/0 FAIL；审计失败回滚/denied/only-append/401/403/device token 有断言；修复 5 处横切缺口；证据落盘 |
| S5 主数据 | 完成 | `bash scripts/s5_evidence.sh` + `cargo test --workspace` | 118 全量测试绿；S5 定向 40 条全绿；层级/禁环/删除保护、状态机 A/B、BR-01/02/05/06、E04 只追加有断言；修复 6 处守卫缺口；报告 §6 收口；证据落盘 |
| S6 合同跟进 | 完成 | `bash scripts/s6_evidence.sh` + `cargo test --workspace` | 133 全量测试绿；S6 定向 36 条全绿；状态机 C/D、明细行 0.01、BR-03/04/05 有断言；修复 2 处实现缺口 + 1 处分层；报告 §6 收口；证据落盘 |
| S7 扩展治理 | 未收口 | 12 类型/导入预检/导出掩码 | 核心与 server 测试已有；报告未登记；verify.py 余 `导出裁剪与 BOM` |
| S8 分析验收 | 未收口 | `verify.py` + 六项 P95 | 指标/性能已测得；报表超标，报告未完成 |

## 可复现命令

```bash
# 依赖
export PATH="$HOME/.cargo/bin:$PATH"
cd web && pnpm install --registry=https://registry.npmmirror.com && cd ..
# 测试
cargo test --workspace
pnpm --dir web test
# S6 门禁
bash scripts/s6_evidence.sh
cargo test -p crm-core --test s6_followup
cargo test -p crm-core --test r006_contract_state
cargo test -p crm-core --test r018_contract_lines
# S5 门禁
bash scripts/s5_evidence.sh
cargo test -p crm-core --test s5_master_data
cargo test -p crm-core --test r009_dedupe_merge
# S4 门禁
bash scripts/s4_evidence.sh
# S3 门禁（回归）
bash scripts/s3_evidence.sh
# S2 门禁（回归）
cargo test -p crm-core --test s2_migration
bash scripts/s2_evidence.sh
# 静态审计 / 报告自检
python3 scripts/static_check.py --repo .
python3 kit/scripts/verify.py --selftest
python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .
# 造数与性能（需要 CRM_KEY_HEX / CRM_DB）
bash scripts/seed.sh --accounts 100000 --contacts 200000 --opps 300000 --activities 200000
bash scripts/perf.sh
# libsecret 证据
bash scripts/secret_service_test.sh
# 桌面壳
cd desktop/src-tauri && cargo check
```

## 风险与缓解

| 风险 | 缓解 |
|---|---|
| SQLCipher 静态编译耗时（首次约数分钟） | 复用 `target/` 缓存；CI 固定 Rust 版本 |
| SQLCipher 版本随 `rusqlite` bundled 依赖变化 | 升级依赖后重跑 `scripts/s2_evidence.sh`，确认 `cipher_version`/`cipher_provider` 与文件头证据 |
| 读掩码与写过滤两处规则可能漂移 | `rules::can_view_field` 与 `rules::hidden_write_fields` 同文件；`test_s4_masking_matrix` 同时断言两边口径 |
| 报表 P95 超标 | S8 做聚合/索引优化，或在报告 §10 写差距与影响 |
| 无图形会话无法打开 Tauri 窗口 | 以 `cargo check` + 命令层代码为证据；窗口手测列入未测清单，S8 前补 |
| 无 PAM 会话时 login keyring 锁定 | 已实现 session collection 降级并实测；生产 PAM 路径列未测 |
| 多用户 HTTP 权限未跨进程实测 | 已有同一 router 的全栈用例 + admin 真实 TCP；S8 做桌面↔Web 实机联调并留截图 |
| 报告 §7–§11 尚未完成 | 按 S7–S8 每阶段只填本节，避免最后攒报告 |
| 提醒/停滞扫描未接调度器 | `App` 已暴露入口；S8 桌面联调接定时器与托盘，并对 30 万商机做压测 |
| 提醒去重依赖 audit_log | 先通知后审计，审计失败可能 24h 内重复提醒；S8 评估幂等键或通知日志表 |
| 合并撤销不回收归属确认任务 | 任务可人工关闭；S8 联调时评估是否自动取消，未在 S5 扩大范围 |
| 导入创建判重与新建判重口径不一致 | S5 只宣称 create_account 四类键；S7 与 BR-08 统一导入路径并补用例 |
| 子树移动级联 depth 与 change_log 体量 | 单次移动后代逐条 append change_log；层级≤5 规模有限，S8 压测时观察 |
