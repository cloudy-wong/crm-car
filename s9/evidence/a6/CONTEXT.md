# S9.A6 计量

```text
unit=S9.A6 归属/转交/离线拒绝
branch=s9/a6-owner-transfer（基线 tag s9.a5 / 5739c0e）
top_tool_calls≈22（含 baseline 门禁后台任务、timeline、queue 读写）
top_context_pct=unknown（界面不可见）
worker_attempts=1 + 1 次退回（F1/F2/F3）
verifier_rounds=2（FAIL → PASS）
files_read=6（STATE/SESSION-PROTOCOL/EXECUTION-CONTRACT/a6.md/chain-a2-a6.md/full-gate.sh）
files_changed=7 改 + 2 新测试 + 证据（diffstat vs master：1007 insertions）
测试：core s9_owner_transfer 8/0、server s9_owner_transfer 3/0、workspace 258/0、web 30/0
结论：单元大小合适（A6 含 4 实体端点 + push 拒绝 + UI，未超预算；退回 1 次皆因归属越权口径）
```

## 计量说明

- 顶层未读业务源码：diff 只看 `--stat`，门禁与定向测试由主会话独立复跑（PASS，见 SUMMARY 与本目录日志）。
- verifier 第 1 轮 FAIL 的 F1（team_id 绕过）与 F2（缺 base_row_version）属安全口径，非文档措辞问题；退回 1 次后 PASS，未超契约。
- 遗留不阻断项（F4/F6/F7/F8）已记入 STATE §5 与 REVIEW.md。
