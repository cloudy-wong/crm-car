# CRM-Car 发行工作区（release/）

> 这是 CRM-Car 的**发行阶段执行工作区**，形态对齐 `s9/`：入口只做路由，进度唯一真源是 `STATE.md`，契约、路线图、任务、角色提示词、门禁与证据各自独立，按需加载。
> 本工作区**不预建发行包**，也不含业务代码；它让下一个 DSH 会话能够核实缺口、按单元补齐并产出完整可交付的发行包。

## 一句话开始

先把本目录放到 `CRM-Car/release/`（仓库根的 `release/`），然后在 `CRM-Car/` 根目录对 DSH 说：

```bash
# 目录形式：把 release/ 复制到 CRM-Car 根
cp -r path/to/release "<CRM-Car>/release"
# 压缩包形式：解压到 CRM-Car 根（tar 内顶层就是 release/）
# tar -xzf crm-car-release-workspace.tar.gz -C "<CRM-Car>"
```

```text
用 release/README.md 工作
```

或者把 `release/ROOT-AGENTS-PATCH.md` 的片段并入根 `AGENTS.md`，然后说 `用 AGENTS.md 工作`（推荐，后续会话自动路由到发行工作区）。

## 交付物边界

- 本工作区负责：发行缺口审计、发行契约、单元路线图、验收清单、角色提示词、门禁脚本、证据/交接模板。
- 执行者负责：按 `ROADMAP.md` 的 R0–R6 单元真实补齐发行层（版本/标签、可复现构建、部署件、文档、校验、安装演练、组装发布）。
- 本工作区不负责：改写业务功能、改 `requirements/` 或 `specs/`、改 S9 历史结论；发行包本身由执行单元产出（放进 git 忽略的 `dist/`）。
- 优先级：**token 消耗 = 产品质量 > 项目效率**（token 消耗与产品质量同等重要，高于项目效率）。按需加载是为了减少无关噪声，不是省掉验证/证据/独立验收的借口。

## 渐进式加载顺序（不要一次读全仓）

1. `release/STATE.md` —— 唯一进度源：当前单元、已完成、证据、下一单元、下次第一条命令、阻塞。
2. `release/EXECUTION-CONTRACT.md` —— 范围、完整发行包定义（DoD）、已验证基线、规则与非目标。
3. `release/ROADMAP.md` 的当前单元 —— 依赖、产出、门禁、tag。
4. `release/TASKS.md` 对应单元 —— 验收清单（含反例）。
5. `release/prompts/units/<unit>.md` —— 任务包（只读清单、可改白名单、门禁、输出格式）。
6. 只读任务包列出的源码/文档；不要预读 `target/`、`node_modules`、完整日志、`s9/evidence/` 全量、`requirements/`/`specs/` 全文。

## 文件地图

| 文件 | 作用 |
|---|---|
| `STATE.md` | 唯一进度源；每次会话结束更新 |
| `EXECUTION-CONTRACT.md` | 发行契约（DoD/范围/规则/基线） |
| `AUDIT.md` | 已核实的缺口与证据（R0 复核后定稿） |
| `ROADMAP.md` | 单元 R0–R6、依赖、里程碑、tag |
| `TASKS.md` | 每单元验收清单（正例+反例） |
| `AGENT-PLAYBOOK.md` | 编排者/worker/verifier 角色与提示词规则 |
| `CONTEXT-POLICY.md` | 按需加载、上下文与 token 纪律（优先级：token 消耗 = 产品质量 > 项目效率） |
| `SESSION-PROTOCOL.md` | 单会话 6 步生命周期、预算、交接、拆分 |
| `CHAIN.md` | 可选顺序会话链（一次性 schedule 新会话） |
| `prompts/orchestrator.md`、`phase-worker.md`、`verifier.md` | 角色提示词模板 |
| `prompts/units/r0.md` … `r6.md` | 各单元任务包 |
| `scripts/full-gate.sh` | 全量门禁：测试/静态/verify，日志落 `evidence/<unit>/` |
| `scripts/workspace-selfcheck.sh` | 工作区自检（必需文件、占位符、路径） |
| `evidence/<unit>/SUMMARY.md` | 单元证据摘要（提交）；`*.log` 不提交 |
| `handoff/TEMPLATE.md` | 会话交接模板 |
| `queue/CHAIN` | 链开关与下一单元（运行时写） |
| `design/RELEASE-LAYOUT.md` | 发行产物布局与部署拓扑（设计参考，可在 R1/R2 细化） |
| `ROOT-AGENTS-PATCH.md` | 可选：并入根 `AGENTS.md` 的入口片段 |

## 一个单元怎么跑

1. 读 `STATE.md` → 本单元契约/路线图/任务/任务包；确认 `queue/CHAIN.next` 与当前单元一致（不一致就停）。
2. 编排者起一个 fresh worker（`prompts/phase-worker.md`）执行当前单元；不把整个工作区丢给 worker，只给任务包列出的文件。
3. 跑 `bash release/scripts/full-gate.sh <unit>`；R5/R6 另跑安装/校验演练（见任务包）。
4. 起一个 fresh verifier（`prompts/verifier.md`）只读 diff 与日志，独立复跑门禁，给 PASS/FAIL + findings。
5. PASS 才提交：`REL.<unit>: <一句话>`；需要时可打 `rel.r<unit>` tag；不得改动既有 `s9*` tag。
6. 更新 `STATE.md`（当前单元/证据/下一单元/下次第一条命令）+ `evidence/<unit>/SUMMARY.md` + `handoff/<unit>.md`；按 `CHAIN.md` 决定是否开下一会话（默认不自动开）。

## 完成标志

`STATE.md` 显示 R0–R6 全部完成、`dist/crm-car-v<version>/` 通过 `SHA256SUMS` 自校验、`v<version>` tag 指向含发行文档的提交、已知未测清单已在发行说明中如实列出。没有这些证据，不得声称发行完成。
