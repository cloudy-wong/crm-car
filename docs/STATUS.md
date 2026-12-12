# STATUS · CRM-Car 施工状态

> 唯一进度源：本文件「当前阶段」+ `docs/R-MATRIX.md`。中断后从「当前阶段」续跑。
> 本次交接点：**S4 出口**。S3 回归、S4 门禁、全量 Rust/Web 测试已复跑；S5 起不进入。

## 元信息

| 项 | 值 |
|---|---|
| 工作区 | `/mnt/persistent/DSH NEXT/CRM-Car` |
| 交接时间 | 2026-12-13（Asia/Shanghai） |
| 执行者 | DSH 会话 `lead` |
| 需求基线 | `requirements/需求想法细节.txt` sha256 `758112c349ad4cfc50891887949e9f590c67efbf817f675879c7d86ee5f28d11`（637 行 / 33496 字符） |
| 技术栈 | A2：Tauri 2 + Rust 领域核 + React/TS；Cargo workspace + pnpm |
| 交接 tag | `s4`（S4 收口；`s3`、`s2`、`s0-s1` 保留可回退） |

## 当前阶段

**S4 出口（交接暂停）**。S0–S4 门禁已复跑；S5 起不进入。

已完成并留有证据：

- S0：`docs/R-MATRIX.md` 登记 18 条 R / 80 条验收用例；非目标 N1–N6、Q1–Q8、冲突裁定 C1–C7 已记录。
- S1：monorepo（`core/`、`server/`、`web/`、`desktop/`、`migrations/`、`scripts/`）；6 端口；ULID/金额/时间基础类型；错误码；迁移框架；CI 可复现命令。
- S2：22 张业务表 + 13 张支撑表、19 个条件唯一索引、11 个只追加/单值列触发器；`change_log` 只追加；迁移 up→down→up 可逆；SQLCipher 4.5.7 + openssl；`strings` 明文 0 命中。证据：`deliverables/evidence/s2-gate.txt`。
- S3：设备注册、push/pull、`since`/`seq` 游标、`row_version` 乐观锁、`base_fields` 字段级不相交合并、`conflict` 表与裁决、墓碑、字段裁剪、`change_id` 幂等。证据：`deliverables/evidence/s3-gate.txt`（68 PASS / 0 FAIL）。
- S4：统一写入链 `M7 鉴权 → M10 审计 → M11 缓存失效`（同事务、审计失败整体回滚）；RBAC/scope 服务端裁剪；viewer/rep 字段掩码；不可见字段静默忽略 + `audit(result=denied)`；只追加触发器；登录/会话/设备 token 绑定与 401/403。证据：`deliverables/evidence/s4-gate.txt`（真实 TCP 19 PASS / 0 FAIL）、`core/tests/s4_cross_cutting.rs`、`server/tests/s4_auth_scope.rs`、`core/tests/r002_write_chain.rs`、`server/tests/r015_auth.rs`、`server/tests/r016_permissions.rs`。

## S4 本阶段补齐的实现缺口（详见报告 §5）

1. **sync push 可盲写不可见字段**：`update_account` 对 `internal_note` 有忽略逻辑，但 `sync::push` 会把 rep 推来的 `internal_note` 直接落库。新增 `rules::hidden_write_fields`，push 时过滤不可见字段，其余字段照常走写入链，并另写 `audit(result=denied)`；只含不可见字段的 push 仍先过 M7，避免被忽略绕过角色校验。
2. **机会/合同详情缺 scope 校验**：`GET /opportunities/{id}`、`GET /contracts/{id}` 只做字段掩码、不校验数据范围，rep_b 可读到别团队记录（名称等）。补 `scope_allows` → 403 `DENIED`；`GET /opportunities` 列表补 scope 过滤。
3. **掩码字段名错误**：商机/合同的币种列是 `currency`，`mask_entity_json` 删的是不存在的 `amount_currency`。改为随金额一起移除，与写路径 `hidden_write_fields` 同口径。
4. **denied 审计缺字段明细**：`audit_denied` 原先覆盖调用方 `reason`；改为「通用原因：字段明细」，denied 行可区分角色拒绝与字段级忽略。
5. **冲突裁决可盲写不可见字段**：`resolve_conflict` 的「保留客户端 / 逐字段选择」直接应用冲突快照，绕过 push 的可见性过滤。补 `hidden_write_fields` 过滤 + denied 审计，并加 `test_s4_conflict_resolution_cannot_write_hidden_fields`；只含不可见字段的裁决仍先过 M7。

