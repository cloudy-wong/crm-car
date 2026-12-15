# 发行路线图（R0–R6，7 个会话单元）

> 一个单元 = 一个独立顶层会话（或一个编排会话内的一个 fresh worker + 独立 verifier）；默认串行。
> 单元过大就拆（见 `SESSION-PROTOCOL.md`），不要把两个代码/构建单元硬塞进一个会话。
> 依赖：R0 → R1 → R2 → R3 → R4 → R5 → R6。R3 的文档部分可在 R2 产出后并行起草（只读），但实现/合并串行。
> 状态（2026-12-15）：R0–R6 全部完成；最终发行包 `dist/crm-car-v0.1.0/` 已由干净树（HEAD `81aadb9`）重建并组装，`--verify` 48/48 OK、篡改反例 exit 1、`full-gate.sh r6` PASS；独立 verifier PASS；已提交 `REL.R6`、创建 annotated tag `v0.1.0`；2026-12-15 用户授权后已推送 `master` 与发行标签（`rel.r0`…`rel.r5`、`v0.1.0`）到 GitHub；GitHub Release v0.1.0 已发布并上传资产；链已停（`queue/CHAIN enabled=0`）。

## 阶段总览

```text
R0 复核缺口/契约定稿
 └─> R1 版本与分发元数据
      └─> R2 可复现构建与产物生产
           └─> R3 部署件与运维文档
                └─> R4 发行文档与声明
                     └─> R5 验证与安装演练
                          └─> R6 组装与发布（tag v<version>）
```

## 单元清单

| 单元 | 标题 | 产出 | 依赖 | 门禁/证据 | 里程碑 |
|---|---|---|---|---|---|
| R0 | 复核缺口与契约定稿 | 复核后的 `AUDIT.md`、与现场一致的契约/STATE | 无 | `workspace-selfcheck.sh`、`full-gate.sh r0`、证据 `evidence/r0/` | M0 基线可信 |
| R1 | 版本与分发元数据 | 版本一致、`CHANGELOG.md`、发行说明骨架、许可/第三方声明/SBOM 生成方式、发行文档索引、根 `.gitignore` 加 `/dist/` | R0 | 版本一致性断言、`full-gate.sh r1`、证据 | M1 可构建 |
| R2 | 可复现构建与产物生产 | `scripts/release.sh`（或等价）；web dist、server 二进制（含 `crm-dr`）、pacman 包、源码归档；产物清单与 sha256 | R1 | 干净检出可重跑；脚本失败即非 0；`full-gate.sh r2`；证据 | M2 产物可复现 |
| R3 | 部署件与运维文档 | `crm-server` systemd 单元、环境模板、密钥/管理员说明、同源反向代理示例、备份/容灾入口、升级/回滚（与 R4 联动） | R2 | unit 校验/语法、服务端 `/health` 冒烟、证据 | M3 可部署 |
| R4 | 发行文档与声明 | `INSTALL/UPGRADE/ROLLBACK/DEPLOY/RELEASE-NOTES/CHANGELOG/KNOWN-LIMITATIONS/THIRD-PARTY-NOTICES/SBOM` + README 发行段 | R2/R3 | 文档路径/命令存在性校验；未测清单如实；`full-gate.sh r4`；证据 | M4 可交付文档 |
| R5 | 验证与安装演练 | 全量门禁、隔离根 pacman 安装/卸载/运行、服务端冒烟、校验和/篡改反例、证据摘要 | R4 | `full-gate.sh r5` + 安装/校验显式命令；独立 verifier PASS | M5 可验收 |
| R6 | 组装与发布 | `dist/crm-car-v<version>/`、`SHA256SUMS`、`MANIFEST`、最终 `v<version>` tag、发布/推送（凭据可用时） | R5 | 清单自校验、干净树、tag、发布检查表；`evidence/r6/` | M6 完整发行包 |

## 里程碑

| 里程碑 | 完成标志 |
|---|---|
| M0 | R0 复核通过：AUDIT 有本次命令证据，契约与现场一致，无占位符 |
| M1 | 版本四处一致、CHANGELOG/发行说明/许可与 SBOM 方案就绪、`/dist/` 已被忽略 |
| M2 | 从干净检出一条命令可重出全部发行产物；产物晚于 HEAD；`crm-dr` 已构建 |
| M3 | server 进程可启动 `/health`；systemd/环境模板/反代/密钥说明可用 |
| M4 | 用户不读源码可按文档安装/升级/回滚/校验并知道未测边界 |
| M5 | 全量门禁与安装演练全过；证据可复现；独立 verifier PASS |
| M6 | 发行目录自校验通过；tag `v<version>`；发布状态如实（已发布或 blocked） |

## 每单元的建议上下文

- R0/R1/R4：读 STATE、CONTRACT、AUDIT、当前任务包，少量文档；不读全仓。
- R2/R3/R5：读任务包、`design/RELEASE-LAYOUT.md`、目标脚本/单元/文档；日志落盘只回摘要。
- 一律不读 `target/`、`node_modules/`、完整 `s9/evidence/` 与 `requirements/`/`specs/` 全文。
