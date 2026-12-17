# Changelog

本项目变更日志遵循“阶段收口即记录”的约定。版本号与八处版本字段（根 Cargo、`desktop/`、`windows/`、`android/` 的 Cargo 与 tauri 配置、`web/package.json`）保持一致。

## [0.2.0] - 2026-12-17

对应 `fix/ui-quality-remediation` 与 Windows/Android 在线客户端平台阶段（基线 `s9` / `v0.1.0`）。

### Added

- **Windows 在线客户端**：`windows/src-tauri/` Tauri 2 外壳，复用 `web/dist`，登录页填写自托管服务器地址；
  NSIS 安装包 `CRM-Car_0.2.0_x64-setup.exe`。导出使用原生保存对话框；支持 `CRM_EXPORT_DIR` 自动化路径。
- **Android 在线客户端**：`android/src-tauri/` Tauri 2 mobile 工程（含 `gen/android`），复用同一前端；
  universal APK（arm64-v8a + x86_64）；Android 17+ 请求 `ACCESS_LOCAL_NETWORK` 运行时权限；
  导出优先公共下载目录/回退应用数据目录。
- **服务端 CORS**：允许 `tauri://localhost`、`http(s)://tauri.localhost` 与本地开发源；可用
  `CRM_CORS_ORIGINS` 追加来源。
- **构建与发行**：`scripts/release-clients.sh`；`scripts/release.sh` 与
  `scripts/release/assemble-release.sh` 纳入 Windows/Android 产物；版本断言扩展为八处。
- **UI 质量修复**：390 宽度响应式、加载/错误/空态、表单校验、详情业务字段呈现、无障碍标签、
  登录表单 Enter、对比度、商机列语义与合同入口；R-017 文案资源化、BR-07 逐字段冲突 UI、
  R-001 自定义字段 UI、R-008 viewer 导出禁用、R-009 候选差异与 override reason、R-011 201 条批量作业。
- **修复**：旧版本本地 profile 迁移先补齐迁移再校验；无服务端 profile 解锁保持可写；
  新增 `server/examples/demo_seed.rs` 演示数据工具。

### Changed

- 版本号提升至 `0.2.0`，八处版本字段（根 Cargo、`desktop/`、`windows/`、`android/` 的 Cargo 与 tauri 配置、
  web/package.json）一致；桌面与客户端共用同一 `web/dist`。
- `web/index.html` CSP 的 `connect-src` 允许 `http:`/`https:`，以支持在线客户端连接任意自托管服务器。
- 发行包结构与文档索引加入 Windows/Android 产物与 `docs/release/PLATFORM-CLIENTS.md`。

### Upgrade notes

- 服务端/桌面数据库结构不变（`user_version = 6`，44 张表）；升级前仍须备份。
- Windows/Android 在线客户端无本地数据库；Android 覆盖安装需使用同一签名密钥。
- Windows 安装包未签名；Android APK 使用本机发布密钥签名（非 Play 上架）；Windows 客户端未在真实
  Windows 主机运行，Android 仅 API 37 x86_64 模拟器验证。

## [0.1.0] - 2026-12

初版发行元数据版本：对应已收口的 **S0–S8、S8.1–S8.4、S9**（tag `s9`）；本次 R1 补齐发行层元数据，
不改变业务逻辑。完整验收矩阵、命令与证据见
[`deliverables/施工与验收报告.md`](./deliverables/施工与验收报告.md) 与 [`docs/STATUS.md`](./docs/STATUS.md)。

### Added

- **S0–S1 基础**：monorepo（`core/`、`desktop/`、`web/`、`server/`、`migrations/`）、6 个端口、
  ULID/时间/金额基础类型、错误码、日志、迁移框架与可复现门禁。
- **S2 数据**：22 张业务实体表与支撑表（当前 44 表、`PRAGMA user_version = 6`）、公共列、
  条件唯一索引、只追加触发器、SQLCipher AES-256 页加密与可逆迁移。
- **S3 同步**：设备注册、`push`/`pull`、`since`/`seq` 游标、`row_version` 乐观锁、
  `base_fields` 字段级不相交合并、`conflict` 表与裁决、墓碑、字段裁剪与 `change_id` 幂等。
- **S4 横切**：统一写入链 `M7 鉴权 → M10 审计（同事务）→ M11 缓存失效`、RBAC/记录 scope、
  字段掩码、只追加审计、登录/会话/令牌绑定与锁定策略。
