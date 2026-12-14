# 发行状态（唯一进度源）

> 读法：先看「当前单元」，再看对应 `ROADMAP.md` 单元与 `TASKS.md` 验收；会话结束必须更新本文件。
> 更新时间：2026-12-15（R0 完成、独立 verifier PASS）。

## 当前单元

**R1 · 版本与分发元数据**（待开始）。

- 进入条件：先读本文件 → `EXECUTION-CONTRACT.md` → `ROADMAP.md` R1 → `TASKS.md` R1 → `prompts/units/r1.md`；确认 `queue/CHAIN.next=R1` 一致后开工，并先复跑上一单元门禁 `bash release/scripts/full-gate.sh r0`（确认基线绿）。
- 本次要做：版本四处一致性断言（含反例脚本）、根 `CHANGELOG.md`、`docs/release/RELEASE-NOTES.md` 骨架与 `KNOWN-LIMITATIONS.md`（逐条保留报告 §10.2 的 17 条未测项）、`THIRD-PARTY-NOTICES.md` 与 `SBOM.json` 生成方式、README 发行段/索引、根 `.gitignore` 加 `/dist/`。
- 出口：版本断言（正例+反例）可复现；文档/声明/许可入口就绪；`full-gate.sh r1` 通过；独立 verifier PASS；`evidence/r1/`；不改业务逻辑。
- 下次第一条命令：`bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r1`
- 会话链：**已开启（用户 2026-12-15 授权，R1–R6）**；`queue/CHAIN` = `enabled=1, next=R1, max_units=6`；R1 由一次性 schedule `schedule-1d3b206b-384d-4d8d-8595-e42cf26c2a3a`（`target:new`，2026-12-15 04:52:19 +08:00）启动新会话；每个单元 PASS 后由该会话按 `release/CHAIN.md` 调度下一单元；R6 完成即停链；FAIL 则停链并写 STATE。

## 单元状态

| 单元 | 标题 | 状态 | 证据 | tag |
|---|---|---|---|---|
| R0 | 复核缺口与契约定稿 | **完成（verifier PASS）** | `evidence/r0/` | `rel.r0` |
| R1 | 版本与分发元数据 | 待开始 | `evidence/r1/` | — |
| R2 | 可复现构建与产物生产 | 待开始 | `evidence/r2/` | — |
| R3 | 部署件与运维文档 | 待开始 | `evidence/r3/` | — |
| R4 | 发行文档与声明 | 待开始 | `evidence/r4/` | — |
| R5 | 验证与安装演练 | 待开始 | `evidence/r5/` | — |
| R6 | 组装与发布 | 待开始 | `evidence/r6/` | `v0.1.0` |

## 已完成

- **R0（2026-12-15）**：`AUDIT.md` 复核定稿（§1–§5 按实测修正、§7 复核记录含 20 条命令/退出码/计数、§7.5 契约/布局/凭据策略确认、§7.4 偏差与新增风险）；`EXECUTION-CONTRACT.md` §2 仅事实校正；`evidence/r0/SUMMARY.md`；`handoff/r0.md`；`full-gate.sh r0` PASS（cargo 316 passed/0 failed、web 30、desktop 8、tsc/fmt 0、static ok=true checked=14、verify selftest ok、verify report ok hard=[] warnings=[]、workspace PASS）；独立 fresh verifier PASS（只读复核+独立复跑门禁）；提交 `REL.R0`，tag `rel.r0`。
- 工作区交付（2026-12-15）：按 S9 形态建立本工作区（入口、契约、审计、路线图、任务、角色提示词、单元任务包、门禁脚本、证据/交接/队列目录）。
- 既有 S9 状态只读：`s9/STATE.md`、`docs/STATUS.md`、`deliverables/施工与验收报告.md`。报告 §10.2 未测清单（17 条）必须在发行说明中如实保留。

## 基线（R0 已复跑确认）

- HEAD `cb61d30`（R0 提交前）；tag `s9` → `4f8531e`；`git describe --tags` = `s9-1-gcb61d30`；`git status --short` 仅 `?? release/`（R0 提交前；`release/` 工作区提交后应干净）。
- 全量门禁（R0 复跑，2026-12-15）：workspace 316 passed / Web 30 / desktop 8 / tsc、fmt 0 / static ok=true checked=14 / verify 硬错误 0；证据 `release/evidence/r0/SUMMARY.md`。
- 版本四处为 `0.1.0`：根 `Cargo.toml`、`desktop/src-tauri/Cargo.toml`、`desktop/src-tauri/tauri.conf.json`、`web/package.json`（R0 断言通过）。
- 已有产物在 `target/`、`desktop/src-tauri/target/`、`web/dist/`（均 git 忽略）且早于 HEAD；`target/release` 缺 `crm-dr`（debug 有），不可直接当发行物。
- 报告 §10.2 未测清单共 17 条，是 R4 `KNOWN-LIMITATIONS` 的直接输入。

## 阻塞 / 待用户决策

- 无当前阻塞。
- **R2 前置（R0 新增风险）**：本机 `tauri` CLI 与 `cargo tauri` 均缺失（exit 127/101），`docs/STATUS.md` 的 `tauri build --bundles pacman` 不可直接执行；R2 开工前需安装/提供 CLI 或采用等价可复现构建路径，缺工具须非 0 失败。若 R2 开始时仍缺失即记 blocked。
- R6 的 `git push` 与 GitHub Release 依赖远端凭据；R0 未验证凭据、未推送；无凭据时记为 blocked，不伪造发布结果；最终 `v<version>` tag 必须保留。
- R0 已确认契约默认值（记 DESIGN §5）：版本保持 `0.1.0`；发行布局采用 `design/RELEASE-LAYOUT.md`；`crm-seed`/`crm-perf` 不进生产必需集；`.github/workflows` 可选、默认不新增；布局可在 R1/R2/R3 细化并回写设计文件。

## 会话日志

| 日期 | 单元 | 结果 | 下次第一条命令 |
|---|---|---|---|
| 2026-12-15 | 工作区交付 | 完成（审计初稿、契约、路线图、任务、提示词、脚本） | 读 `release/README.md` → `release/STATE.md` → `release/prompts/units/r0.md` |
| 2026-12-15 | R0 复核缺口与契约定稿 | 完成：worker + 独立 verifier PASS；full-gate r0 PASS（316/30/8）；`REL.R0` + `rel.r0` | `bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r1` |
| 2026-12-15 | 链控制（非单元） | 用户授权开启 R1–R6；`queue/CHAIN enabled=1, next=R1, max_units=6`；R1 调度 `schedule-1d3b206b-384d-4d8d-8595-e42cf26c2a3a`（见 `queue/r1.lock`） | 新会话按 `release/CHAIN.md` 读 STATE/CHAIN 开工，PASS 后调度下一单元 |

## 开工前检查

- 仓库在工作区外必须干净（`git status` 只应看到本工作区与预期改动）；不要有其他会话在改同一仓库。
- 不读/改 `requirements/`（只读输入）、`specs/`（只读）、`crm-car-design/`（用户私有，禁止读写）。
- 不修改既有 `s9*` tag；不提交二进制、日志、密钥、token、临时库（发行产物放 git 忽略的 `dist/`）。
- 发现契约与现场冲突：先写 `STATE.md` 阻塞项并问用户，不擅自扩范围。
