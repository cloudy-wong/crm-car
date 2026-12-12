# CRM-Car 工作区指令（唯一真源）

> 本文件是这个工作区的施工契约。新会话进入本目录后，按本文执行；只读 `requirements/` 与 `specs/`，写代码与报告。
> 用户只需说一句「用 AGENTS.md 工作」，其余从 §9 的启动清单开始。

## 0 你是谁、要干什么

在 `{workspace}`（建议就是本目录）从零实现 **CRM-Car**：本地优先的 B2B CRM，供 5–30 名销售使用。目标四端（ArchLinux 桌面、Web、Windows、Android）共用一套领域模型与同步协议；**本期只交付 ArchLinux 桌面 + 网页端 + 自托管同步服务**，Windows/Android 只留模型位与协议位。

交付定义（DoD）：可运行的 monorepo + `deliverables/施工与验收报告.md`，报告能过 `kit/scripts/verify.py`，且 R-001…R-018 逐条有可执行用例与证据。

## 1 硬约束（违反即返工，不接受"下轮补"）

1. **质量 > token 投入 > 进度**：允许慢、允许分包并行；禁止省测试、省证据、用桩代码充完成。
2. **一次只推进一个阶段**：阶段内**先写验收用例、再写实现**；用例全绿 + 静态检查 + 报告增量，才进下一阶段。
3. **写入只走统一链路**：`M7 鉴权 → M10 审计 → M11 缓存失效`（同事务，审计失败即回滚）；跨模块只经 id 外键 + 端口接口，**禁跨表 UPDATE**。
4. **只追加**：`E04` 阶段历史、`E18` 保存视图、`E19` 审计、`E22` 合并日志、`change_log` 不带 `row_version/deleted_at`，禁 `UPDATE/DELETE`（用触发器 + 测试证明失败）。
5. **K1/K3**：业务表禁绝对路径；附件只存 `content_hash` + `storage_key` + `storage_kind`；主键客户端 `ULID`、禁自增；删除写墓碑。
6. **权限在服务端裁剪**：金额、税号、手机、内部备注按需掩码；Web 只缓存已裁剪只读副本；不可见字段的更新静默忽略并记 `audit(result=denied)`。
7. **同步不静默丢数据**：冲突必须进 `conflict` 表并由 UI 裁决；`last_sync_at / pending / conflict` 可见。
8. **加密**：库 `SQLCipher` `AES-256` 页级；附件 `AES-256-GCM`；Arch 用 `libsecret`、Web 用 `Argon2id` 派生 + `WebCrypto` 仅内存；恢复码换机；密钥不落盘。
9. **报告只写实测**：命令、输出摘要、文件路径；失败写失败，未测写「未测」并给原因；**禁「保证能/保证不」类空泛承诺**。
10. **每个 R 的每条验收条目都要有用例**（X-brief 里 1) 2) 3)… 各一条），happy path 不算完成，必须有反例。
11. **验收矩阵必填**：`R-001…R-018` 每行都有；结果列只能是 `PASS` 或 `未测（原因）`。
12. **不改 `requirements/`**：它是只读输入；冲突写进报告并在 `docs/STATUS.md` 记录裁定。

## 2 已裁定（不要再问，按此执行）

