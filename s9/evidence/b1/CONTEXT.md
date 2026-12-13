# S9.B1 上下文计量（SESSION-PROTOCOL §6）

```text
unit=S9.B1 30 人并发
top_tool_calls≈48（含 4 次 30min 后台压测等待、2 轮 verifier、2 次退回授权）
top_context_pct=unknown（界面不可见；估算 35–45%）
worker_attempts=2（首轮实现 + FAIL 后退回调参）
verifier_rounds=2（首轮 PASS；delta 二轮 PASS）
files_read=任务书/STATE/契约/state.rs/http.rs 摘要/压测脚本/迁移/证据（未读全仓、未读完整日志）
wall_clock≈2h20m（其中两次 30min 压测 + release 构建/造数占大头）
结论：单元大小合适；上下文压力不大，墙钟主要耗在 30min 压测。B2 附件单元文件更多，仍建议单会话 + 子代理，验收由主会话做。
```
