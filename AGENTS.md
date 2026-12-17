# CRM-Car 工作区指令（唯一真源）

> 本文件是这个工作区的施工契约。新会话进入本目录后，按本文执行；只读 `requirements/` 与 `specs/`，写代码与报告。
> 用户只需说一句「用 AGENTS.md 工作」，其余从 §9 的启动清单开始。

> **范围演进（2026-12）**：S0–S8 收口后，项目完成 **S8.1–S8.4 补丁**、**S9（多用户/30 人并发/附件同步/容灾）**、S9.12 整合（tag `s9`）与 `v0.1.0` 发行；2026-12-17 又完成 UI 质量修复与 **Windows/Android 在线客户端**，进入 `0.2.0` 发行（`docs/STATUS.md`、`docs/release/PLATFORM-CLIENTS.md`）。Windows/Android 为在线客户端，无本地离线库/DPAPI；完整离线仍只在 Arch 桌面端。S8 补丁与 S9 的执行记录见 §3.1；S9 的契约、单元与进度以 `s9/EXECUTION-CONTRACT.md`、`s9/STATE.md` 为准。

## 0 你是谁、要干什么

在 `{workspace}`（建议就是本目录）从零实现 **CRM-Car**：本地优先的 B2B CRM，供 5–30 名销售使用。目标四端（ArchLinux 桌面、Web、Windows、Android）共用一套领域模型与同步协议；**0.2.0 交付 ArchLinux 桌面 + 网页端 + 自托管同步服务 + Windows/Android 在线客户端**（在线客户端不含本地离线库，见 `docs/release/PLATFORM-CLIENTS.md`）；完整离线/多 profile 能力仍只在 Arch 桌面端。

交付定义（DoD）：可运行的 monorepo + `deliverables/施工与验收报告.md`，报告能过 `kit/scripts/verify.py`，且 R-001…R-018 逐条有可执行用例与证据。S9 扩展的交付定义（多用户、30 人并发、附件同步、容灾）见 `s9/EXECUTION-CONTRACT.md`。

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
| 阶段名 | S0 立项 / S1 骨架 / S2 数据 / S3 同步 / S4 横切 / S5 主数据 / S6 合同跟进 / S7 扩展治理 / S8 分析验收 / S8.1–S8.4 收尾补丁 / S9 多用户与运行边界 / S9.12 整合与报告（已完成，tag `s9`） |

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

### 3.1 S8 补丁与 S9（2026-12 追加，已执行）

> S0–S8 是原始计划；S8.1–S9 是交付演练中追加的范围，按“一个单元一个可运行增量”执行，原表不回改。证据与 tag 已落库。

| 单元 | 做什么 | 证据/入口 | 状态 |
|---|---|---|---|
| **S8.1** | XLSX 导入/导出（复用预检、5000 行块与视图列） | `deliverables/evidence/s8.1-gate.txt` | 完成（tag `s8.1`） |
| **S8.2** | Clock 注入、密钥来源（0600/0400）、备份调度、真实 Chromium PNG、Tauri 窗口 | `s8.2-gate.txt` | 完成（tag `s8.2`） |
| **S8.3** | 桌面内嵌 axum + SQLCipher、6 步手测、15 分钟 slot、删除冲突、`cargo fmt` | `tauri-manual/S8.3-手测记录.md` | 完成（tag `s8.3`） |
| **S8.4-A/C** | 导出落盘、`DiskFiles` 附件持久化、pacman 包、托盘、首启引导 | `s8.4-gate.txt`、`s8.4-install.txt` | 完成（tag `s8.4`） |
| **S8.4-B** | 本地库 ↔ 远端 server 自动同步（拉取/合并/冲突/墓碑/断网） | `scripts/s8_4_sync.sh`（15 PASS）、`s8_4_sync` | 完成（tag `s8.4b`） |
| **S8.4-D** | 15 分钟 WAL 页级增量备份（base + 后缀段） | `s8.4d-gate.txt`、`s8_4_incremental` | 完成（tag `s8.4d`） |
| **S9.0A/0B/0C** | 身份/权限、附件同步、容灾设计 | `s9/design/{identity,attachments,dr}.md` | 完成（tag `s9.0a/0b/0c`） |
| **S9.A1–A6** | 用户管理 API/UI、身份同步、桌面 profile、权限掩码对齐、归属/转交/离线拒绝 | `s9/evidence/a*/` | 完成（tag `s9.a1…a6`） |
| **S9.B1–B4** | 30 人并发、附件服务端/协议、附件客户端、容灾实现 | `s9/evidence/b*/`、`scripts/s9_dr_drill.sh` | 完成（tag `s9.b1…b4`） |
| **S9.12** | 合并校验、全量门禁、根 `STATUS`/报告 §4/§8/§10/§11、tag `s9` | `s9/scripts/full-gate.sh 12` | **完成（tag `s9`）** |