- **S5–S6 业务**：客户层级 ≤5 与防环、客户/商机/合同/任务状态机、合同明细行合计校验、
  去重（BR-01）、合并与 7 天撤销（BR-02）、提醒（BR-03）、停滞（BR-04）、自动转客户（BR-05）、
  赢单校验（BR-06）等 16 条业务规则。
- **S7 扩展治理**：12 种自定义字段类型、保存视图（私有/团队/所有）、服务端搜索、
  附件 blob 去重与 200 MB 上限、CSV/XLSX 导入预检/分块回滚、带掩码的过滤导出、批量操作。
- **S8 分析验收**：12 项指标（M-01…M-12）、10 张图表（C-01…C-10）、CSV/PNG 导出与下钻、
  指标缓存失效、备份恢复演练与六项 P95 验收。
- **S8.1–S8.4 补丁**：XLSX 导入导出；Clock 注入、密钥来源（0600/0400）、备份调度、真实 Chromium PNG 与 Tauri 窗口；
  桌面内嵌 axum + SQLCipher、本地 profile 与离线只读；导出落盘、DiskFiles 附件、pacman 包、托盘、首启引导；
  本地库 ↔ 远端 server 自动同步；15 分钟 WAL 页级增量备份（base + 后缀段）。
- **S9 多用户与运行边界**：用户管理 API/UI、团队与角色、`self/team/team_tree/all` scope、
  服务端字段掩码与最后管理员保护；身份同步；桌面多 profile；附件服务端/客户端分块同步（200 MB、4 MiB 分块、TTL 24h）；
  归属/团队转交与 `rejected(server)` 可见拒绝；30 用户并发压测；S3/SFTP 加密异地快照设计与 `crm-dr` 容灾 CLI。
- **发行元数据（R1）**：四处版本一致性断言脚本（`scripts/release/check-versions.sh`）；
  本 `CHANGELOG.md`；`docs/release/` 下的发行说明、已知限制、第三方声明与 SBOM；
  README 发行段与文档索引；根 `.gitignore` 增加 `/dist/`。
- **可复现构建（R2）**：`scripts/release.sh` 从干净工作树一条命令重建 Web、服务端（含 `crm-dr`）、
  桌面 pacman 包与源码归档，产物暂存于 git 忽略的 `dist/r2/`（含 `BUILD-INFO`、`MANIFEST.md`、
  `SHA256SUMS` 25 项）；失败即非 0 并输出原因（脏工作树、缺工具、缺产物、版本不符等反例已验证）。
- **部署件与运维（R3）**：`scripts/systemd/crm-server.service`（非 root、`LoadCredential`、最小加固）、
  `scripts/systemd/crm-server.env.example`（无真实密钥/默认口令）、`scripts/proxy/`（nginx/Caddy 同源反代、
  `runtime-config.js`、`install-web.sh`）与 `docs/release/DEPLOY.md`；`/health` 冒烟、首启管理员登录、
  0644 密钥拒绝反例与同源运行期注入验证。
- **发行文档与声明（R4）**：`docs/release/INSTALL.md`、`UPGRADE.md`、`ROLLBACK.md`（桌面/服务端/Web 安装、
  升级、回滚与恢复）；`DEPLOY.md` 统稿并保留 R3 未测边界；`RELEASE-NOTES.md`、`KNOWN-LIMITATIONS.md`、
  `THIRD-PARTY-NOTICES.md`、`SBOM.json` 与 README 中英文发行索引更新；新增只读文档一致性校验
  `scripts/release/check-release-docs.py`（路径/互链/环境变量/版本/占位符/绝对路径；正例与反例证据在
  `release/evidence/r4/`）。
- **验证与安装演练（R5）**：新增可复现演练入口 `scripts/release-verify.sh`（`all|install|smoke|checksums|scan`）；
  隔离可写 root 的真实 `pacman -U`/运行/`pacman -R`、安装路径 `crm-desktop` 首登与 `/health` 200、托盘注册、
  服务端 `/health`/首登/`/auth/me` 冒烟、`crm-backup` tick/verify、`SHA256SUMS` 正反例与发行包扫描；
  经用户授权的 R5F 修复后（`desktop/src-tauri/src/lib.rs` 桌面注册设备平台改为 `linux`）干净树重建通过，
  证据在 `release/evidence/r5/`。
