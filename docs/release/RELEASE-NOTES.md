# CRM-Car 0.1.0 发行说明（Release Notes）

> 版本：`0.1.0` · 发行单元 R1–R6：R1–R4 已完成（元数据、构建、部署件、发行文档），R5（验证与安装演练）与 R6（组装与发布）待做。
>
> 本文件是 0.1.0 发行说明的当前版本。R2 暂存产物位于 git 忽略的 `dist/r2/`，最终发行包由 R6 组装，
> 各交付件状态以下表为准。文档不包含未证实的“已测试/已修复”结论，未测边界统一见
> [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md)。

## 1. 版本与范围

- **版本**：`0.1.0`，根 `Cargo.toml`、`desktop/src-tauri/Cargo.toml`、`desktop/src-tauri/tauri.conf.json`、
  `web/package.json` 四处一致（断言脚本 `scripts/release/check-versions.sh`）。
- **平台范围**：Arch Linux x86_64 桌面（Tauri 2 + SQLCipher）、Web 客户端（React/TypeScript）、
  自托管同步服务 `crm-server`、备份/容灾 CLI（`crm-backup`/`crm-dr`）。
- **非目标**：Windows/Android 客户端、deb/rpm/AppImage、自动更新、代码签名/公证、多租户 SaaS、
  默认迁移 Postgres、跨机房 HA 自动切换、新业务功能。

## 2. 当前发行状态（R4 完成时）

| 事项 | 当前状态 | 提供单元 |
|---|---|---|
| 版本一致性与断言脚本 | 已提供（`scripts/release/check-versions.sh`） | R1 |
| 变更日志 `CHANGELOG.md` | 已提供（R4 补齐 R2–R4 条目） | R1 / R4 |
| 发行说明、已知限制、第三方声明与 SBOM | 已提供（本目录；第三方声明/SBOM 与 R1 一致） | R1 / R4 |
| 可复现构建脚本与暂存产物（pacman 包、服务端二进制、Web 构建、源码归档、`BUILD-INFO`/`MANIFEST.md`/`SHA256SUMS`） | 已提供；产物在 git 忽略的 `dist/r2/`（干净树构建，25 项校验） | R2 |
| 部署件（`crm-server` systemd 单元、环境模板、同源反向代理示例）与运维文档 `DEPLOY.md` | 已提供 | R3 |
| 安装/升级/回滚文档 `INSTALL.md`/`UPGRADE.md`/`ROLLBACK.md` 与文档一致性校验脚本 | 已提供 | R4 |
| 隔离安装/升级/回滚演练与发行验证证据 | 待做 | R5 |
| 最终发行包组装（`dist/` 下的版本目录）、最终 `v0.1.0` tag 与发布动作 | 待做 | R6 |