- S8 补丁沿用原门禁：`cargo test --workspace`、`pnpm --dir web test`、静态审计、`verify.py`；证据仍在 `deliverables/evidence/`。
- S9 的会话粒度、分支/tag（`s9.<unit>`）、失败处理以 `s9/EXECUTION-CONTRACT.md` 与 `s9/CHAIN.md` 为准；`s9/queue/CHAIN` 当前为 `enabled=0,next=S9.12`。
- S9 期间不扩范围：不做 30 人以上、Windows/Android、异地容灾自动切换；2026-12-17 平台客户端阶段由用户授权新增 Windows/Android 在线客户端（见「范围演进」与 `docs/STATUS.md`）。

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

S9 期间根报告与根 `STATUS.md` 冻结；S9.12 统一回填根 `docs/STATUS.md` 与报告 §4/§8/§10/§11，S9 过程证据只放 `s9/evidence/`，不重复写报告。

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
s9/             S9 编排/设计/证据：STATE.md（S9 唯一进度源）、EXECUTION-CONTRACT.md、ROADMAP.md、CHAIN.md、design/、evidence/
deliverables/evidence/  各阶段门禁日志、手测记录、截图（文本证据可提交）
```

- 不新建无关顶层目录；不把二进制、临时库、日志提交进仓库。
- `crm-car-design/` 是用户私有参考目录：**除用户明确授权外，任何会话不得读取、引用、复制或提交**。本工作区已在 `.git/info/exclude` 排除该目录，禁止改成纳入版本控制。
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
5. S8 之后按 §3.1 完成 S8.1–S8.4 与 S9；S9 冷启动读 `s9/STATE.md` 的「当前单元」，不要从根 `docs/STATUS.md` 续跑（该文件在 S9.12 前冻结）。

## 10 分片执行与会话交接（一个会话做不到全部）

本项目按阶段拆成 7–8 个会话；**一个会话只做一个阶段**（S5+S6 可合并，S8 可拆两次）。不要试图一个会话从 S0 跑到 S8：上下文会耗尽，报告会攒到最后，质量必然掉。S8.1–S9 继续按“一个单元一个 fresh 会话”执行，S9 的单元清单见 `s9/ROADMAP.md`。

### 10.1 会话开始（冷启动，不依赖上一次对话）

1. 读 `AGENTS.md` → `docs/STATUS.md`（S9 单元改读 `s9/STATE.md`）→ `specs/施工手册.md` 的对应章节。
2. 先跑上一阶段的门禁命令，确认是绿的；不绿先修，不带着红门禁开工。
3. 从 `STATUS.md`（S9 为 `s9/STATE.md`）的「当前阶段」继续；若文档与代码不一致，以代码与测试为准并更新对应状态文件。

### 10.2 会话结束（必须全部做完）

1. 跑完本阶段门禁命令，把命令与结果写进 `docs/STATUS.md`（通过/失败/未测）。
2. 更新 `docs/STATUS.md`：当前阶段、出口结果、下一步、阻塞、下次第一条命令。
3. 更新 `deliverables/施工与验收报告.md` 对应节（增量填，不攒最后）。
4. `git add -A && git commit -m "S<n>: <一句话>"`，打 tag `s<n>`（S9 用 `s9.<unit>`；仓库没 git 就先 `git init`）。
5. 若本阶段有不可测项，在报告「未测清单」写原因与影响，不在对话里口头交代。

### 10.3 禁止

- 一个会话跨两个以上阶段；未提交/未更新 STATUS 就结束；同一仓库并行两个会话（要并行用 `git worktree` + 分支，合并由主代理做）。
- 用"下次再说"结束一个阶段：要么过门禁，要么把失败与原因写进 STATUS 再停。

### 10.4 会话计划（参考，按实际调整）

| 会话 | 范围 | 出口 |
|---|---|---|
| A | S0 + S1 | R-MATRIX 18/18；`cargo test` + `pnpm test` 绿；报告骨架已建 |
| B | S2 | 22 表迁移可逆；`strings` 无明文；SQLCipher 证据 |
| C | S3 | 双客户端脚本互通；重复 push 幂等；冲突可裁决 |
| D | S4 | 写入链/权限/审计/登录门禁全过 |
| E | S5 + S6 | 状态机 A/B/C/D 正反例全绿；BR-01/02/05/06 全过 |
| F | S7 | 12 类型字段、导入预检、导出掩码、批量边界全过 |
| G | S8 + 报告 | 12 指标 + 10 图表；双端同步/加密/P95；`verify.py` 硬错误 0 |
| H | S8.1–S8.4 | 收尾补丁：XLSX、运行验证、桌面离线、自动同步、页级增量（详见 §3.1） |
| I | S9 各单元 | `s9/ROADMAP.md` 的 0A–0C、A1–A6、B1–B4；每单元独立会话 |
| J | S9.12 | 整合、根 STATUS/报告、tag `s9`；**已完成** |

### 10.5 会话提示词模板

通用模板在 `kit/templates/session-start.md` 与 `session-end.md`；需要现成提示词时直接跑 `python3 kit/scripts/stage_prompt.py --next`（或 `--all` / `--stage S4`），它按 git tag 判断已收口阶段并打印开始/结束两段。

最简开场：

```text
用 AGENTS.md 工作。当前阶段 S<n>（<名称>）。
入口：先复跑 <门禁命令>，绿了再开工。
本会话只做：<1>、<2>、<3>；不做 <下一阶段/悬挂项>。
出口：<门禁清单>；证据落 deliverables/evidence/s<n>-gate.txt；报告 §<k> 完成。
交接：更新 STATUS + 报告 + git tag s<n>，然后停。
```

最简收口：

```text
收口 S<n>，不进 S<n+1>：门禁结果写 STATUS → 报告 §<k> → STATUS 留"下次第一条命令" → git commit + tag s<n> → 证据落盘 → 停。
```

### 10.6 报告骨架

S0 结束前就要建 `deliverables/施工与验收报告.md`（用 `kit/templates/report-template.md`），之后每阶段填一节。空报告是交付风险信号。

### 10.7 编排模式（用户离开时：一个会话跑完剩余阶段）

适用：用户要求"尽量不动手"、质量优先、允许高 token。做法是把主会话当**编排器**，每阶段起一个**新子代理**（fresh context）干活。

- 角色：主会话只做编排与验收，**不亲自写业务代码**；子代理只按阶段提示词执行。
- 每阶段流程：`stage_prompt.py --stage S<n>` 生成提示词 → 起新子代理 → 等完成 → 主代理**亲自**跑门禁命令、看证据 → 合格：更新 STATUS/报告、git commit、tag `s<n>` → 下一阶段；不合格：退回子代理一次，两次失败停并报告。
- 硬规则：主代理不得口头采信子代理的"完成"；不得跳过门禁；不得把多个阶段塞给同一个子代理；子代理不得改 `requirements/`；每阶段必须 commit + tag。
- 停止条件：S8 收口（原范围）；S9 已收口（`s9/STATE.md`，S9.12 完成）；门禁连续两次失败；需要用户决策（范围/口径/数据）；用户喊停。
- 即使在同一会话里连续跑，每阶段结束也要写 STATUS 的「下次第一条命令」，保证随时可退化为单阶段会话。

最简编排开场：

```text
用 AGENTS.md 工作，进入编排模式（§10.7），从 S<n> 跑到 S8 收口，尽量不打扰我。
你只做编排与验收；每阶段用 stage_prompt.py 生成提示词交给新子代理；你亲自跑门禁、看证据，合格才 commit+tag。
门禁连续失败两次、或需要我决策时，才停下问我。
```