| 项 | 裁定 |
|---|---|
| 技术栈 | **A2**：Tauri 2 + Rust 领域核 + React/TS；monorepo = `core/ desktop/ web/ server/ migrations/` |
| 同步 | **自托管** `server/`（axum + SQLite）：`change_log` 增量（`since`/`seq`）、`row_version` 乐观锁、字段级不相交自动合并、冲突表 + 裁决 UI（BR-07）、`change_id` 幂等、设备注册、离线队列 |
| Web 写路径 | Web 所有写请求进 `server/`，server 执行**同一套** M7→M10→M11 与业务规则；`actor_id` 取 token，不接受客户端自报 |
| 认证与会话 | `POST /auth/login`；Argon2id(m=64MB,t=3,p=4)；长度 ≥12；5 次失败锁 15 min；首登/重置强制改密；access 15 min + refresh 7 d 可撤销；token 绑定 `user_id` 与 `device_id` |
| 加密 | 见约束 8；DPAPI 只留给未实现的 Windows 端 |
| Q1/Q5 | 由 `requirements/端与同步补充.md` 覆盖：自托管同步 + 桌面全离线、Web 在线为主 |
| Q2/Q3/Q4/Q6/Q7/Q8 | 取需求原件 B.5 默认：乐观锁 + 字段级合并；字段级权限；按 name+domain+phone+tax_no 去重；按赢单时间、金额不含税；项目维度用自定义字段；Android 按外勤录入预留 |
| E18 编号冲突 | 以 B.1 为准（E18 = saved_view）；原件 §7「E18 审计日志」是笔误，**M-11 用 E19 的 status 变更 + 窗口首日 00:00 快照实现，不新增表** |
| 只追加表 | `E04/E18/E19/E22/change_log` 豁免公共列；E18 允许改 filter/sort/columns 并记审计 |
| 性能口径 | 列表 ≤1.5s@1 万客户；搜索 ≤500ms@10 万 account+20 万 contact；保存 ≤300ms；导入 ≤10min@5 万行；报表 ≤2s@10 万/30 万；启动 ≤5s（均 P95） |
| 报告篇幅 | 1.2–4 万「字符」（`len()` 计，中英同计） |
| 阶段名 | S0 立项 / S1 骨架 / S2 数据 / S3 同步 / S4 横切 / S5 主数据 / S6 合同跟进 / S7 扩展治理 / S8 分析验收 |

## 3 开工顺序（每阶段一个可运行增量）

| 阶段 | 做什么 | 产出 | 门禁 |
|---|---|---|---|
| **S0** | 读 `requirements/` 三份 + `specs/施工手册.md`；建 R→用例登记表；非目标排除；Q 取值记录 | `docs/STATUS.md`、`docs/R-MATRIX.md` | 18 条 R 各有 ≥1 条用例（按条数计） |
| **S1** | monorepo、6 端口（仓储/通知/时钟/文件/身份/汇率）、ULID/时间/金额基础类型、错误码、日志、迁移框架、CI | `core/ desktop/ web/ server/` 骨架 | `cargo test` + `pnpm test` 全绿；端口可注入 mock |
| **S2** | 22 表 DDL、公共列、条件唯一 `WHERE deleted_at IS NULL`、`change_log`、SQLCipher、迁移/回滚 | `migrations/` | 迁移可逆；库文件无明文；`strings` 证据 |
| **S3** | server：设备注册、`push/pull`、游标、冲突、字段裁剪、认证会话 | `server/` 端点 | 双客户端脚本互通；重复 push 幂等；冲突可裁决 |
| **S4** | 统一写入链、RBAC/scope、掩码、审计触发器、登录/会话 | `core/` `server/` | 无权限写入 denied + 审计；审计表 UPDATE/DELETE 失败 |
| **S5** | 客户/商机：层级 ≤5 禁环、状态机 A/B、BR-01/02/05/06、阶段历史 | `core/domain/` | 每个守卫正反例全过 |
| **S6** | 合同/活动/任务：状态机 C/D、明细行合计差 >0.01 阻断、BR-03/04/05 | `core/domain/` | 合同金额校验、任务迁移全例通过 |
| **S7** | 自定义字段（12 型）、视图、搜索、附件 blob、导入导出、批量 | `core/` `web/` `server/` | 12 类型可建可用；导入预检不写库；导出掩码在服务层 |
| **S8** | 12 指标 + 10 图表、双端同步、加密、性能、备份恢复；写报告 | `deliverables/施工与验收报告.md` | R 全绿；P95 达标或写差距；`verify.py` 无硬错误 |

阶段命名与 P* 十步的对应见 `specs/施工手册.md` §13.7。

## 4 数据与规则速查