- **组装与发布（R6）**：新增 `scripts/release/assemble-release.sh`（`assemble`/`--verify`/`--dry-run`；
  校验暂存产物基线 HEAD 与干净树、复制产物/部署件/文档、生成包内 `README.md`/`MANIFEST.md`/`SHA256SUMS`，
  并做 `sha256sum -c`、MANIFEST 自洽、禁带项/私钥特征扫描与解包 pacman/源码归档扫描）；干净树重建新 HEAD
  产物后组装 git 忽略的 `dist/crm-car-v0.1.0/`（48 项校验、篡改 1 字节反例 exit 1）；文档 `dist/r2`
  命令路径更新为最终发行包；annotated tag `v0.1.0`；2026-12-15 获用户授权后已推送 `master` 与发行
  标签（`rel.r0`…`rel.r5`、`v0.1.0`），GitHub Release v0.1.0 已发布并上传资产。证据在 `release/evidence/r6/`。

### Changed

- 版本保持 `0.1.0` 且四处一致（根 `Cargo.toml`、`desktop/src-tauri/Cargo.toml`、
  `desktop/src-tauri/tauri.conf.json`、`web/package.json`）；R1 未改动版本号，
  新增版本一致性断言脚本。
- 依赖声明与许可元数据由 `Cargo.lock`、`desktop/src-tauri/Cargo.lock`、`web/pnpm-lock.yaml` 离线生成；
  本版未引入新业务依赖。
- 发行构建暂存产物位于 git 忽略的 `dist/r2/`，最终发行包组装在 `dist/crm-car-v0.1.0/`（两者均按
  `release/design/RELEASE-LAYOUT.md` 组织）；`docs/release/DEPLOY.md` 在 R3 事实基础上
  补齐与 `INSTALL.md`/`UPGRADE.md`/`ROLLBACK.md` 的交叉引用，未删改 R3 未测声明。

### Upgrade notes

- 升级前先备份数据库、主密钥与恢复码/DR identity；数据库迁移目标 `user_version = 6`（44 张表，
  启动时自动执行）。`migrations/` 的 `.down.sql` 用于测试可逆性，生产回退用备份恢复，详见
  [`docs/release/UPGRADE.md`](./docs/release/UPGRADE.md) 与 [`docs/release/ROLLBACK.md`](./docs/release/ROLLBACK.md)。
- 旧版（pre-S9）数据库以 `CRM_DB` 启动时触发一次 `LegacyMigrate` 到 `admin` profile；迁移前保留备份。
- 生产部署不得复用开发密钥/默认管理员密码；显式配置密钥来源（`CRM_KEY_FILE`/systemd 凭据）与
  `CRM_ADMIN_PASSWORD`，并首登改密；安装步骤见 [`docs/release/INSTALL.md`](./docs/release/INSTALL.md)。
- 本版不包含自动更新；最终发行包 `dist/crm-car-v0.1.0/` 与发行级 `SHA256SUMS`（48 项）已由 R6 组装并
  自校验，R5 隔离安装/演练与 R6 组装均已完成；`master` 与发行标签（`rel.r0`…`rel.r5`、`v0.1.0`）已
  推送至 GitHub，GitHub Release v0.1.0 已发布并上传资产，不伪造发布 URL。

### Known limitations

- 已知限制与未测边界见 [`docs/release/KNOWN-LIMITATIONS.md`](./docs/release/KNOWN-LIMITATIONS.md)：
  逐条保留 `deliverables/施工与验收报告.md` §10.2 的 17 条未测项（未测/部分/不做/不交付），不改写为 PASS。
- 非目标：Windows/Android 客户端、deb/rpm/AppImage、自动更新、代码签名/公证、多租户 SaaS、默认迁移 Postgres、
  HA 自动切换、新业务功能。
- 第三方依赖与许可证见 [`docs/release/THIRD-PARTY-NOTICES.md`](./docs/release/THIRD-PARTY-NOTICES.md)
  与 [`docs/release/SBOM.json`](./docs/release/SBOM.json)；本地缺少许可元数据的条目如实标记
  `UNKNOWN（本地无 license 元数据）`。

### Security

- 沿用既有安全边界：SQLCipher AES-256 页加密、附件 AES-256-GCM、Argon2id 口令哈希、
  服务端权限裁剪与只追加审计；无新增加密算法或密钥策略变更。
