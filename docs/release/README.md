# 发行文档索引（docs/release）

| 文档 | 用途 | 当前状态 |
|---|---|---|
| [`RELEASE-NOTES.md`](./RELEASE-NOTES.md) | 0.1.0 版本、范围、R1–R4 当前发行状态、能力摘要、升级注意 | R4 更新；R5/R6 待做 |
| [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md) | 报告 §10.2 的 17 条未测项（逐条原文/状态/原因/影响）与非目标边界 | R1 整理、R4 复核保留 |
| [`THIRD-PARTY-NOTICES.md`](./THIRD-PARTY-NOTICES.md) | 第三方依赖包名/版本/许可证清单 | R1 生成，脚本可离线重跑 |
| [`SBOM.json`](./SBOM.json) | CycloneDX 1.5 JSON 依赖清单（与上表同一数据源） | R1 生成，脚本可离线重跑 |
| [`INSTALL.md`](./INSTALL.md) | 桌面 pacman 安装/首次登录/密钥、服务端安装、Web 同源反代/CORS/HTTPS | R4 完成 |
| [`UPGRADE.md`](./UPGRADE.md) | 升级前备份、服务端/Web/桌面升级、自动迁移 `user_version=6`、验证 | R4 完成 |
| [`ROLLBACK.md`](./ROLLBACK.md) | 二进制/代码 tag 回退、`crm-backup`/`crm-dr` 恢复、桌面 profile 回滚、验证 | R4 完成 |
| [`DEPLOY.md`](./DEPLOY.md) | 部署拓扑、systemd/密钥/环境、同源反代、备份 timer、容灾入口、日志与未测边界 | R3 编写、R4 统稿 |

生成/校验命令（仓库根运行）：

```bash
bash scripts/release/check-versions.sh
python3 scripts/release/gen-third-party.py
python3 scripts/release/check-release-docs.py
```

`check-release-docs.py` 校验文档引用的仓库路径/脚本存在性、Markdown 互链、`CRM_*` 环境变量与代码一致、
四处版本 `0.1.0`、无占位符、无空泛承诺用语、无工作区绝对路径，并对文档代码块中的 `crm-dr` 子命令/flag
与 `server/src/bin/crm-dr.rs` 做轻量比对（含位置参数归档检查）。被 git 忽略的构建产物根
（`dist/`、`web/dist/`、`web/node_modules/`、`target/`、`desktop/src-tauri/target/`）不存在时跳过对应
引用并计入 `skipped_build_refs`（存在时仍校验具体路径）。支持 `--root` 对隔离副本做反例
（注入不存在文件引用必须非 0 并指出该引用）。证据在 `release/evidence/r4/SUMMARY.md`。

其他入口：根 [`CHANGELOG.md`](../../CHANGELOG.md)、根 [`LICENSE`](../../LICENSE)、
[`docs/STATUS.md`](../STATUS.md)、[`release/STATE.md`](../../release/STATE.md)。
