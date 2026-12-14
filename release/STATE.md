# 发行状态（唯一进度源）

> 读法：先看「当前单元」，再看对应 `ROADMAP.md` 单元与 `TASKS.md` 验收；会话结束必须更新本文件。
> 更新时间：2026-12-15（R1 完成、独立 verifier PASS）。

## 当前单元

**R2 · 可复现构建与产物生产**（待开始；由 R1 PASS 后调度）。

- 进入条件：先读本文件 → `EXECUTION-CONTRACT.md` → `ROADMAP.md` R2 → `TASKS.md` R2 → `prompts/units/r2.md`；确认 `queue/CHAIN.next=R2` 一致后开工，并先复跑上一单元门禁 `bash release/scripts/full-gate.sh r1`（确认基线绿）。
- 本次要做：`scripts/release.sh`（或等价）从干净检出产出 web dist、server 二进制（含 `crm-dr`）、pacman 包、源码归档、产物清单与 sha256；记录工具链/构建信息；缺工具（tauri CLI/makepkg 等）须非 0 失败并给出原因；产物晚于 HEAD、不提交产物、不改业务逻辑。
- 出口：干净检出可一条命令重出全部发行产物；失败即非 0；`full-gate.sh r2` 通过；独立 verifier PASS；`evidence/r2/`。
- 下次第一条命令：`bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r2`
- 会话链：**已开启（用户 2026-12-15 授权，R1–R6）**；`queue/CHAIN` = `enabled=1, next=R2, max_units=6`；R1 已于 2026-12-15 完成（`REL.R1` + tag `rel.r1`）；R2 由一次性 schedule `schedule-8116c58f-1f98-41f9-8790-c8e3d07ff5a4`（`target:new`，2026-12-15 05:26:23 +08:00，见 `queue/r2.lock`）启动新会话；每个单元 PASS 后由该会话按 `release/CHAIN.md` 调度下一单元；R6 完成即停链；FAIL 则停链并写 STATE。

## 单元状态

| 单元 | 标题 | 状态 | 证据 | tag |
|---|---|---|---|---|
| R0 | 复核缺口与契约定稿 | **完成（verifier PASS）** | `evidence/r0/` | `rel.r0` |
| R1 | 版本与分发元数据 | **完成（verifier PASS）** | `evidence/r1/` | `rel.r1` |
| R2 | 可复现构建与产物生产 | 待开始 | `evidence/r2/` | — |
| R3 | 部署件与运维文档 | 待开始 | `evidence/r3/` | — |
| R4 | 发行文档与声明 | 待开始 | `evidence/r4/` | — |
| R5 | 验证与安装演练 | 待开始 | `evidence/r5/` | — |
| R6 | 组装与发布 | 待开始 | `evidence/r6/` | `v0.1.0` |

## 已完成

- **R1（2026-12-15）**：版本四处一致断言 `scripts/release/check-versions.sh`（正例 exit 0；隔离副本改 `web/package.json` 反例 exit 1 并指出该文件）；`CHANGELOG.md`、`docs/release/{RELEASE-NOTES.md,KNOWN-LIMITATIONS.md,THIRD-PARTY-NOTICES.md,SBOM.json,README.md}` 索引；`KNOWN-LIMITATIONS.md` 逐条照录报告 §10.2 的 17 条（未测 13/部分 2/不做 1/不交付 1）；`scripts/release/gen-third-party.py` 离线生成（SBOM 860 组件 = Rust 600 + npm 260，UNKNOWN 190；固定 `--timestamp` 重跑逐字节 diff=0）；README 中英文发行段与索引；根 `.gitignore` 增加 `/dist/`；`full-gate.sh r1` PASS（cargo 316 passed/0 failed、web 30、desktop 8、tsc/fmt 0、static ok=true checked=14、verify 硬错误 0、workspace PASS）；独立 fresh verifier PASS（仅 2 条建议，权限已统一 644、CHANGELOG 措辞已微调）；提交 `REL.R1`，tag `rel.r1`。
- **R0（2026-12-15）**：`AUDIT.md` 复核定稿（§1–§5 按实测修正、§7 复核记录含 20 条命令/退出码/计数、§7.5 契约/布局/凭据策略确认、§7.4 偏差与新增风险）；`EXECUTION-CONTRACT.md` §2 仅事实校正；`evidence/r0/SUMMARY.md`；`handoff/r0.md`；`full-gate.sh r0` PASS（cargo 316 passed/0 failed、web 30、desktop 8、tsc/fmt 0、static ok=true checked=14、verify selftest ok、verify report ok hard=[] warnings=[]、workspace PASS）；独立 fresh verifier PASS（只读复核+独立复跑门禁）；提交 `REL.R0`，tag `rel.r0`。
- 工作区交付（2026-12-15）：按 S9 形态建立本工作区（入口、契约、审计、路线图、任务、角色提示词、单元任务包、门禁脚本、证据/交接/队列目录）。
- 既有 S9 状态只读：`s9/STATE.md`、`docs/STATUS.md`、`deliverables/施工与验收报告.md`。报告 §10.2 未测清单（17 条）必须在发行说明中如实保留。

