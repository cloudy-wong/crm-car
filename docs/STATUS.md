# STATUS · CRM-Car 施工状态

> 唯一进度源：本文件「当前阶段」+ `docs/R-MATRIX.md`。中断后从「当前阶段」续跑。
> 本次交接点：**S1 出口**。不要从本文件推断 S2 及以后已按门禁收口——代码有提前落地的部分，但未逐阶段验收。

## 元信息

| 项 | 值 |
|---|---|
| 工作区 | `/mnt/persistent/DSH NEXT/CRM-Car` |
| 交接时间 | 2026-12-13（Asia/Shanghai） |
| 执行者 | DSH 会话 `lead` |
| 需求基线 | `requirements/需求想法细节.txt` sha256 `758112c349ad4cfc50891887949e9f590c67efbf817f675879c7d86ee5f28d11`（637 行 / 33496 字符） |
| 技术栈 | A2：Tauri 2 + Rust 领域核 + React/TS；Cargo workspace + pnpm |
| 交接 tag | `s0-s1`（git init 后打） |

## 当前阶段

**S1 出口（交接暂停）**。S0、S1 的门禁已复跑；S2 起不进入。

已完成并留有证据：

- S0：`docs/R-MATRIX.md` 登记 18 条 R / 80 条验收用例；非目标 N1–N6、Q1–Q8、冲突裁定 C1–C5 已记录。
- S1：monorepo（`core/`、`server/`、`web/`、`desktop/`、`migrations/`、`scripts/`）；6 端口；ULID/金额/时间基础类型；错误码；迁移框架；CI 可复现命令。

代码层面已提前落地的部分（**未按 S2–S8 门禁收口**）：

- 22 表 DDL + 只追加触发器 + SQLCipher 打开（S2 主体）。
- server：认证会话、设备、push/pull、冲突表、字段裁剪（S3/S4 主体）。
- 客户/商机/合同/任务状态机与 BR-01/02/05/06、去重合并、批量、导入导出、M-11（S5–S8 主体）。
- Web：登录/客户/商机/冲突/指标页面与 10 个前端测试。
- 桌面：Tauri 2 壳 + 7 个命令，`cargo check` 通过。

## 本次交接复跑结果（2026-12-13）

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace` | **89 passed / 0 failed / 29 个测试套件**（含 core 18 个验收测试文件 + server 4 个） |
| Web 测试 | `pnpm --dir web test` | **10 passed / 0 failed / 3 个测试文件** |
| 静态审计 | `python3 scripts/static_check.py --repo .` | `ok=true`，`failures=0`（K1/K2/K3、22 表、只追加触发器、写入链、同步标识） |
| 桌面壳 | `cd desktop/src-tauri && cargo check` | 通过（Tauri 2 + WebKitGTK 4.1） |
| libsecret 实测 | `bash scripts/secret_service_test.sh` | `{"ok":true,"provider":"libsecret/Secret Service","stored_and_loaded":true}`（隔离 dbus 会话 + gnome-keyring） |
| 性能（10 万客户 / 20 万联系人 / 30 万商机 / 20 万活动） | `bash scripts/perf.sh` | 列表 144.9ms、搜索 127.8ms、保存 237.3ms、导入 5 万 31.7s、启动 171.4ms 均达标；**报表 6369ms 未达 2s** |

## 未完成项（交接清单）

1. **报告未完成**：`deliverables/施工与验收报告.md` 目前只填 §1、§2；§3–§11 与 R-001…R-018 证据矩阵尚未填，`kit/scripts/verify.py` 尚未正式跑。
2. **阶段门禁未逐条收口**：S2 的迁移回滚/`strings` 持久证据、S3 的双客户端脚本、S5–S8 的逐条证据还没有写进报告与 `docs/R-MATRIX.md` 的结果列。
3. **报表性能差距**：`scripts/perf.sh` 实测 6369ms > 2000ms（10 万客户 / 30 万商机 / 5 年口径），需优化 SQL/聚合或在报告中写明差距与影响。
4. **桌面窗口未手测**：本机无图形会话，只做了 `cargo check`；托盘、文件对话框、窗口交互需在 Arch 桌面手测。
5. **Secret Service 的 login collection**：无 PAM 登录时 login collection 锁定，`LibSecretProvider` 降级到 gnome-keyring 的 session collection；生产环境 PAM 解锁路径未实测。
6. **R-MATRIX 状态列**：用例已登记，结果列尚未批量写 PASS/证据（报告矩阵时应同步）。

## 下一步第一条命令

```bash
python3 kit/scripts/verify.py --selftest && cd web && pnpm test && cd .. && cargo test --workspace
```

确认基线仍全绿后，再按 `AGENTS.md` §3 进入 **S2 收口**（迁移可逆 + SQLCipher 证据 + 报告增量），不要跳阶段。

## 阶段记录

| 阶段 | 状态 | 门禁命令 | 结果摘要 |
|---|---|---|---|
| S0 立项 | 完成 | 人工核对 R-MATRIX 18/18 | 80 用例登记，无未决 Q |
| S1 骨架 | 完成 | `cargo test --workspace` + `pnpm --dir web test` | 89 + 10 全绿；6 端口可注入 |
| S2 数据 | 未收口 | 迁移往返 + `strings` | 22 表/触发器/SQLCipher 已有；回滚测试与证据待补 |
| S3 同步 | 未收口 | 双客户端脚本 | push/pull/冲突测试已有；独立双端脚本待补 |
| S4 横切 | 未收口 | 写入链/denied/审计只追加 | 测试已有；阶段证据待写入报告 |
| S5 主数据 | 未收口 | 状态机 A/B 正反例 | 核心测试已有；报告未登记 |
| S6 合同跟进 | 未收口 | 合同金额/任务迁移 | 核心测试已有；报告未登记 |
| S7 扩展治理 | 未收口 | 12 类型/导入预检/导出掩码 | 核心与 server 测试已有；报告未登记 |
| S8 分析验收 | 未收口 | `verify.py` + 六项 P95 | 指标/性能已测得；报表超标，报告未完成 |

## 可复现命令

```bash
# 依赖
cd web && pnpm install --registry=https://registry.npmmirror.com && cd ..
# 测试
cargo test --workspace
pnpm --dir web test
# 静态审计
python3 scripts/static_check.py --repo .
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
| 报表 P95 超标 | 下阶段做聚合/索引优化，或在报告 §10 写差距与影响 |
| 无图形会话无法打开 Tauri 窗口 | 以 `cargo check` + 命令层代码为证据；窗口手测列入未测清单 |
| 无 PAM 会话时 login keyring 锁定 | 已实现 session collection 降级并实测；生产 PAM 路径列未测 |
