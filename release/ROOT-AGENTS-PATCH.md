# 可选：把发行工作区接入根 `AGENTS.md`

把下面片段追加到 `CRM-Car/AGENTS.md` 末尾（或合适的「范围演进」位置），之后用户说 `用 AGENTS.md 工作` 时，DSH 会路由到发行工作区。
不合并此片段也可以：直接说 `用 release/README.md 工作`。

```markdown
## 11 发行工作区（release/）

S0–S9 已收口；发行阶段在 `release/`。若 `release/STATE.md` 存在且「当前单元」未全部完成：

1. 先读 `release/README.md` → `release/STATE.md`（唯一进度）→ `release/EXECUTION-CONTRACT.md` → `release/ROADMAP.md` 当前单元 → `release/TASKS.md` 对应验收 → `release/prompts/units/<unit>.md`。
2. 只按任务包清单读文件；不预读 `target/`、`node_modules/`、`s9/evidence/` 全量、`requirements/`/`specs/` 全文。
3. 按 `release/AGENT-PLAYBOOK.md` 用 fresh worker + 独立 verifier；每单元 PASS 后更新 `release/STATE.md` 并提交。
4. 发行阶段优先级：token 消耗 = 产品质量 > 项目效率（token 消耗与产品质量同等重要，高于项目效率）。
5. 不改 `requirements/`、`specs/`、`crm-car-design/`、既有 `s9*` tag；不改 S9 业务结论；不提交二进制/日志/密钥/临时库。

发行完成并发布后，本段可保留为历史指针。
```

同时建议在根 `.gitignore` 增加一行（R1 任务已包含）：

```text
/dist/
```