R2 在干净树上完成构建并产出 `dist/r2/`（git 忽略，由 `scripts/release.sh` 重建）；R3 完成 `/health` 冒烟、
管理员首启登录与同源 Web 语义模拟；R4 完成本文与 `INSTALL/UPGRADE/ROLLBACK/DEPLOY`、已知限制与文档一致性校验。
真实主机 systemd、真实 nginx/Caddy TLS、真实 S3/SFTP 容灾与隔离安装演练尚未完成（R5 及后续），
现有证据与未测边界以 `release/evidence/r3/SUMMARY.md`、`release/evidence/r4/SUMMARY.md` 与
[`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md) 为准。

## 3. 能力摘要（0.1.0 = S0–S9）

0.1.0 对应已收口的 S0–S8、S8.1–S8.4 与 S9：

- **主数据与销售流程**：客户层级 ≤5 与防环、联系人/商机/合同及明细行/产品/活动/任务/标签；
  5 个状态机与 16 条业务规则（去重、合并与 7 天撤销、赢单校验、提醒/停滞、自动转客户等）。
- **扩展与数据操作**：12 种自定义字段类型、保存视图、服务端搜索、CSV/XLSX 导入预检与分块回滚、
  带掩码的过滤导出、批量操作。
- **分析**：12 项指标、10 张图表、CSV/PNG 导出与下钻。
- **多用户与权限**：用户/团队/角色管理 API 与 UI、记录级 scope、服务端字段掩码、最后管理员保护、
  首登强制改密、失败锁定。
- **同步与冲突**：增量 `change_log` 同步、`change_id` 幂等、`row_version` 乐观锁、字段级不相交合并、
  冲突表与裁决 UI、墓碑、服务端权威身份同步、归属/团队转交与 `rejected(server)` 可见拒绝。
- **桌面端**：Tauri 2 外壳、内嵌本地 axum 服务与 SQLCipher、一人一 profile、离线只读解锁、
  旧库迁移、后台同步循环与手动同步、托盘与首启引导。
- **附件**：SHA-256 内容寻址、4 MiB 分块、单文件上限 200 MB、去重、AES-256-GCM、
  服务端管理 CEK/KEK、admin-only 内部附件。
- **运维与容灾**：15 分钟 WAL 页级增量备份、每日全量快照、S3/SFTP 加密异地快照设计、
  恢复/校验/演练 CLI；30 用户并发压测证据见验收报告 §10.3。

更细的阶段记录见根 [`CHANGELOG.md`](../../CHANGELOG.md)、[`docs/STATUS.md`](../STATUS.md)、
[`s9/STATE.md`](../../s9/STATE.md) 与 [`deliverables/施工与验收报告.md`](../../deliverables/施工与验收报告.md)。

## 4. 安装与运维入口

| 文档 | 内容 |
|---|---|
| [`INSTALL.md`](./INSTALL.md) | Arch x86_64 桌面 pacman 安装/首次登录/密钥；服务端二进制、用户、目录、密钥、env、systemd、迁移、健康检查；Web 同源反代/CORS/HTTPS |
| [`UPGRADE.md`](./UPGRADE.md) | 升级前备份、服务端/桌面/Web 升级步骤、自动迁移 `user_version=6`、升级后验证 |
| [`ROLLBACK.md`](./ROLLBACK.md) | 代码/二进制回退、`crm-backup`/`crm-dr` 恢复、桌面 profile 回滚、验证 |
| [`DEPLOY.md`](./DEPLOY.md) | 部署拓扑、systemd/密钥/环境、同源反代、备份 timer、容灾入口、日志与 R3 未测边界 |

当前可执行路径：在仓库/工作区按 `scripts/release.sh` 产出或取得 R2 暂存产物（`dist/r2/`），按 `INSTALL.md`
安装；R6 会将文档与产物复制进最终发行包。R5 的隔离安装/升级/回滚演练与证据尚未执行，因此不能把
“文档步骤”写成“已在系统上验证”；未测边界见第 6 节与 `KNOWN-LIMITATIONS.md`。仓库开发运行方式见根
`README.md` 的 Quick Start / 快速开始。

## 5. 升级注意

- 升级前先备份数据库、主密钥与恢复码/DR identity；详见 [`UPGRADE.md`](./UPGRADE.md) §1 与
  [`ROLLBACK.md`](./ROLLBACK.md)。当前数据库目标 `PRAGMA user_version = 6`（44 张表），迁移 SQL 内嵌于
  `crm-server` 并在启动时自动执行；`migrations/` 的 `.down.sql` 仅用于测试可逆性，生产回退用备份恢复。
- 旧版（pre-S9）桌面单用户库使用 `CRM_DB` 启动时会触发一次 `LegacyMigrate`，迁移到 `admin` profile；
  迁移前保留备份。该路径的恢复码展示未回归测试（已知限制第 11 条）。
- 本版不包含自动更新机制；升级与回滚步骤见 [`UPGRADE.md`](./UPGRADE.md) 与 [`ROLLBACK.md`](./ROLLBACK.md)。
- 发行版不含默认生产密钥或默认生产密码；生产部署需显式配置密钥来源与 `CRM_ADMIN_PASSWORD`，
  并首登改密（模板与说明见 [`INSTALL.md`](./INSTALL.md) 与 [`DEPLOY.md`](./DEPLOY.md)）。

## 6. 已知限制与未测边界

报告 §10.2 的 17 条未测项逐条列于 [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md)（含状态、原因与影响），
本发行说明不将其改写为 PASS，也不做超出证据的承诺。请在使用/部署前阅读该文件。

## 7. 许可与校验

- 项目自身许可：MIT，见根 [`LICENSE`](../../LICENSE)。
- 第三方依赖与许可元数据：[`THIRD-PARTY-NOTICES.md`](./THIRD-PARTY-NOTICES.md)；
  机器可读依赖清单：[`SBOM.json`](./SBOM.json)（CycloneDX 1.5 JSON，由
  `scripts/release/gen-third-party.py` 离线从 `Cargo.lock`、`desktop/src-tauri/Cargo.lock`、
  `web/pnpm-lock.yaml` 生成为同一批数据源）。
- 当前版本四处一致断言：`bash scripts/release/check-versions.sh`；文档一致性：
  `python3 scripts/release/check-release-docs.py`（正例/反例证据见 `release/evidence/r4/SUMMARY.md`）。
- R2 暂存产物 SHA256 清单在 `dist/r2/SHA256SUMS`（25 项，`cd dist/r2 && sha256sum -c SHA256SUMS`）；
  最终发行包 `SHA256SUMS` 与自校验由 R6 组装时生成，尚未执行。
