# CRM-Car · AGENTS 工作区

> 这个目录就是交付物。把它拷到你想要的位置，用 DSH 打开它，说一句「**用 AGENTS.md 工作**」即可。

## 目录

```text
AGENTS.md          唯一真源：目标、范围、硬约束、已裁定、S0–S8 阶段与门禁、验收与报告、边界
requirements/      只读需求：需求原件（637 行）、X-brief（R-001…R-018）、端与同步补充
specs/             施工手册：同步协议 v1、加密与密钥、16 条 BR 验收点、指标边界、常见坑、补遗 §13
kit/               验收套件：verify.py（报告契约 + 验收矩阵 + 仓库静态审计）、报告模板
decisions/         DECISIONS.md（栈/同步/加密/口径）、SOURCES.md（来源与哈希）
docs/              施工过程（由执行者建）：STATUS.md、R-MATRIX.md
```

## 一句话开工

```text
用 AGENTS.md 工作
```

DSH 会先读 `AGENTS.md`，再按 §9 启动清单从 S0 开始：先出 R→用例登记表给你看，然后按 S1…S8 推进。

## 你会拿到什么

- 一个可运行的 monorepo（`core/ desktop/ web/ server/ migrations/`）；
- `deliverables/施工与验收报告.md`：11 节 + R-001…R-018 验收矩阵，附命令与证据；
- 每阶段可复现的测试与 `docs/STATUS.md` 进度。

## 收口

```bash
python3 kit/scripts/verify.py --selftest
python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .
```

硬错误为 0 才算交付；警告在报告「未测清单」里解释。细则见 `AGENTS.md` §5。
