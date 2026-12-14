# 发行文档索引（docs/release）

| 文档 | 用途 | 当前状态 |
|---|---|---|
| [`RELEASE-NOTES.md`](./RELEASE-NOTES.md) | 0.1.0 版本、范围、当前发行状态、能力摘要、升级注意 | R1 初版；随 R4/R6 更新 |
| [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md) | 报告 §10.2 的 17 条未测项（逐条原文/状态/原因/影响）与非目标边界 | R1 完成 |
| [`THIRD-PARTY-NOTICES.md`](./THIRD-PARTY-NOTICES.md) | 第三方依赖包名/版本/许可证清单 | R1 生成，脚本可离线重跑 |
| [`SBOM.json`](./SBOM.json) | CycloneDX 1.5 JSON 依赖清单（与上表同一数据源） | R1 生成，脚本可离线重跑 |
| `INSTALL.md`、`UPGRADE.md`、`ROLLBACK.md`、`DEPLOY.md` | 安装、升级、回滚与部署运维文档 | 本单元不提供，由 R3/R4 补齐 |

生成/校验命令（仓库根运行）：

```bash
bash scripts/release/check-versions.sh
python3 scripts/release/gen-third-party.py
```

其他入口：根 [`CHANGELOG.md`](../../CHANGELOG.md)、根 [`LICENSE`](../../LICENSE)、
[`docs/STATUS.md`](../STATUS.md)、[`release/STATE.md`](../../release/STATE.md)。
