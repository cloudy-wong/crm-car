# kit · 验收套件

```
kit/
  README.md                  本文件
  scripts/verify.py          交付自检：报告契约 + 验收矩阵 + 仓库静态审计
  templates/report-template.md  11 节报告骨架（含 R-001…R-018 验收矩阵）
```

## 用法

```bash
# 1) 只检查报告
python3 kit/scripts/verify.py --report /path/施工与验收报告.md

# 2) 连仓库一起扫（启发式，缺项只报警告）
python3 kit/scripts/verify.py --report /path/报告.md --repo /path/{workspace}

# 3) 严格模式：仓库缺项也算失败
python3 kit/scripts/verify.py --report ... --repo ... --strict

# 4) 自证脚本可用（内置正反样例）
python3 kit/scripts/verify.py --selftest
```

退出码：`0` 全过（可有警告）、`1` 有硬错误、`2` 用法错误。输出 JSON。

## 检查什么

| 层 | 内容 | 是否硬错误 |
|---|---|---|
| 报告契约 | 11 章节、20 项必含事实、3 类禁含、12000–45000 字符、≥10 标题 | 是 |
| 验收矩阵 | `R-001…R-018` 每行都有；结果列只能是 `PASS` 或 `未测（原因）` | 是 |
| 仓库静态 | `ULID/change_log/row_version/deleted_at/audit_log/content_hash/storage_key/libsecret/Argon2id/AES-256/...` 是否出现；monorepo 目录；SQL 里是否有绝对路径；测试文件数量 | 否（`--strict` 升为是） |

## 不检查什么

- 不跑你的测试、不连你的同步服务、不验证行为正确性。行为验收靠 `tests/` 与报告里的实测证据。
- 不判断架构好坏、字段设计是否合理——那是评审者的工作。
- 静态关键词能出现也可以被"凑"出来；它只挡"整类机制根本没做"，不能替代测试与人工复核。

## 建议放在哪

把 `kit/` 与 `refs/` 一起交给 DSH（同一目录），P* 里的 `{refs}` 指到 `refs/`，报告里写明 `kit/scripts/verify.py` 的输出摘要。执行完 P* 后先跑 `--selftest` 确认脚本本身可用，再跑正式检查。
