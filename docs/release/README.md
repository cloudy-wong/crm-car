# 发行文档索引（docs/release）

| 文档 | 用途 | 当前状态 |
|---|---|---|
| [`RELEASE-NOTES.md`](./RELEASE-NOTES.md) | 0.2.0 版本、范围、能力摘要、升级注意、发布状态 | 0.2.0 更新 |
| [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md) | 报告 §10.2 的 17 条历史未测项、非目标边界与 0.2.0 平台客户端状态 | 0.2.0 增补 |
| [`PLATFORM-CLIENTS.md`](./PLATFORM-CLIENTS.md) | Windows/Android 在线客户端架构、CORS、构建、安装与未测边界 | 0.2.0 新增 |
| [`THIRD-PARTY-NOTICES.md`](./THIRD-PARTY-NOTICES.md) | 第三方依赖包名/版本/许可证清单 | R1 生成，脚本可离线重跑，R6 随包提供 |
| [`SBOM.json`](./SBOM.json) | CycloneDX 1.5 JSON 依赖清单（与上表同一数据源） | R1 生成，脚本可离线重跑，R6 随包提供 |
| [`INSTALL.md`](./INSTALL.md) | 桌面 pacman 安装/首次登录/密钥、Windows/Android 在线客户端、服务端安装、Web 同源反代/CORS/HTTPS | 0.2.0 更新 |
| [`UPGRADE.md`](./UPGRADE.md) | 升级前备份、服务端/Web/桌面升级、自动迁移 `user_version=6`、验证 | R4 完成、R6 更新最终发行包路径 |
| [`ROLLBACK.md`](./ROLLBACK.md) | 二进制/代码 tag 回退、`crm-backup`/`crm-dr` 恢复、桌面 profile 回滚、验证 | R4 完成、R6 更新最终发行包路径 |
| [`DEPLOY.md`](./DEPLOY.md) | 部署拓扑、systemd/密钥/环境、同源反代、备份 timer、容灾入口、日志与未测边界 | R3 编写、R4 统稿、R6 更新最终发行包路径 |

生成/校验命令（仓库根运行）：

```bash
bash scripts/release/check-versions.sh
python3 scripts/release/gen-third-party.py
python3 scripts/release/check-release-docs.py
bash scripts/release/assemble-release.sh --verify dist/crm-car-v0.2.0
```

`check-release-docs.py` 校验文档引用的仓库路径/脚本存在性、Markdown 互链、`CRM_*` 环境变量与代码一致、
八处版本 `0.2.0`、无占位符、无空泛承诺用语、无工作区绝对路径，并对文档代码块中的 `crm-dr` 子命令/flag
与 `server/src/bin/crm-dr.rs` 做轻量比对（含位置参数归档检查）。被 git 忽略的构建产物根
（`dist/`、`web/dist/`、`web/node_modules/`、`target/`、`desktop/src-tauri/target/`、
`windows/src-tauri/target/`、`android/src-tauri/target/`、Android `gen/android/app/build/`）不存在时跳过对应
引用并计入 `skipped_build_refs`（存在时仍校验具体路径）。支持 `--root` 对隔离副本做反例
（注入不存在文件引用必须非 0 并指出该引用）。证据在 `release/evidence/r4/SUMMARY.md`。

最终发行包组装与自校验（干净树构建产物 `dist/r2/` → 版本目录）：

```bash
bash scripts/release/assemble-release.sh              # 组装 dist/crm-car-v0.2.0/ 并自校验
bash scripts/release/assemble-release.sh --dry-run    # 只检查输入，不写/不删文件
bash scripts/release/assemble-release.sh --verify dist/crm-car-v0.2.0
```

发行包内含 `README.md`（包内导航/路径映射）、`MANIFEST.md`（逐文件用途/哈希/构建信息）、`SHA256SUMS`
（覆盖除自身外全部文件）与 `docs/`（本目录文档的原样副本，另含 `CHANGELOG.md`）。包内文档里的
仓库相对链接（如 `../../CHANGELOG.md`、`../../LICENSE`、`../STATUS.md`、`../../release/STATE.md`）只在仓库中解析，
发行包内分别以根 `CHANGELOG.md`、`licenses/LICENSE`、`source/` 源码归档与仓库状态文件为准；
包内 `RELEASE-NOTES.md` 与 `docs` 下的发行说明副本一致。

其他入口：根 [`CHANGELOG.md`](../../CHANGELOG.md)、根 [`LICENSE`](../../LICENSE)、
[`docs/STATUS.md`](../STATUS.md)、[`release/STATE.md`](../../release/STATE.md)。
