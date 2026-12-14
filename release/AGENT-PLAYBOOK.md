# 多智能体执行手册（发行阶段）

> 目标：用「编排会话 + fresh worker + 独立 verifier」吃下发行层工作，同时把每个会话的上下文压到可控范围。
> 核心原则：**token 消耗 = 产品质量 > 项目效率**；并行的收益必须大于合并/上下文开销，否则串行。
> 发行层以脚本、配置、文档、验证为主，但同样遵循「一个单元一个验收门禁」。

## 1 拓扑

```text
Orchestrator（主会话，长生命周期，小上下文）
  ├─ 维护 STATE / 当前单元 / 证据 / 交接
  ├─ 起 fresh worker（实现，隔离上下文）
  ├─ 起 fresh verifier（只读验收，独立判断）
  └─ 门禁、合并、提交、打 tag、更新 STATE
        │
        ├─ Worker（当前单元）──> 变更 + 测试/校验 + evidence/<unit>/SUMMARY
        └─ Verifier（每次独立上下文）
```

只读审计/评审可在文件集合互不重叠时并行 2–4 个 fresh 子代理；**写操作默认一次一个**。

## 2 角色与工具

### Orchestrator（主会话）
- 工具：`timeline_*`、`subagent`、`send_message`、`list_agents`、`bash`（只跑门禁/摘要）、`read`（只读 STATE/摘要）。
- 不：写业务代码、读全文件、把日志贴进上下文。
- 每单元：任务写入 Timeline → 起 worker → 等完成 → 起 verifier → 看 diff stat/门禁摘要 → 提交/tag → 更新 `STATE.md`。
- 模型档位：高推理（规划、评审、冲突裁决）。

### Worker（fresh `subagent`）
- 每个单元一个，**不继承主会话上下文**；提示词里给：任务、读文件清单、可改文件白名单、验收、门禁、输出格式（用 `prompts/phase-worker.md`）。
- 在自己的分支/工作区改文件；只回 ≤600 字摘要 + 文件/行号 + 测试/校验结果。
- 失败时先自查一次；仍失败就回报阻塞，不无限重试。

### Verifier（fresh `subagent`，只读）
- 不继承 worker 上下文；读 diff、关键文件、门禁日志；独立复跑关键命令。
- 检查：缺口是否有证据、产物是否晚于 HEAD、校验和/清单、secret/密钥泄漏、文档与脚本一致、未测清单是否如实、安装/卸载清理、tag/树干净、未跑门禁不得声称完成。
- 输出：`PASS/FAIL` + 最多 5 条 findings（文件:行 + 严重度）；不直接改文件。
- 模型档位：高推理（独立判断）。

### 何时用 `subagent_fork`
- 只用于「需要主会话已完成上下文」的一次性评审/追问；**不用来跑实现 worker**（复制上下文，浪费 token）。

### 何时用 `workflow`
- 只读 fan-out：多文件审计、多角度评审、批量生成清单。
- 不要用 workflow 并行改共享文件；写操作难以协调。

## 3 上下文预算

| 角色 | 单次输入预算 | 工具调用 | 输出预算 | 超限怎么办 |
|---|---|---|---|---|
| Orchestrator | ≤ 15k tokens | ≤ 20 次 | ≤ 500 字/阶段 | 停，更新 STATE，开新会话 |
| Worker | ≤ 40k tokens | ≤ 25 次 | ≤ 600 字 | 停，回报阻塞 |
| Verifier | ≤ 30k tokens | ≤ 15 次 | ≤ 500 字 | 停，给 FAIL/未测 |

超过预算：拆单元，不要硬塞。**预算用于防上下文臃肿，不是省 token 的目标；验证、证据、独立验收不能因预算被裁掉。**

## 4 提示词规则

给 worker 的提示词必须包含：

1. 角色与任务 ID（`R0`…`R6`）。
2. 必读文件（精确路径 + 行号范围），例如：
   - `release/EXECUTION-CONTRACT.md`
   - `release/STATE.md`
   - `release/TASKS.md` 的当前单元
   - `release/prompts/units/r<n>.md`
   - 目标文件
3. 可改文件白名单；不在白名单的文件不得改。
4. 验收清单（正例 + 反例）与门禁命令。
5. 输出格式：摘要、改动文件、命令/结果、证据路径、风险。
6. 禁止项：改 `requirements/`、`specs/`、`crm-car-design/`、S9 结论、既有 tag；提交日志/密钥/二进制/临时库；跨单元。

模板见 `prompts/phase-worker.md`；不要每次从零写。

## 5 失败与退回

- Worker 第一次失败：主会话把失败摘要 + 最小修复建议发回同一 worker（`send_message`），让它修一次。
- 第二次失败：停止，写 `STATE.md` 阻塞原因、证据、下一步；向用户报告。不要换三个 agent 反复试。
- Verifier FAIL：按 findings 退回 worker 一次；仍 FAIL 则停。
- 合并冲突：由主会话解决；不要两个 worker 同时改同一文件。

## 6 合并与提交

1. Worker 完成后，主会话看 `git diff --stat` 与测试/校验摘要。
2. Verifier PASS 后，主会话跑 `bash release/scripts/full-gate.sh <unit>`（R5/R6 另跑安装/校验演练）。
3. 提交：`REL.<unit>: <一句话>`；需要时打 `rel.r<unit>` tag；最终 `v<version>` tag 只在 R6。
4. 更新 `STATE.md`：当前单元、证据、下一单元、下次第一条命令；写 `evidence/<unit>/SUMMARY.md` 与 `handoff/<unit>.md`。
5. 一个单元结束就停；不要在同一会话继续下一个单元（除非用户明确要求合并会话）。

## 7 受控并行（默认关闭）

只有同时满足才允许：
- 两个单元的文件集合完全不重叠；
- 主会话事先写清文件所有权；
- 各自 `git worktree` + 独立分支；
- 共享的 `target/` 构建串行，避免 cargo 锁竞争；
- 合并由主会话做，逐个跑门禁。

不满足就串行。
