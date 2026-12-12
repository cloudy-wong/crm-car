# STATUS · CRM-Car 施工状态

> 唯一进度源：本文件「当前阶段」+ `docs/R-MATRIX.md`。中断后从「当前阶段」续跑。
> 本次交接点：**S2 出口**。S0、S1、S2 的门禁已复跑；S3 起不进入。代码有提前落地的部分，但未逐阶段验收。

## 元信息

| 项 | 值 |
|---|---|
| 工作区 | `/mnt/persistent/DSH NEXT/CRM-Car` |
| 交接时间 | 2026-12-13（Asia/Shanghai） |
| 执行者 | DSH 会话 `lead` |
| 需求基线 | `requirements/需求想法细节.txt` sha256 `758112c349ad4cfc50891887949e9f590c67efbf817f675879c7d86ee5f28d11`（637 行 / 33496 字符） |
| 技术栈 | A2：Tauri 2 + Rust 领域核 + React/TS；Cargo workspace + pnpm |
| 交接 tag | `s2`（S2 收口；`s0-s1` 保留可回退） |

## 当前阶段

**S2 出口（交接暂停）**。S0、S1、S2 的门禁已复跑；S3 起不进入。

已完成并留有证据：

- S0：`docs/R-MATRIX.md` 登记 18 条 R / 80 条验收用例；非目标 N1–N6、Q1–Q8、冲突裁定 C1–C7 已记录。
- S1：monorepo（`core/`、`server/`、`web/`、`desktop/`、`migrations/`、`scripts/`）；6 端口；ULID/金额/时间基础类型；错误码；迁移框架；CI 可复现命令。
- S2：22 张业务表 + 13 张支撑表、19 个条件唯一索引、11 个只追加/单值列触发器；`change_log` 只追加并把实体版本/墓碑列命名为 `entity_row_version`/`entity_deleted_at`；迁移 up→down→up 可逆（含跨外键数据回滚）；SQLCipher 4.5.7 community + openssl，库文件无 SQLite 明文头；`strings`/`grep` 对 3 个 ASCII 探针、1 个中文探针与测试密钥 hex 均 0 命中。

S2 收口时发现并修复的两处问题：

1. `PRAGMA foreign_keys = OFF` 在事务内是 no-op，原回滚顺序先 DROP `attachment`、后 DROP `contract`，带数据回滚会报 `FOREIGN KEY constraint failed`。修复：`migrate_down_all` 在事务外关闭外键、结束后恢复；`0001_init.down.sql` 调整 DROP 顺序。
2. `change_log` 原列名 `row_version/deleted_at` 与 K3/施工手册 §13.6「只追加表不带这两列」冲突。修复：改名为 `entity_row_version/entity_deleted_at`（语义是实体变更后的版本/墓碑时间），同步读写 SQL；UPDATE/DELETE 仍由触发器拒绝。

代码层面已提前落地但**未按 S3–S8 门禁收口**的部分：

- server：认证会话、设备、push/pull、冲突表、字段裁剪（S3/S4 主体）。
- 客户/商机/合同/任务状态机与 BR-01/02/05/06、去重合并、批量、导入导出、M-11（S5–S8 主体）。
- Web：登录/客户/商机/冲突/指标页面与 10 个前端测试。
- 桌面：Tauri 2 壳 + 7 个命令，`cargo check` 通过。

