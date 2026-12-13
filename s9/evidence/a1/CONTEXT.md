# S9.A1 上下文计量

```text
unit=S9.A1 用户管理 API
top_tool_calls≈36（含读文档/门禁/委派/合并；超出 15 次预算，原因是顶层亲自跑了多次基线扫描）
top_context_pct=unknown（界面不可见）
worker_attempts=2（首次实现 + 1 次退回修复 last-admin 旁路）
verifier_rounds=2（FAIL 1 严重 → PASS）
files_read=27（s9 文档 8、core/server 源码 12、迁移/测试 7）
```

结论：单元偏大（新增约 4k 行、13 个文件），实现一次退回后通过；后续 A2 应只做 Web 层，
不再把迁移/store/HTTP/测试塞进同一 worker。顶层工具调用超预算，下一单元应按
`SESSION-PROTOCOL` 把“基线扫描 + diff 审阅”压缩到 10 次以内。