- **22 实体**：E01 account、E02 contact、E03 opportunity、E04 stage_history、E05 contract、E06 contract_line、E07 product、E08 activity、E09 task、E10 tag、E11 tag_link、E12 user、E13 team、E14 role、E15 attachment、E16 custom_field_def、E17 custom_field_value、E18 saved_view、E19 audit_log、E20 import_batch、E21 import_row_error、E22 merge_log。
- **公共列**：`id ULID`、`created_at/updated_at`、`created_by/updated_by`、`row_version`、`origin_device_id`、`deleted_at`（只追加表除外，见约束 4）。
- **5 状态机**：A 客户（lead/active/customer/dormant/churned/merged）、B 商机（S0–S3/W/L）、C 合同（draft→pending_approval→effective→performing→completed/terminated）、D 任务（open/done/cancelled/expired）、E 导入批次（pending→running→committed/failed→rolled_back）。
- **16 条 BR**：见 `specs/施工手册.md` §8（每条都有必测断言）。
- **12 指标**：M-01…M-12，公式与边界见原件 §7；M-11 按裁定用 E19 实现。
- 字段级可见性、角色×模块矩阵、导入导出、附件、i18n 全部以 `requirements/需求想法细节.txt` 为准。

## 5 验收与报告

报告路径：`deliverables/施工与验收报告.md`，11 节：

`需求登记与范围` / `技术选型与工程结构` / `数据模型与迁移` / `同步与冲突` / `权限、写入链与审计` / `状态机与业务规则` / `导入导出与批量` / `本地存储与加密` / `分析与指标` / `验收证据` / `风险边界与回滚`

验收矩阵格式（必须）：

```markdown
| 需求 | 用例 ID | 结果 | 证据（命令 / 输出摘要 / 路径） |
|---|---|---|---|
| R-001 | test_r001_... | PASS | ... |
```

收口命令（每阶段结束都跑一次，最后一次必须过）：

```bash
python3 kit/scripts/verify.py --selftest
python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .
```

`--selftest` 先确认脚本本身可用；正式检查里**硬错误为 0**才算交付，警告在报告「未测清单」里解释。报告模板见 `kit/templates/report-template.md`。

## 6 目录与边界

```text
requirements/   只读：需求原件、X-brief、端与同步补充
specs/          只读：施工手册（协议/加密/BR/指标/坑/补遗）
kit/            验收套件（verify.py、报告模板）
decisions/      决策与来源（DECISIONS.md、SOURCES.md）
docs/           你的施工过程：STATUS.md（阶段状态）、R-MATRIX.md（R→用例）
core/ desktop/ web/ server/ migrations/   你要建的代码
deliverables/   报告与导出物
scripts/        dev.sh / seed.sh / perf.sh（S1 起建立）
```

- 不新建无关顶层目录；不把二进制、临时库、日志提交进仓库。
- 报告与 `docs/STATUS.md` 每阶段增量更新，禁止最后补。
- 中断后从 `docs/STATUS.md` 的「当前阶段」续跑。

## 7 执行纪律

1. 读完 §9 再动手；动工前把 R→用例登记表写出来给用户看一眼（S0 出口）。
2. 复杂模块可拆给子代理并行实现，**验收与合并由主代理亲自做**；子代理不得直接改 `requirements/`。
3. 每阶段结束：跑测试、跑 `verify.py`、更新报告与 `STATUS.md`、留一条可复现命令。
4. 遇到规格冲突：以 `requirements/` 为准，按 §2 裁定记录，写进报告「需求登记与范围」。
5. 拿不准的默认值：用 §2 的裁定；仍阻塞的，向用户确认一次再继续，不擅自扩范围。

## 8 常见坑（详见 `specs/施工手册.md` §11）

Tauri 的 DB 连接放 Rust 侧单例；SQLCipher 先 `PRAGMA key` 再设 journal；金额用定点/整数；软删与条件唯一要测；审计同事务；Web 不缓存未裁剪字段、CSP 禁内联；时钟走 Clock 端口；游标 `seq > since` 严格递增；文案外置资源文件；备份用 `VACUUM INTO` 并演练恢复。

## 9 启动清单（现在做）

1. 读 `requirements/` 三份与 `specs/施工手册.md`（尤其 §13 补遗）。
2. 建 `docs/STATUS.md`（当前阶段 S0）与 `docs/R-MATRIX.md`（18 行）。
3. 输出 S0 结论：R→用例登记表、非目标、Q 取值、冲突裁定。
4. 进入 S1；之后按 §3 逐阶段推进，直到 S8 收口。