## 本次交接复跑结果（2026-12-13）

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace` | **92 passed / 0 failed / 30 个测试套件**（S2 新增 `core/tests/s2_migration.rs` 3 条） |
| Web 测试 | `pnpm --dir web test` | **10 passed / 0 failed / 3 个测试文件** |
| 静态审计 | `python3 scripts/static_check.py --repo .` | `ok=true`，`checked=14`，`failures=[]` |
| S2 迁移用例 | `cargo test -p crm-core --test s2_migration` | 3 passed（迁移往返 / 条件唯一与只追加边界 / SQLCipher） |
| S2 门禁证据 | `bash scripts/s2_evidence.sh` | 18/18 断言 PASS；up 35 表/11 触发器、down 0/0、reup 35 表且旧数据 0；`cipher_version=4.5.7 community`；`strings` 明文 0 命中；输出落盘 `deliverables/evidence/s2-gate.txt` |
| 报告自检 | `python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .` | 报告 20954 字符、11 章、18 条 R 矩阵齐全；**硬错误 1 项**：`必含：导出裁剪与 BOM`，属 S7 §7 尚未收口，非 S2 出口项；警告 1 项：`存在可执行测试`（启发式计数） |
| 脚本自检 | `python3 kit/scripts/verify.py --selftest` | `ok=true`（good accepted / bad rejected） |
| 桌面壳 | `cd desktop/src-tauri && cargo check` | 通过（沿用 S1 交接结果，本会话未改桌面代码） |
| libsecret 实测 | `bash scripts/secret_service_test.sh` | `{"ok":true,"provider":"libsecret/Secret Service","stored_and_loaded":true}`（沿用 S1 交接结果） |
| 性能（10 万客户 / 20 万联系人 / 30 万商机 / 20 万活动） | `bash scripts/perf.sh` | 列表 144.9ms、搜索 127.8ms、保存 237.3ms、导入 5 万 31.7s、启动 171.4ms 达标；**报表 6369ms 未达 2s**（沿用 S1 交接结果，不在本会话范围） |

## S2 出口核对

| 出口项 | 结果 | 证据 |
|---|---|---|
| 迁移可逆 | 通过 | `cargo test -p crm-core --test s2_migration`；`deliverables/evidence/s2-gate.txt` 的 up/down/reup 段 |
| `strings` 无明文 | 通过 | 3 个 ASCII 探针 `strings` 0 命中；中文探针与测试密钥 hex `grep -a` 0 命中 |
| SQLCipher 证据 | 通过 | `PRAGMA cipher_version=4.5.7 community`、`cipher_provider=openssl`；文件头非 `SQLite format 3`；错误密钥打不开 |
| 报告 §3 完成 | 完成 | `deliverables/施工与验收报告.md` §3（3.1–3.7）已填 22 表、公共列、条件唯一、`change_log`、回滚、SQLCipher/`strings` |
| STATUS 更新 | 完成 | 本文件 |
| git tag s2 | 本次提交后打 | `git tag s2` |

## 未完成项（交接清单）

1. **报告 §4–§11 未完成**：S3–S8 逐阶段补；当前 §1/§2 沿用 S1，§3 已收口，§4–§11 为阶段占位说明。
2. **验收矩阵只同步了 S2 项**：R-013、R-014 为 `PASS`；其余 16 条保持 `未测（对应阶段收口）`，不提前宣称通过。
3. **verify.py 仍余 1 项硬错误**：`必含：导出裁剪与 BOM`（BR-13/UTF-8 BOM 属 S7 §7），S7 收口时补证据后应清零。
4. **报表性能差距**：`scripts/perf.sh` 实测 6369ms > 2000ms（10 万客户 / 30 万商机 / 5 年口径），需在 S8 优化 SQL/聚合或写明差距与影响；本会话按用户口径不处理。
5. **桌面窗口未手测**：本机无图形会话，只做了 `cargo check`；托盘、文件对话框、窗口交互需在 Arch 桌面手测；本会话按用户口径不处理。
6. **Secret Service 的 login collection**：无 PAM 登录时 login collection 锁定，`LibSecretProvider` 降级到 gnome-keyring 的 session collection；生产环境 PAM 解锁路径未实测。
7. **rustfmt 未安装**：`cargo fmt --check` 因 toolchain 缺 `rustfmt` 组件无法运行；如需纳入 CI，先 `rustup component add rustfmt` 再跑。S2 门禁不依赖格式化。

## 下一步第一条命令

```bash
python3 kit/scripts/verify.py --selftest && cargo test --workspace && pnpm --dir web test && python3 scripts/static_check.py --repo .
```

确认基线仍全绿后，按 `AGENTS.md` §3 进入 **S3 同步服务**（设备注册、push/pull、游标、冲突、字段裁剪、鉴权；出口=双客户端脚本互通 + 重复 push 幂等 + 冲突可裁决），不要跳阶段。

## 阶段记录

| 阶段 | 状态 | 门禁命令 | 结果摘要 |
|---|---|---|---|
| S0 立项 | 完成 | 人工核对 R-MATRIX 18/18 | 80 用例登记，无未决 Q |
| S1 骨架 | 完成 | `cargo test --workspace` + `pnpm --dir web test` | 89 + 10 全绿；6 端口可注入 |
| S2 数据 | 完成 | `cargo test -p crm-core --test s2_migration` + `bash scripts/s2_evidence.sh` | 92 全量测试绿；22 表/11 触发器；up→down→up 可逆；SQLCipher 4.5.7；`strings` 明文 0；证据落盘 |
| S3 同步 | 未收口 | 双客户端脚本 | push/pull/冲突测试已有；独立双端脚本待补 |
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
# S2 门禁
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
| 报告 §4–§11 尚未完成 | 按 S3–S8 每阶段只填本节，避免最后攒报告 |
