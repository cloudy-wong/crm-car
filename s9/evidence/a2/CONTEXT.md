# S9.A2 上下文计量

```text
unit=S9.A2 用户管理 UI
top_tool_calls≈28（基线 4 + 读状态/设计/接口 9 + 委派 1 + verifier 1 + 门禁 1 + 证据/合并/排期 ~8；含本文件）
top_context_pct=unknown（界面未显示）
worker_attempts=1（无退回）
verifier_rounds=1（PASS，5 条非阻塞 finding）
files_read≈15（STATE、协议、契约、a2、链规则、identity §3.2/§7、TASKS/ROADMAP、api/App/i18n/styles、admin.rs 接口片段、a1 证据）
结论：单元大小合适（单 worker 一轮完成、verifier 1 轮 PASS）；但顶层读文件与基线调用偏多，
超出 SESSION-PROTOCOL 的 10 次建议。A3 起应在 STATE 预置接口摘要、压缩顶层阅读，把
细节留给 worker/verifier。
```
