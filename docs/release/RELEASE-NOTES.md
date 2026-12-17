# CRM-Car 0.2.0 发行说明（Release Notes）

> 版本：`0.2.0`。本版本在 `0.1.0`（Arch Linux 桌面、Web、自托管同步服务、备份与容灾）基础上，
> 增加 Windows x64 与 Android **在线客户端**，并纳入 2026-12-17 的 UI 质量修复。
> 未测边界见 [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md)，客户端细节见
> [`PLATFORM-CLIENTS.md`](./PLATFORM-CLIENTS.md)。

## 1. 版本与范围

- **版本**：`0.2.0`，根 `Cargo.toml`、`desktop/`、`windows/`、`android/` 的 Cargo/tauri 配置与
  `web/package.json` 八处一致（断言脚本 `scripts/release/check-versions.sh`）。
- **平台范围**：
  - Arch Linux x86_64 桌面（Tauri 2 + 内嵌本地服务 + SQLCipher，本地优先/离线）；
  - React/TypeScript Web 与自托管同步服务 `crm-server`；
  - Windows x64 在线客户端（Tauri 2 + NSIS 安装包）；
  - Android 在线客户端（Tauri 2 + universal APK，arm64-v8a 与 x86_64）。
- **0.2.0 新增**：
  - Windows/Android 在线客户端：复用 `web/dist`，登录页可填写自托管服务器地址，连接 `crm-server`；
  - 客户端导出落盘：Windows 原生保存对话框，Android 优先下载目录/回退应用数据目录；
  - 服务端 CORS 支持 Tauri WebView 来源，并支持 `CRM_CORS_ORIGINS` 追加来源；
  - Android 17+ 的 `ACCESS_LOCAL_NETWORK` 运行时权限请求；
  - 2026-12-17 UI 质量修复（390 响应式、加载/错误/空态、表单校验、无障碍标签、登录表单、
    对比度、商机/合同入口、R-017 文案资源化、BR-07 逐字段冲突 UI、R-001/008/009/011 契约缺口）；
  - 旧版本本地 profile 迁移与无服务端 profile 的可写解锁修复。
- **非目标**：Windows/Android 离线本地库、Windows DPAPI、移动端后台同步/推送、iOS、Google Play 上架、
  Windows/Android 代码签名与自动更新、deb/rpm/AppImage、2FA/SSO、邮件找回、HA 自动切换、
  多租户 SaaS、默认迁移 Postgres。

## 2. 当前发行状态

| 事项 | 当前状态 |
|---|---|
| 版本一致性与断言脚本 | 已提供（八处一致，`scripts/release/check-versions.sh`） |
| 变更日志与发行文档 | 已更新 `CHANGELOG.md`、`docs/release/`（含 `PLATFORM-CLIENTS.md`） |
| 可复现构建（`scripts/release.sh`） | 构建 Web、服务端、Arch pacman 包、Windows NSIS、Android APK 并暂存到 `dist/r2/` |
| 最终发行包（`scripts/release/assemble-release.sh`） | 组装 `dist/crm-car-v0.2.0/`，含 `MANIFEST.md`、`SHA256SUMS`、客户端与自校验 |
| Windows 客户端 | `dist/crm-car-v0.2.0/windows/x86_64/CRM-Car_0.2.0_x64-setup.exe`，交叉编译、未签名、未在 Windows 主机运行 |
| Android 客户端 | `dist/crm-car-v0.2.0/android/CRM-Car_0.2.0_universal.apk`，v2/v3 签名，API 37 x86_64 模拟器验证登录/改密 |
| Arch 桌面 / 服务端 / Web | 沿用 0.1.0 的 S0–S9 能力与发行验证，无数据库结构变更（`user_version = 6`） |
| 最终 tag 与远端发布 | `v0.2.0`；推送与 GitHub Release 以仓库 tag/Release 页面为准（组装脚本不执行 push） |

## 3. 能力摘要（0.1.0 继承 + 0.2.0）

- **主数据与流程**：客户层级 ≤5 防环、联系人、商机、合同与明细行、产品、活动、任务、标签；
  5 套状态机与 16 条业务规则；去重、合并/撤销、赢单校验、提醒、停滞、自动转客户、批量操作。
- **扩展与分析**：12 种自定义字段、保存视图、服务端搜索、CSV/XLSX 导入预检/分块回滚、
  带掩码导出、12 项指标与 10 张图表、CSV/PNG 导出与下钻。
- **多用户与安全**：角色/scope、服务端字段掩码、只追加审计、首登改密、失败锁定、最后管理员保护、
  SQLCipher AES-256 与 AES-256-GCM 附件、桌面 profile 与恢复码。
- **同步与运维**：增量同步、`change_id` 幂等、`row_version` 乐观锁、字段级合并、冲突裁决、
  墓碑、身份同步、归属转交与可见拒绝；30 用户并发、S3/SFTP 容灾 CLI、WAL 页级增量备份。
