# CRM-Car 0.1.0 发行说明（Release Notes）

> 版本：`0.1.0` · 发行单元 R1 初版（版本与分发元数据）
>
> 本文件是 0.1.0 发行说明的当前版本。发行包尚未在本单元构建；各交付件按 R2–R6 依次补齐，
> 状态以下表为准。文档不包含未证实的“已测试/已修复”结论，未测边界统一见
> [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md)。

## 1. 版本与范围

- **版本**：`0.1.0`，根 `Cargo.toml`、`desktop/src-tauri/Cargo.toml`、`desktop/src-tauri/tauri.conf.json`、
  `web/package.json` 四处一致（断言脚本 `scripts/release/check-versions.sh`）。
- **平台范围**：Arch Linux x86_64 桌面（Tauri 2 + SQLCipher）、Web 客户端（React/TypeScript）、
  自托管同步服务 `crm-server`、备份/容灾 CLI（`crm-backup`/`crm-dr`）。
- **非目标**：Windows/Android 客户端、deb/rpm/AppImage、自动更新、代码签名/公证、多租户 SaaS、
  默认迁移 Postgres、跨机房 HA 自动切换、新业务功能。

## 2. 当前发行状态（R1 完成时）

| 事项 | 当前状态 | 提供单元 |
|---|---|---|
| 版本一致性与断言脚本 | 已提供（`scripts/release/check-versions.sh`） | R1 |
| 变更日志 `CHANGELOG.md` | 已提供 | R1 |
| 发行说明、已知限制、第三方声明与 SBOM | 已提供（本目录） | R1 |
| 可复现构建脚本与发行产物（pacman 包、服务端二进制、Web 构建、源码归档） | 本单元不提供；由 R2 产出 | R2 |
| 部署件（systemd 单元、环境模板、反向代理示例）与运维文档 | 本单元不提供；由 R3 产出 | R3 |
| `INSTALL.md`、`UPGRADE.md`、`ROLLBACK.md`、`DEPLOY.md` | 本单元不提供；由 R3/R4 产出 | R3 / R4 |
| 隔离安装/升级/回滚演练与发行验证证据 | 本单元不提供；由 R5 执行 | R5 |
| 发行包组装、SHA256SUMS、源码归档、`v0.1.0` tag 与发布动作 | 本单元不提供；由 R6 执行 | R6 |

发行构建/发布尚未发生；`dist/` 为 git 忽略目录，R2 起才在其中生成发行产物。当前可从仓库复跑的
基础校验命令见 `docs/STATUS.md` 与 `release/scripts/full-gate.sh`。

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

## 4. 安装入口

本单元（R1）不提供安装步骤，也不提供发行包。安装/部署/升级/回滚文档将由 R3/R4 提供并随 R6 发行包复制；
发行包构建与安装演练分别由 R2/R5 完成。当前仅可按仓库开发流程运行（见根 `README.md` 的 Quick Start / 快速开始）。

## 5. 升级注意

- 升级前先备份数据库与密钥/恢复码；当前数据库 `PRAGMA user_version = 6`，迁移可逆。
- 旧版（pre-S9）数据库使用 `CRM_DB` 启动时会触发一次 `LegacyMigrate`，迁移到 `admin` profile；
  迁移前保留备份。
- 本版不包含自动更新机制；升级与回滚步骤由 R4 的 `UPGRADE.md` / `ROLLBACK.md` 给出。
- 发行版不含默认生产密钥或默认生产密码；生产部署需显式配置密钥来源与 `CRM_ADMIN_PASSWORD`，
  并首登改密（部署模板由 R3 提供）。

## 6. 已知限制与未测边界

报告 §10.2 的 17 条未测项逐条列于 [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md)（含状态、原因与影响），
本发行说明不将其改写为 PASS，也不做超出证据的承诺。请在使用/部署前阅读该文件。

## 7. 许可以与校验

- 项目自身许可：MIT，见根 [`LICENSE`](../../LICENSE)。
- 第三方依赖与许可元数据：[`THIRD-PARTY-NOTICES.md`](./THIRD-PARTY-NOTICES.md)；
  机器可读依赖清单：[`SBOM.json`](./SBOM.json)（CycloneDX 1.5 JSON，由
  `scripts/release/gen-third-party.py` 离线从 `Cargo.lock`、`desktop/src-tauri/Cargo.lock`、
  `web/pnpm-lock.yaml` 生成为同一批数据源）。
- 发行文件 SHA256 清单（`SHA256SUMS`）与自校验：本单元不提供，由 R6 随发行包生成。
