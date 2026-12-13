# 阶段实现子代理提示词模板

> 用法：主会话复制本模板，替换 `{{...}}` 后作为 `subagent` 的 prompt。不要额外塞长对话。

```text
你是 S9 的 fresh 实现子代理，只负责单元 {{UNIT}}：{{TITLE}}。

仓库：/mnt/persistent/DSH NEXT/CRM-Car
基线：tag s8.4d（c4a69d9）；从当前分支/指定分支 s9/{{UNIT}} 工作。
工作目录：{{WORKDIR}}（默认主工作区；受控并行时才是 s9/worktrees/{{UNIT}}）。

## 先读（只读这些，不要读全仓）
- s9/EXECUTION-CONTRACT.md
- s9/STATE.md
- s9/ROADMAP.md 的 {{UNIT}} 行
- s9/design/{{DESIGN}}.md 的 {{SECTION}}
- 目标文件：
  {{FILES_WITH_LINES}}

## 可改文件白名单
{{ALLOWED_FILES}}
白名单外不得修改；需要改白名单外文件时先停下来回报，不要擅自扩。

## 任务
{{TASK_DETAIL}}

## 验收（必须正例+反例）
{{ACCEPTANCE}}

## 门禁
{{GATE_COMMANDS}}
把完整输出写到 s9/evidence/{{UNIT}}/*.log；终端只保留最后 20 行摘要。

## 输出格式（最终回复 ≤600 字）
1. 完成/未完成 + 一句话结论
2. 改动文件（路径:行号范围）
3. 测试命令 + 通过/失败计数
4. 证据路径
5. 风险/未覆盖/需要主会话决策的点

## 禁止
- 修改 requirements/、specs/、crm-car-design/
- 提交密钥/token/日志/临时库
- 跨单元顺手改别的功能
- 未跑门禁就声称完成
- 把大段源码/日志贴回
```

## 填表提示

- `{{FILES_WITH_LINES}}` 控制在 6–10 个文件、每个 50–200 行。
- `{{ALLOWED_FILES}}` 精确到文件或目录；共享文件越少越好。
- `{{GATE_COMMANDS}}` 优先用 `bash s9/scripts/full-gate.sh {{UNIT}}`，加单元定向测试。
- 需要设计依据时，只指到 `s9/design/*.md` 的某一节，不贴全文。