- **客户端**：Linux 桌面本地优先；Windows/Android 复用 Web 界面并连接自托管服务。

## 4. 安装与运维入口

| 文档 | 内容 |
|---|---|
| [`INSTALL.md`](./INSTALL.md) | Arch 桌面、Windows/Android 在线客户端、服务端、Web 同源反代/TLS |
| [`PLATFORM-CLIENTS.md`](./PLATFORM-CLIENTS.md) | Windows/Android 架构、CORS、构建前置、安装与边界 |
| [`UPGRADE.md`](./UPGRADE.md) | 备份先行、0.1.0→0.2.0 升级、数据库 `user_version=6`、客户端升级 |
| [`ROLLBACK.md`](./ROLLBACK.md) | 二进制/代码回退、`crm-backup`/`crm-dr` 恢复、桌面 profile 回滚 |
| [`DEPLOY.md`](./DEPLOY.md) | systemd、密钥、同源反代、备份 timer、容灾入口与未测边界 |

发行包根目录执行 `sha256sum -c SHA256SUMS` 校验全部文件。Windows 安装包为
`dist/crm-car-v0.2.0/windows/x86_64/CRM-Car_0.2.0_x64-setup.exe`，Android 安装包为
`dist/crm-car-v0.2.0/android/CRM-Car_0.2.0_universal.apk`；其余 Arch/服务端/Web/源码路径见包内 `README.md` 与
`MANIFEST.md`。

## 5. 升级注意

- 升级前备份数据库、主密钥与恢复码/DR identity；0.1.0→0.2.0 服务端与桌面数据库结构不变，
  目标仍为 `PRAGMA user_version = 6`（44 张表）。
- Windows/Android 在线客户端无本地数据库；使用新安装包覆盖安装，Android 需保持相同签名密钥，
  否则先卸载旧版。客户端服务器地址保存在本机 localStorage，不保存 token。
- 服务端若需允许新的客户端来源，设置逗号分隔的 `CRM_CORS_ORIGINS` 并重启；默认已包含 Tauri
  WebView 来源与本地开发源。生产建议客户端经可信 HTTPS 反向代理访问。
- 旧版（pre-S9）桌面单用户库通过 `CRM_DB` 启动触发一次 `LegacyMigrate`；迁移前保留备份。
- 本版本不提供自动更新；安装/升级步骤见 [`UPGRADE.md`](./UPGRADE.md)。

## 6. 已知限制与未测边界

`KNOWN-LIMITATIONS.md` §1 保留 0.1.0 的 17 条未测清单，§5 记录 0.2.0 客户端增补，包括：
Windows 客户端未在真实 Windows 主机运行；Android 仅在 API 37 x86_64 模拟器验证；Windows 安装包未签名；
Android 使用本机发布密钥且未上架应用商店；Windows/Android 无离线本地库/DPAPI；真实 S3/MinIO/SFTP、
真实 systemd/nginx/Caddy/TLS、200GB 恢复带宽等仍未测。未测不等于通过，部署前请阅读该文件。

## 7. 许可与校验

- 项目自身许可：MIT，见根 [`LICENSE`](../../LICENSE)。
- 第三方依赖与许可证：[`THIRD-PARTY-NOTICES.md`](./THIRD-PARTY-NOTICES.md)；机器可读清单：
  [`SBOM.json`](./SBOM.json)。
- 版本断言：`bash scripts/release/check-versions.sh`；文档一致性：
  `python3 scripts/release/check-release-docs.py`；最终发行包自校验：
  `bash scripts/release/assemble-release.sh --verify dist/crm-car-v0.2.0`。
- 复现构建：`bash scripts/release.sh`（干净树；客户端工具链与 Android 签名变量见
  [`PLATFORM-CLIENTS.md`](./PLATFORM-CLIENTS.md)）→ `bash scripts/release/assemble-release.sh`。

## 8. 发布状态（远端）

- 本地发行包 `dist/crm-car-v0.2.0/` 由 `scripts/release.sh` 与
  `scripts/release/assemble-release.sh` 组装并自校验，git 忽略 `dist/`。
- 2026-12-17 已推送 `master`、`fix/ui-quality-remediation`、`feat/platform-clients` 与 annotated tag
  `v0.2.0`（指向 `0d7d01f7d1e59e613abd7c8ad3800875a9db0fe5`）；GitHub Release
  <https://github.com/cloudy-wong/crm-car/releases/tag/v0.2.0> 已发布 6 项资产：`crm-car-v0.2.0.tar.gz`、
  `CRM-Car_0.2.0_x64-setup.exe`、`CRM-Car_0.2.0_universal.apk`、`crm-car-bin-0.2.0-1-x86_64.pkg.tar.zst`、
  `crm-car-0.2.0-src.tar.gz`、`crm-car-v0.2.0-assets.sha256`。
- 上一版本 `v0.1.0` 的发行记录与其资产保留在 GitHub Release `v0.1.0` 与 git 历史中。