## 基线（R1 完成确认）

- HEAD 为 `REL.R1` 提交（R1 提交后核对）；tag `rel.r1` 指向该提交；tag `s9` → `4f8531e` 未动；`git status --short` 在 R1 提交后应为空。
- 全量门禁（R1 完成，2026-12-15）：workspace 316 passed / Web 30 / desktop 8 / tsc、fmt 0 / static ok=true checked=14 / verify 硬错误 0 / workspace PASS；证据 `release/evidence/r1/SUMMARY.md`。
- 版本四处为 `0.1.0`：根 `Cargo.toml`、`desktop/src-tauri/Cargo.toml`、`desktop/src-tauri/tauri.conf.json`、`web/package.json`；断言 `bash scripts/release/check-versions.sh`。
- 已有产物在 `target/`、`desktop/src-tauri/target/`、`web/dist/`（均 git 忽略）且早于 HEAD；`target/release` 缺 `crm-dr`（debug 有），不可直接当发行物（R2 需重建）。
- 发行元数据入口：`CHANGELOG.md`、`docs/release/*`、`scripts/release/{check-versions.sh,gen-third-party.py}`；`KNOWN-LIMITATIONS.md` 已逐条整理报告 §10.2 的 17 条，是 R4 的直接输入。

## 阻塞 / 待用户决策

- 无当前阻塞。
- R1 无新增阻塞：190 条依赖本地无许可元数据已如实标 `UNKNOWN（本地无 license 元数据）`，非阻塞；完整缓存环境可重跑生成器补齐。
- **R2 前置（R0 新增风险）**：本机 `tauri` CLI 与 `cargo tauri` 均缺失（exit 127/101），`docs/STATUS.md` 的 `tauri build --bundles pacman` 不可直接执行；R2 开工前需安装/提供 CLI 或采用等价可复现构建路径，缺工具须非 0 失败。若 R2 开始时仍缺失即记 blocked。
- R6 的 `git push` 与 GitHub Release 依赖远端凭据；R0 未验证凭据、未推送；无凭据时记为 blocked，不伪造发布结果；最终 `v<version>` tag 必须保留。
- R0 已确认契约默认值（记 DESIGN §5）：版本保持 `0.1.0`；发行布局采用 `design/RELEASE-LAYOUT.md`；`crm-seed`/`crm-perf` 不进生产必需集；`.github/workflows` 可选、默认不新增；布局可在 R1/R2/R3 细化并回写设计文件。

## 会话日志

| 日期 | 单元 | 结果 | 下次第一条命令 |
|---|---|---|---|
| 2026-12-15 | 工作区交付 | 完成（审计初稿、契约、路线图、任务、提示词、脚本） | 读 `release/README.md` → `release/STATE.md` → `release/prompts/units/r0.md` |
| 2026-12-15 | R0 复核缺口与契约定稿 | 完成：worker + 独立 verifier PASS；full-gate r0 PASS（316/30/8）；`REL.R0` + `rel.r0` | `bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r1` |
| 2026-12-15 | R1 版本与分发元数据 | 完成：worker + 独立 verifier PASS；full-gate r1 PASS（316/30/8）；`REL.R1` + `rel.r1`；证据 `evidence/r1/` | `bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r2` |
| 2026-12-15 | 链控制（非单元） | 用户授权开启 R1–R6；`queue/CHAIN enabled=1, next=R1, max_units=6`；R1 调度 `schedule-1d3b206b-384d-4d8d-8595-e42cf26c2a3a`（见 `queue/r1.lock`） | 新会话按 `release/CHAIN.md` 读 STATE/CHAIN 开工，PASS 后调度下一单元 |
| 2026-12-15 | 链控制（非单元） | R1 PASS 后调度 R2；`queue/CHAIN enabled=1, next=R2, max_units=6`；R2 调度 `schedule-8116c58f-1f98-41f9-8790-c8e3d07ff5a4`（见 `queue/r2.lock`） | 新会话按 `release/CHAIN.md` 读 STATE/CHAIN 开工，PASS 后调度下一单元 |

## 开工前检查

- 仓库在工作区外必须干净（`git status` 只应看到本工作区与预期改动）；不要有其他会话在改同一仓库。
- 不读/改 `requirements/`（只读输入）、`specs/`（只读）、`crm-car-design/`（用户私有，禁止读写）。
- 不修改既有 `s9*` tag；不提交二进制、日志、密钥、token、临时库（发行产物放 git 忽略的 `dist/`）。
- 发现契约与现场冲突：先写 `STATE.md` 阻塞项并问用户，不擅自扩范围。