## 本次交接复跑结果（2026-12-13）

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace` | **104 passed / 0 failed / 30 个测试套件**（新增 `s4_cross_cutting` 6 条 + `s4_auth_scope` 5 条） |
| S4 门禁脚本 | `bash scripts/s4_evidence.sh` | **真实 TCP 19 PASS / 0 FAIL**；`deliverables/evidence/s4-gate.txt` |
| S4 定向用例 | `cargo test -p crm-core --test s4_cross_cutting`；`-p crm-server --test s4_auth_scope` | 6 + 5 passed（回滚/不可见字段/冲突裁决/只追加/掩码/401/403/device token） |
| R-002 用例 | `cargo test -p crm-core --test r002_write_chain` | 3 passed |
| R-015/R-016 用例 | `cargo test -p crm-server --test r015_auth`；`r016_permissions` | 2 + 3 passed |
| S3 回归 | `bash scripts/s3_evidence.sh` | 68 PASS / 0 FAIL（S4 改动后复跑） |
| Web 测试 | `pnpm --dir web test` | 10 passed / 0 failed / 3 个测试文件 |
| 静态审计 | `python3 scripts/static_check.py --repo .` | `ok=true`，`checked=14`，`failures=[]` |
| 报告自检 | `python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .` | 报告约 3.55 万字符、11 章、R 矩阵齐全；**硬错误 1 项**：`必含：导出裁剪与 BOM`（S7 §7 未收口，非 S4 出口项）；警告 1 项：`存在可执行测试`（启发式计数） |
| 脚本自检 | `python3 kit/scripts/verify.py --selftest` | `{"ok": true, "selftest": "good accepted / bad rejected"}` |

## S4 出口核对

| 出口项 | 结果 | 证据 |
|---|---|---|
| 统一写入链 M7→M10→M11 同事务，审计失败回滚 | 通过 | `test_s4_audit_failure_rolls_back_write`：注入 audit INSERT 失败后 name/row_version/change_log/audit 行/cache_epoch 全部保持原值，移除触发器后写入成功 |
| 无权限写入 denied + 审计（业务不变） | 通过 | `test_r002_denied_write_audited`、`test_s4_invisible_field_update_silently_ignored_http`（viewer PATCH 403 + denied 行） |
| RBAC/scope 服务端裁剪；跨用户 403 | 通过 | `test_s4_cross_user_forbidden_403`：rep_b 读 rep 的客户/商机/合同均 403，列表 total=0；rep 调管理端点 403 |
| viewer/rep 掩码证据 | 通过 | `test_s4_masking_matrix`、`test_s4_viewer_and_rep_masking`、`test_r016_*`：税号/手机/商机额/合同额/内部备注按角色裁剪 |
| 不可见字段更新静默忽略 + audit(denied) | 通过 | `test_s4_invisible_field_patch_silently_ignored`、`test_s4_invisible_field_sync_push_ignored_and_audited`、HTTP 用例 |
| 审计/阶段历史/change_log 只追加，UPDATE/DELETE 失败 | 通过 | `test_s4_append_only_triggers`：9 条 `append_only` 触发器全部拒绝 U/D；`saved_view` 仅禁 DELETE；INSERT 仍可 |
| 登录/会话/设备 token 绑定 user；401/403 | 通过 | `test_s4_session_and_device_token_bound_to_user`、`test_s4_no_token_401`；真实 TCP 19 条断言（含自报 header 被忽略） |
| 报告 §5 | 完成 | `deliverables/施工与验收报告.md` §5（5.1–5.8） |
| STATUS 更新 | 完成 | 本文件 |
| git tag s4 | 已打（指向本次提交） | `git tag s4` |

## 未完成项（交接清单）

1. **报告 §6–§11 未完成**：S5–S8 逐阶段补；当前 §1–§5 已收口。
2. **验收矩阵**：R-002、R-013、R-014、R-016 为 `PASS`；R-015 仅第 6 条通过（整行仍 `未测`）；其余 14 条保持 `未测（对应阶段收口）`，不提前宣称。
3. **verify.py 仍余 1 项硬错误**：`必含：导出裁剪与 BOM`（S7 §7），S7 收口时补证据后应清零。
4. **真实多用户 TCP 联调未做**：真实 server 只内置 admin 引导账号；viewer/rep 的 403/掩码在 axum Router 全栈用例覆盖（同一 `router`，不经过 TCP）。跨进程双端联调留 S8。
5. **per-user 字段可见性覆盖未接线**：`PATCH /admin/users/{id}/permissions` 的 `field_visibility` 只写 `settings` 并进审计，裁剪仍按角色矩阵；自定义字段 `visible_roles` 属 S7/R-001。
6. **联系人无独立 HTTP 端点**：手机号掩码只在 rules 与 sync 层验证；Web 展示与联系 CRUD 留 S5/S7。
7. **离线创建仅支持 `account`**：`contact/opportunity/contract/task/activity` 在实体不存在时 push 返回 `rejected`，待 S5/S6 扩展。
8. **删除为最后写入生效**：`op=delete` 不校验 `base_row_version`，并发「更新 vs 删除」不生成 conflict；需强一致时在 S5 再定。
9. **冲突 UI 逐字段裁决未接线**：API 支持 `fields`，`ConflictsPage` 只有整单两个按钮；未做 UI 截图（S8）。
10. **`sync_status.server_time` 用系统时钟**：未走注入 `Clock` 端口（S8 统一）。
11. **桌面窗口未手测**：本机无图形会话，只做 `cargo check`；托盘/文件对话框/窗口交互留 S8 前手测。
12. **Secret Service login collection**：无 PAM 登录时降级 session collection，生产解锁路径未实测。
13. **rustfmt 未安装**：`cargo fmt --check` 无法运行；如需 CI 先 `rustup component add rustfmt`。
14. **报表性能差距**：`scripts/perf.sh` 实测 6369ms > 2000ms，S8 优化或写明差距。

## 下次第一条命令

```bash
python3 kit/scripts/verify.py --selftest && cargo test --workspace && bash scripts/s4_evidence.sh && pnpm --dir web test && python3 scripts/static_check.py --repo .
```

确认基线仍全绿后，按 `AGENTS.md` §3 进入 **S5 主数据与商机**（客户层级 ≤5 禁环、状态机 A/B、BR-01/02/05/06、阶段历史），不要跳阶段。

## 阶段记录

| 阶段 | 状态 | 门禁命令 | 结果摘要 |
|---|---|---|---|
| S0 立项 | 完成 | 人工核对 R-MATRIX 18/18 | 80 用例登记，无未决 Q |
| S1 骨架 | 完成 | `cargo test --workspace` + `pnpm --dir web test` | 89 + 10 全绿；6 端口可注入 |
| S2 数据 | 完成 | `cargo test -p crm-core --test s2_migration` + `bash scripts/s2_evidence.sh` | 92 全量测试绿；22 表/11 触发器；up→down→up 可逆；SQLCipher 4.5.7；`strings` 明文 0；证据落盘 |
| S3 同步 | 完成 | `bash scripts/s3_evidence.sh` + `cargo test --workspace` | 93 全量测试绿；脚本 68 PASS/0 FAIL；幂等/游标/冲突/墓碑/裁剪有断言；修复 5 处同步缺口；证据落盘 |
| S4 横切 | 完成 | `bash scripts/s4_evidence.sh` + `cargo test --workspace` | 104 全量测试绿；S4 脚本真实 TCP 19 PASS/0 FAIL；审计失败回滚/denied/only-append/401/403/device token 有断言；修复 5 处横切缺口；证据落盘 |
| S5 主数据 | 未收口 | 状态机 A/B 正反例 | 核心测试已有；报告未登记 |
| S6 合同跟进 | 未收口 | 合同金额/任务迁移 | 核心测试已有；报告未登记 |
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
| 报告 §6–§11 尚未完成 | 按 S5–S8 每阶段只填本节，避免最后攒报告 |
