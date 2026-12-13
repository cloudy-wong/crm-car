# S9.A3 上下文计量

```text
unit=S9.A3 身份同步
top_tool_calls≈20（读状态/设计/契约 6、起 worker/verifier 4、等待 5、门禁与 diff 3、收口 2）
top_context_pct=unknown（界面不可见）
worker_attempts=2（首次实现 + 验收退回修复 1 次）
verifier_rounds=2（FAIL→PASS）
files_read≈10（a3.md、identity.md、sync.rs、admin.rs、http.rs、migrations、测试范式）
结论：单元大小处于上限；A4 已按 CHAIN.md 预拆分 A4a/A4b
```

## 观察

- A3 跨 server/core 两侧（端点、写路径 change_log、identity_apply、push 拒绝、epoch），
  比 A1/A2 更宽；worker 首次 33 次工具调用已超 25 预算，退回修复仅 9 次。
- 独立 verifier 的第 1 轮发现了真实数据一致性缺陷（子树 path 永久过期），
  证明“fresh verifier 只读 diff + 复跑”不能省。
- 下一单元 A4（profile/多用户）涉及桌面壳与密钥，应按 CHAIN.md 拆 A4a（目录/密钥/锁）
  与 A4b（登录/切换/迁移），否则单 worker 预算必爆。
