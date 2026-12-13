# 多智能体执行手册

> 目标：用“多智能体 + 分阶段会话”吃下 S9 的大体量，同时把每个会话的上下文压到可控范围。
> 核心原则：**质量 > token > 速度**；并行的收益必须大于合并/上下文开销，否则串行。

## 1. 拓扑

```
Orchestrator（主会话，长生命周期，小上下文）
  ├─ 维护 Timeline / STATE / 任务分配
  ├─ 不写业务代码，不读大段源码
  ├─ 起 fresh worker（实现，隔离上下文）
  ├─ 起 fresh verifier（只读验收，独立判断）
  └─ 合并、门禁、commit/tag、更新 STATE
        │
        ├─ Worker A（实现单元 1）──> 代码 + 测试 + evidence/SUMMARY
        ├─ Worker B（实现单元 2，串行/受控并行）
        └─ Verifier（每次独立上下文）
```

只读设计/审计可并行起 2–4 个 fresh 子代理；**代码 worker 默认一次一个**。

## 2. 角色与工具

### Orchestrator（主会话）
- 工具：`timeline_*`、`subagent`、`send_message`、`list_agents`、`bash`（只跑门禁/摘要）、`read`（只读 STATE/摘要）。
- 不：写业务代码、读全文件、把日志贴进上下文。
- 每阶段：任务写入 Timeline → 起 worker → 等完成 → 起 verifier → 看 diff stat/测试摘要 → 合并/提交/tag → 更新 `STATE.md`。
- 模型档位：高推理（规划、评审、冲突裁决）。

### Worker（fresh `subagent`）
- 每个单元一个，**不继承主会话上下文**；提示词里给：任务、读文件清单、验收、门禁、输出格式。
- 在自己的分支/工作区改代码 + 补测试；只回 ≤600 字摘要 + 文件/行号 + 测试结果。
- 失败时先自查一次；仍失败就回报阻塞，不无限重试。
- 模型档位：默认档；涉及迁移/并发/加密时升到高推理。

### Verifier（fresh `subagent`，只读）
- 不继承 worker 上下文；读 diff、关键文件、测试输出；独立跑门禁。
- 检查：需求覆盖、反例、权限/掩码、迁移可逆、只追加、跨模块 UPDATE、token/密钥泄漏、并发/错误处理。
- 输出：`PASS/FAIL` + 最多 5 条 findings（文件:行 + 严重度）；不直接改代码。
- 模型档位：高推理（独立判断）。

### 何时用 `subagent_fork`
- 只用于“需要主会话已完成上下文”的一次性评审/追问；**不用来跑实现 worker**（会复制大量上下文，浪费 token）。
- 实现/验收默认 `subagent` fresh。

### 何时用 `workflow`
- 只读 fan-out：多文件审计、多角度评审、批量生成测试清单。
- 不要用 workflow 并行改共享文件；workflow 子代理的写操作难以协调。

## 3. 上下文预算

| 角色 | 单次输入预算 | 输出预算 | 备注 |
|---|---|---|---|
| Orchestrator | ≤ 15k tokens | ≤ 500 字/阶段 | 只读 STATE、摘要、diff stat |
| Worker | ≤ 40k tokens | ≤ 600 字 + 代码 | 只读任务相关文件 |
| Verifier | ≤ 30k tokens | ≤ 500 字 | 只读 diff/关键文件 |
| 设计专家 | ≤ 30k tokens | 1 份设计文档 | 并行只读 |

超过预算：拆单元，不要硬塞。一个会话连续做两个代码单元 = 上下文爆炸风险。

## 4. 提示词规则

给 worker 的提示词必须包含：

1. 角色与任务 ID（`S9.A1` 等）。
2. 必读文件（精确路径 + 行号范围），例如：
   - `s9/EXECUTION-CONTRACT.md`
   - `s9/STATE.md`
   - `s9/design/identity.md#3`
   - `server/src/http.rs:1230-1340`
3. 可改文件白名单；不在白名单的文件不得改。
4. 验收用例（正例 + 反例）与门禁命令。
5. 输出格式：摘要、改动文件、测试命令/结果、证据路径、风险。
6. 禁止项：改 `requirements/`、读 `crm-car-design/`、提交日志/密钥、跨阶段。

提示词模板见 `prompts/phase-worker.md`；不要每次从零写。

## 5. 失败与退回

- Worker 第一次失败：主会话把失败摘要 + 最小修复建议发回同一 worker（`send_message`），让它修一次。
- 第二次失败：停止，写 `STATE.md` 阻塞原因、证据、下一步；向用户报告。不要换三个 agent 反复试。
- Verifier FAIL：按 findings 退回 worker 一次；仍 FAIL 则停。
- 合并冲突：由主会话解决；不要两个 worker 同时改同一文件。

## 6. 合并与提交

1. Worker 完成后，主会话看 `git diff --stat` 与测试摘要。
2. Verifier PASS 后，主会话跑全量门禁（`s9/scripts/full-gate.sh`）。
3. 合并到主分支（串行模式直接在当前分支提交；受控并行用 `git merge --no-ff`）。
4. 提交 `S9.<unit>: ...`，打 tag `s9.<unit>`。
5. 更新 `STATE.md`：已完成、证据、下一步、下次第一条命令。
6. 一个单元结束就停；不要在同一会话继续下一个代码单元。

## 7. 受控并行代码（默认关闭）

只有同时满足才允许：
- 两个单元的文件集合完全不重叠；
- 主会话事先写清文件所有权；
- 各自 `git worktree`（`s9/worktrees/<unit>`）+ 独立分支；
- 共享的 `target/` 构建串行，避免 cargo 锁竞争；
- 合并由主会话做，逐个跑全量门禁。

不满足就串行。S9 的瓶颈是上下文，不是并发写代码。
