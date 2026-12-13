# S9 证据

每个单元一个子目录：`s9/evidence/<unit>/`。

- `SUMMARY.md`：≤50 行，必须提交；含命令、退出码、关键计数、失败/跳过原因、路径。
- `*.log`：完整输出，**不提交**（`s9/.gitignore` 已忽略）。
- 二进制/截图/大数据：放 `deliverables/evidence/` 或 `target/`，SUMMARY 里写路径，不贴内容。
- 不写 token、密钥、密码、恢复码、真实用户隐私。

## SUMMARY 模板

```text
# <unit> 证据

- 日期：
- 提交/分支：
- 环境：

## 命令与结果
| 命令 | 退出码 | 摘要 |
|---|---|---|

## 定向用例
- 正例：
- 反例：

## 未测/跳过
- 项：原因/影响

## 结论
PASS / FAIL
```

## CONTEXT 模板（每单元都写，用于校准单元大小）

```text
unit=
top_tool_calls=
top_context_pct=unknown
worker_attempts=
verifier_rounds=
files_read=
结论：合适 / 应拆分
```
