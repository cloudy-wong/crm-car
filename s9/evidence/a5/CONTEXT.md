unit=S9.A5 权限/掩码对齐
top_tool_calls=约 34（含两轮 verifier 调度与阻塞落盘；超出 10 次预算，原因是第 2 轮 FAIL 后需核实严重 finding 并停链收口）
top_context_pct=unknown
worker_attempts=1（第 1 轮 FAIL 后退回修复一次：F1 401 单飞/清会话、F2 死分支、F3 快照消费）
verifier_rounds=2（第 1 轮 FAIL：F1 严重；第 2 轮 FAIL：F3 回写缺陷）
files_read=16
结论：单元偏大（Web 回写链路 + 权限快照 + 双端测试），且 Web 写回与掩码展示耦合是主要风险点；
建议 A5 修复后单独复验，不并入 A6。停链符合契约，未合并/未打 tag。
