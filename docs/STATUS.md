# STATUS · CRM-Car 施工状态

> 唯一进度源：本文件「当前阶段」+ `docs/R-MATRIX.md`。中断后从「当前阶段」续跑。
> 本次交接点：**S3 出口**。S0、S1、S2、S3 的门禁已复跑；S4 起不进入。

## 元信息

| 项 | 值 |
|---|---|
| 工作区 | `/mnt/persistent/DSH NEXT/CRM-Car` |
| 交接时间 | 2026-12-13（Asia/Shanghai） |
| 执行者 | DSH 会话 `lead` |
| 需求基线 | `requirements/需求想法细节.txt` sha256 `758112c349ad4cfc50891887949e9f590c67efbf817f675879c7d86ee5f28d11`（637 行 / 33496 字符） |
| 技术栈 | A2：Tauri 2 + Rust 领域核 + React/TS；Cargo workspace + pnpm |
| 交接 tag | `s3`（S3 收口；`s2`、`s0-s1` 保留可回退） |

## 当前阶段

**S3 出口（交接暂停）**。S0–S3 门禁已复跑；S4 起不进入。

已完成并留有证据：

- S0：`docs/R-MATRIX.md` 登记 18 条 R / 80 条验收用例；非目标 N1–N6、Q1–Q8、冲突裁定 C1–C7 已记录。
- S1：monorepo（`core/`、`server/`、`web/`、`desktop/`、`migrations/`、`scripts/`）；6 端口；ULID/金额/时间基础类型；错误码；迁移框架；CI 可复现命令。
- S2：22 张业务表 + 13 张支撑表、19 个条件唯一索引、11 个只追加/单值列触发器；`change_log` 只追加；迁移 up→down→up 可逆；SQLCipher 4.5.7 + openssl；`strings` 明文 0 命中。证据：`deliverables/evidence/s2-gate.txt`。
- S3：设备注册、push/pull、`since`/`seq` 游标、`row_version` 乐观锁、`base_fields` 字段级不相交合并、`conflict` 表与裁决、墓碑、字段裁剪、`change_id` 幂等。证据：`deliverables/evidence/s3-gate.txt`（68 PASS / 0 FAIL，其中 11 条真实 TCP 冒烟 + 57 条双客户端全场景）、`server/tests/sync_api.rs`、`core/tests/sync_protocol.rs`。

S3 本阶段补齐的 5 处实现缺口（详见报告 §4.8）：

1. `pull` 下发的 `device_id` 误用当前请求设备 → 改为 `change_log` 的来源设备。
2. 离线创建只落 name/domain/tax_no/phone/email，地址/来源/规模/内部备注被静默丢弃 → 复用 `NewAccount` + `insert_account_row` 落全量允许字段。
3. 冲突裁决不写 `change_log`，其他设备永远拉不到裁决 → 在同一写入事务内补 `append_change`。
4. `client` 裁决会覆盖客户端提交的非冲突字段 → 只覆盖 `conflict_fields`。
5. `open_conflicts` 不按 scope 过滤、不裁剪快照，rep 可读到范围外客户的内部备注/税号 → 按 owner/team_path 过滤并按角色裁剪；`conflict_count` 同口径。

