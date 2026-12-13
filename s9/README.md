# S9 执行工作区（多用户与运行边界）

> 基线：tag `s8.4d`（提交 `c4a69d9`，195 passed，工作区干净）。
> 本目录是 **S9 的编排与交付工作区**，不是代码目录；`core/ server/ desktop/ web/` 仍按阶段分支修改。
> 目标：用多智能体 + 分阶段会话执行两条工作线：
> - **S9-A 多用户**：管理员开号/用户管理 UI、身份同步、桌面 profile、按登录用户 actor/token、本地权限对齐、归属/转交同步、离线拒绝 UX。
> - **S9-B 运行边界**：30 人并发（SQLite 调优+压测）、附件二进制同步、异地容灾（RPO 15min / RTO 2h）。

**重要**：`s9/` 本身**不是**上下文隔离机制，只是外部记忆与提示词库。真正隔离靠 [SESSION-PROTOCOL.md](SESSION-PROTOCOL.md)：一个子阶段一个新顶层会话 + 会话内 fresh 子代理 + 硬预算；工作区只负责让新会话快速恢复。

## 结论：可以结合多智能体

**可以，但不建议“多个 agent 同时改代码”。** 推荐：

| 模式 | 用途 | 是否并行 |
|---|---|---|
| **串行 fresh worker**（默认） | 每个会话单元一个全新子代理，独立上下文，按阶段实现 | 串行 |
| **并行只读专家** | 设计评审、安全审计、压测分析、迁移风险评审 | 可 2–4 个并行 |
| **受控并行代码** | 仅限完全独立、互不共享文件的模块；必须独立 worktree + 明确文件所有权 | 最多 2 个，默认不做 |

这样做的原因：S9 的难点是上下文规模，不是写代码速度。一个会话塞不下 13 个阶段的代码、测试、证据；多智能体的最大价值是**每次只把相关工作集放进新上下文**，而不是并行改同一个仓库。串行 fresh worker 已经能解决 token/上下文问题，且避免合并冲突。

## 目录

| 路径 | 内容 |
|---|---|
| `README.md` | 本文件：怎么用、模式选择、快速开始 |
| `EXECUTION-CONTRACT.md` | S9 执行契约：范围、已裁决策、隔离、质量门禁、禁止项 |
| `ROADMAP.md` | 13 个会话单元、依赖、并行策略、里程碑/tag |
| `AGENT-PLAYBOOK.md` | 编排者/实现者/验收者角色、提示词规则、失败处理 |
| `CONTEXT-POLICY.md` | 上下文与 token 纪律：读什么、写多少、何时交接 |
| `STATE.md` | S9 唯一进度源；每次会话结束更新 |
| `TASKS.md` | 任务清单与验收口径（可按单元勾选） |
| `CHAIN.md` | 顺序会话链：A 完成后用一次性 `schedule target=new` 开 B；含防重复/停链 |
| `SESSION-PROTOCOL.md` | 单会话协议：6 步生命周期、角色预算、任务包/交接包、拆分与测量 |
| `prompts/orchestrator.md` | 主会话编排提示词 |
| `prompts/phase-worker.md` | 阶段实现子代理提示词模板 |
| `prompts/verifier.md` | 独立验收子代理提示词模板 |
| `design/README.md` | S9 设计文档索引与章节模板（设计阶段填充） |
| `handoff/TEMPLATE.md` | 会话交接模板 |
| `scripts/full-gate.sh` | 全量门禁：测试/静态/verify，日志落盘，只回摘要 |
| `scripts/headless-chain.sh` | 备选：`dsh headless` 串行跑单元（独立进程，非 GUI） |
| `evidence/` | 每个单元的证据摘要（日志不提交） |
| `worktrees/` | 可选受控并行代码的 worktree（git 忽略） |

## 快速开始（主会话）

1. 读 `STATE.md` → `EXECUTION-CONTRACT.md` → `ROADMAP.md` 的当前单元。
2. 主会话创建/恢复目标与 Timeline 树（任务按 `ROADMAP.md` 建叶子）。
3. 按 `prompts/phase-worker.md` 填好任务、文件清单、门禁，起一个 **fresh `subagent`**。
4. 子代理只在自己的任务范围内改代码，写 `evidence/<unit>/SUMMARY.md` 与 `handoff/`。
5. 起一个 **fresh 验收子代理**（`prompts/verifier.md`），只读 diff + 跑门禁，给 PASS/FAIL。
6. 主会话看摘要与 diff stat；合格则合并/提交/打 tag，更新 `STATE.md`；不合格退回一次，两次失败停下报告。
7. 一个单元结束就停；不要在一个会话里连续做多个代码单元。

## 不要做

- 不要在 `s9/` 里写业务代码、不要复制 `core/` 源码。
- 不要改 `requirements/`、`specs/`、`crm-car-design/`。
- 不要在未跑门禁时声称完成；不要口头采信子代理的“完成”。
- 不要多个 agent 同时改 `core/src/store/`、`migrations/`、`core/src/sync*.rs`。
- 不要把一个阶段的完整日志/大段源码贴回主会话；只回摘要、路径、行号。
