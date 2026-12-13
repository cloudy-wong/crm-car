unit=S9.0A
top_tool_calls=18（单文件/单命令计；读状态命令+启动必读 10 次，编排 8 次）
top_rounds=11（按工具轮次计；其中 2 轮用于评审退回修复）
top_context_pct=unknown（界面未见；估算 <40%）
worker_attempts=2（1 次初稿 + 1 次按 verifier FAIL 修复；另有 2 条建议的收尾修订）
verifier_rounds=2（FAIL 5 条 → 修复 → PASS）
files_read=顶层 10 次启动读（9 份文档+仓库状态）；设计/摘要/评审 3 份；业务源码 0（由 worker/verifier 读）
结论：单元大小合适（设计+2 轮评审在单会话完成，编排 8 次 ≤10）；按单文件计 18 次超出 10 次，其中 10 次为 0a.md 强制的启动必读，非源码阅读或调试循环。继续链 0B；0B 起合并启动读为 1–2 批，并把错误契约/权限矩阵写进首轮 worker 包，减少退回。