## 本次交接复跑结果（2026-12-13）

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace` | **93 passed / 0 failed / 30 个测试套件**（S3 新增 `test_sync_conflict_list_scoped_and_masked`） |
| S3 协议用例 | `cargo test -p crm-core --test sync_protocol` | 4 passed（幂等/合并、冲突裁决、墓碑/裁剪、冲突 scope/裁剪） |
| S3 API 用例 | `cargo test -p crm-server --test sync_api` | 2 passed（设备注册 + 双向同步、冲突裁决 API） |
| S3 门禁脚本 | `bash scripts/s3_evidence.sh` | **68 PASS / 0 FAIL**；`deliverables/evidence/s3-gate.txt`（workspace 93 条 + 定向用例 + 真实 TCP 冒烟 11 条 + 双客户端 57 条） |
| Web 测试 | `pnpm --dir web test` | 10 passed / 0 failed / 3 个测试文件 |
| 静态审计 | `python3 scripts/static_check.py --repo .` | `ok=true`，`checked=14`，`failures=[]` |
| S2 迁移用例 | `cargo test -p crm-core --test s2_migration` | 3 passed |
| S2 门禁证据 | `bash scripts/s2_evidence.sh` | 18/18 断言 PASS；`deliverables/evidence/s2-gate.txt`（沿用 S2 收口结果） |
| 报告自检 | `python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .` | 报告 28079 字符、11 章、18 条 R 矩阵齐全；**硬错误 1 项**：`必含：导出裁剪与 BOM`（S7 §7 未收口，非 S3 出口项）；警告 1 项：`存在可执行测试`（启发式计数） |
| 脚本自检 | `python3 kit/scripts/verify.py --selftest` | `{"ok": true, "selftest": "good accepted / bad rejected"}` |
| 桌面壳 | `cd desktop/src-tauri && cargo check` | 沿用 S1/S2 交接结果，本会话未改桌面代码 |
| libsecret 实测 | `bash scripts/secret_service_test.sh` | 沿用 S1 交接结果 |
| 性能 | `bash scripts/perf.sh` | 沿用 S1 交接结果；报表 6369ms 未达 2s，S8 处理 |

## S3 出口核对

| 出口项 | 结果 | 证据 |
|---|---|---|
| 双客户端脚本互通 | 通过 | `bash scripts/s3_evidence.sh`：设备注册 → A 推 → B 拉 → 不相交合并 → 同字段冲突 → 裁决 → 墓碑 → 裁剪，57 条断言 PASS；另有 11 条真实 TCP 冒烟 |
| 重复 push 幂等 | 通过 | 创建/冲突/删除三条路径重推结果一致，`change_log` 不增、`row_version` 不递增、冲突行不重复；`sync_applied` 主键 + 首次结果缓存 |
| 游标 `since`/`seq` | 通过 | `limit=2` 分 4 页 `[2,2,2,1]`，seq 严格递增、无重复、覆盖全部 7 行，`since=max` 空页 |
| 冲突可裁决 | 通过 | `POST /conflicts/{id}/resolve`：`client` 裁决后 rv5、open=0、裁决写入 `change_log`、另一设备可拉到；Web `ConflictsPage` 保留服务端/保留本地按钮 |
| 墓碑与字段裁剪 | 通过 | 删除只置 `deleted_at` + 1 条 delete 日志；rep 税号尾 4 位/内部备注移除，manager 全量，viewer 全掩码 |
| 报告 §4 | 完成 | `deliverables/施工与验收报告.md` §4（4.1–4.10）含命令、输出摘要、5 处修复与边界 |
| STATUS 更新 | 完成 | 本文件 |
| git tag s3 | 本次提交后打 | `git tag s3` |

## 未完成项（交接清单）

1. **报告 §5–§11 未完成**：S4–S8 逐阶段补；当前 §1–§4 已收口。
2. **验收矩阵只同步了 S2 项**：R-013、R-014 为 `PASS`；其余 16 条保持 `未测（对应阶段收口）`，不提前宣称通过。S3 对应端与同步补充，不新增 R 行。
3. **verify.py 仍余 1 项硬错误**：`必含：导出裁剪与 BOM`（S7 §7），S7 收口时补证据后应清零。
4. **真实桌面↔Web 双客户端联调未做**：S3 全场景驱动与 `main` 相同的 axum `Router`（不经过 TCP），另有 11 条真实 TCP 冒烟；跨进程/窗口级双端联调留 S8。
5. **离线创建仅支持 `account`**：`contact/opportunity/contract/task/activity` 在实体不存在时 push 返回 `rejected`（可见失败），待 S5/S6 扩展。
6. **删除为最后写入生效**：`op=delete` 不校验 `base_row_version`，并发「更新 vs 删除」不生成 conflict；如需强一致在 S4/S5 再定。
7. **冲突 UI 逐字段裁决未接线**：API 支持 `fields`，`ConflictsPage` 目前只有「保留服务端/保留本地」两个整单按钮；本次未做 UI 截图。
8. **`sync_status.server_time` 用系统时钟**：未走注入 `Clock` 端口，固定时钟演练中与 `last_sync_at` 不同源；属一致性问题，不影响同步判定。
9. **桌面窗口未手测**：本机无图形会话，只做 `cargo check`；托盘、文件对话框、窗口交互需在 Arch 桌面手测（S8 前补）。
10. **Secret Service 的 login collection**：无 PAM 登录时 login collection 锁定，`LibSecretProvider` 降级到 gnome-keyring 的 session collection；生产 PAM 解锁路径未实测。
11. **rustfmt 未安装**：`cargo fmt --check` 因 toolchain 缺 `rustfmt` 组件无法运行；如需纳入 CI，先 `rustup component add rustfmt`。
12. **报表性能差距**：`scripts/perf.sh` 实测 6369ms > 2000ms，S8 优化或写明差距。

## 下一步第一条命令

```bash
python3 kit/scripts/verify.py --selftest && cargo test --workspace && bash scripts/s3_evidence.sh && pnpm --dir web test && python3 scripts/static_check.py --repo .
```

确认基线仍全绿后，按 `AGENTS.md` §3 进入 **S4 横切**（统一写入链、RBAC/scope、掩码、审计触发器、登录/会话；出口=无权限写入 denied + 审计、审计表 UPDATE/DELETE 失败），不要跳阶段。

## 阶段记录

| 阶段 | 状态 | 门禁命令 | 结果摘要 |
|---|---|---|---|
| S0 立项 | 完成 | 人工核对 R-MATRIX 18/18 | 80 用例登记，无未决 Q |
| S1 骨架 | 完成 | `cargo test --workspace` + `pnpm --dir web test` | 89 + 10 全绿；6 端口可注入 |
| S2 数据 | 完成 | `cargo test -p crm-core --test s2_migration` + `bash scripts/s2_evidence.sh` | 92 全量测试绿；22 表/11 触发器；up→down→up 可逆；SQLCipher 4.5.7；`strings` 明文 0；证据落盘 |
| S3 同步 | 完成 | `bash scripts/s3_evidence.sh` + `cargo test --workspace` | 93 全量测试绿；脚本 68 PASS/0 FAIL；幂等/游标/冲突/墓碑/裁剪有断言；修复 5 处同步缺口；证据落盘 |
| S4 横切 | 未收口 | 写入链/denied/审计只追加 | 测试已有；阶段证据待写入报告 |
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
# S3 门禁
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
| 报表 P95 超标 | S8 做聚合/索引优化，或在报告 §10 写差距与影响 |
| 无图形会话无法打开 Tauri 窗口 | 以 `cargo check` + 命令层代码为证据；窗口手测列入未测清单，S8 前补 |
| 无 PAM 会话时 login keyring 锁定 | 已实现 session collection 降级并实测；生产 PAM 路径列未测 |
| 同步全场景未跨进程 | 已有真实 TCP 冒烟；S8 做桌面↔Web 实机联调并留截图 |
| 报告 §5–§11 尚未完成 | 按 S4–S8 每阶段只填本节，避免最后攒报告 |
