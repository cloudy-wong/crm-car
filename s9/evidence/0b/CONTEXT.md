unit=S9.0B
top_tool_calls=33（单文件/单命令计；启动必读/状态 11、等待 6、timeline 元数据 4、编排 12）
top_orchestration_calls=12（子代理 3，含 1 次名称非法重试；退回/复核消息 4；门禁 2；落盘 1；提交/链 1；调度 1）
top_rounds=12
top_context_pct=unknown（界面未见；估算 25–30%）
worker_attempts=3（1 次初稿 + 2 次定向修复；第 2 次仅修 F6/F7，超出契约“1 次退回”）
verifier_rounds=3（FAIL 5 条 → FAIL 2 条 → PASS；均独立复跑 sqlite/静态审计）
files_read=顶层 9 份文档（0b、CHAIN、STATE、SESSION-PROTOCOL、EXECUTION-CONTRACT、0A-CONTEXT、design/README、worker/verifier 模板）+ 2 次仓库状态；业务源码 0（由 worker/verifier 读）
结论：单元偏大。编排 12 次超出 10；主因是 3 轮评审（真实 DDL/错误码缺陷）+ 1 次子代理名非法重试 + 4 次 timeline 记账。上下文仍低（<40%），未亲自写正文/读源码。继续链 0C：0C 任务包须预置错误码表、迁移全量复现要求、授权口径，目标 ≤2 轮；若 0C 仍 >10 编排调用则按 0c.md 停链。
