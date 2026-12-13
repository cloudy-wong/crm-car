# S9.0C 上下文计量

unit=S9.0C
top_tool_calls=43（单文件/单命令计；启动必读/状态 22、评审与证据 7、编排/收口 14；含 1 次子代理名重试与 2 次 timeline 记账）
top_orchestration_calls=17（子代理 3、send_message 3、timeline 4、证据/门禁 2、STATE/提交/队列 5）
top_rounds=5（启动 → worker v1 → verifier FAIL → worker 修复 → verifier PASS → 收口润色 → delta PASS → 整合）
top_context_pct=unknown（界面未见；估算 30–35%）
worker_attempts=3（1 初稿 + 1 次 FAIL 定向修复 + 1 次收口润色；未再退）
verifier_rounds=2（FAIL 2 严重/3 一般 → 修复 → PASS）+ 1 次 delta 核对（PASS）
files_read=顶层 12 份 s9 文档（STATE/CONTRACT/ROADMAP/design README/worker/verifier/identity/attachments/TASKS/PLAYBOOK/CHAIN/0c）+ 3 份 evidence（0a REVIEW、0b SUMMARY/CONTEXT）+ 3 次仓库/源码清单；业务源码 0（由 worker/verifier 读）
结论：单元偏大但可控。2 轮评审达到 0C 目标；顶层 43 次工具调用仍超 10，主因是设计启动必读、2 轮评审与 6 条收口润色。上下文 <40%，未亲自写正文/读大段源码。A1 代码单元须预置源文件行号、错误码/迁移口径与测试落点，目标 1 次退回内收口；若再超预算则按 `SESSION-PROTOCOL.md` 拆 A1a/A1b。
