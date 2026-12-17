# 已知限制（Known Limitations）

> 适用版本：`0.2.0`（§1 保留 `0.1.0` 发行单元 R1/R4 整理的 17 条原文与当时状态；
> `0.2.0` 的平台客户端变化与新边界见 §5）。
> 本文件逐条照录原文与状态，不改写为 PASS。未测项的原因与影响同时保留，供安装、部署与验收时判断边界。
> 补充的非目标边界见文末；许可与依赖清单见 [`THIRD-PARTY-NOTICES.md`](./THIRD-PARTY-NOTICES.md) 与 [`SBOM.json`](./SBOM.json)。
>
> **明确边界**：`0.1.0` 不交付 Windows/Android 客户端（第 17 条）；`0.2.0` 交付**在线** Windows/Android
> 客户端，但不交付离线本地库/DPAPI（见 §5）；deb/rpm/AppImage、自动更新、代码签名/公证**不做**（第 14 条）。
> R1–R4 的发行工作不改变以下 17 条的状态；任何一项若要改为 PASS，必须提供新的可复现证据并单独更新本文件与报告。

## 1. 报告 §10.2 未测清单（17 条）

| # | 项（§10.2 原文） | 状态（照录） | 原因 | 影响 |
|---|---|---|---|---|
| 1 | S9 真实 S3/MinIO、SFTP 往返 | 未测（原因） | 无 endpoint/凭据/服务；仅内存后端语义与编译门禁 | 异地容灾/加密快照在真实 S3/MinIO 或 SFTP 后端上的往返未验证；内存后端的语义测试不能替代真实后端联调。 |
| 2 | S9 200GB 附件恢复与带宽 | 未测（原因） | `bandwidth` 模式仅公式核算（242.42Mbps 阈值），无真实链路 | 200GB 恢复时长与带宽占用只是公式估算，缺少真实链路实测；容量规划与 RTO 评估需现场验证。 |
| 3 | S9 真实 systemd OnFailure | 未测（原因） | 本地模拟 unit/退出码/journald；无真实主机 | 真实主机上 systemd `OnFailure` 的触发、通知与恢复行为未验证；仅本地模拟了 unit/退出码语义。 |
| 4 | S9 生产库 E19 `action=restore` | 未测（原因） | 恢复只写旁路 JSON/`.dr-restored`，未改恢复库 audit_seq | 生产库恢复不会写入 E19 `action=restore` 审计行；恢复审计依赖旁路 JSON/`.dr-restored` 核对，审计链与业务写入链不一致。 |
| 5 | S9 webhook HMAC | 未测（原因） | 仅 HTTP POST、5s 超时、失败记录；设计 HMAC 未实现 | 外发 webhook 没有 HMAC 签名校验；接收方无法据此验证来源与完整性，重放/伪造防护未实现。 |
| 6 | S9 真实桌面 GTK 解锁/首登与第二实例 | 未测（原因） | 无显示环境自动化；只覆盖环境变量覆盖路径、core 锁子进程、HTTP 契约 | GTK 解锁/首登对话框与第二实例交互未在真实显示环境自动化验证；现有证据来自环境变量覆盖路径、core 锁子进程与 HTTP 契约。 |
| 7 | S9 真实 TCP 双端身份/归属/附件联调 | 未测（原因） | 各单元用 router/DirectTransport 或单端 TCP；桌面端到端未做 | 桌面端↔同步服务端经真实 TCP 的身份、归属与附件端到端联调未完成；单元级 router/DirectTransport 或单端 TCP 覆盖不能替代该联调。 |
| 8 | S9 客户端 200MB 附件/断点/崩溃 | 未测（原因） | 客户端用例用 MemoryTransport；真实 HTTP 200MB e2e 与 kill -9 未跑 | 客户端真实 HTTP 下的 200MB 附件下载、断点续传与崩溃恢复未验证；现有客户端用例基于 MemoryTransport。 |
| 9 | S9 内部附件 UI 查看器 | 未测（原因） | 在线仅内存/base64 IPC 读取，未接 memfd/查看器 | 内部附件没有 UI 查看器；仅通过内存/base64 IPC 读取，管理员查看体验受限。 |
| 10 | S9 用户管理 UI 真实浏览器 | 未测（原因） | jsdom + mock ApiClient；真实浏览器/剪贴板未覆盖 | 用户管理界面仅在 jsdom + mock ApiClient 下验证；真实浏览器渲染、剪贴板等交互未覆盖。 |
| 11 | S9 profile 恢复码路径 | 未测（原因） | profile 启动走 LegacyMigrate；恢复码展示未回归测试 | profile 启动的 LegacyMigrate 路径与恢复码展示未做回归测试；恢复码换机流程的展示环节未得到验证。 |
| 12 | 系统 `/` 的 `pacman -U` | 未测（原因） | sudo 需密码；隔离 root 的真实 pacman 安装/运行/卸载已验 | 系统根 `/` 上的真实 `pacman -U` 安装未执行；已在隔离 root 验证真实 pacman 安装/运行/卸载事务，系统环境安装仍需现场复核。 |
| 13 | Secret Service PAM 登出重登 | 部分 | PAM 首启写入/重启解锁已实测；未重放登出→解锁→登录全流程 | PAM 首启写入与重启解锁已实测，但未重放登出→解锁→登录全流程；长时间多会话与重新登录行为未完全覆盖。 |
| 14 | deb/rpm/AppImage、自动更新、签名 | 不做 | 仅 Arch pacman；其余另立项 | 不提供 deb/rpm/AppImage 安装包，不提供自动更新与代码签名；这些分发形式不在本期发行范围，需另立项。 |
| 15 | 旧版 `.xls`/ODS 导入导出 | 未测（原因） | 只实现 CSV+XLSX；错误回流仍为 CSV | 仅支持 CSV 与 XLSX 导入导出；旧版 `.xls` 与 ODS 不支持，导入错误回流文件仍为 CSV。 |
| 16 | 15min 增量在超大写入/小库的收益 | 部分 | WAL 页镜像，小库段可大于 base；checkpoint/关连接/跨日重建 base；跨大版本不承诺 | 15 分钟 WAL 页级增量在超大写入或小库场景下的存储收益未量化；小库的增量段可能大于 base；跨大版本恢复不承诺；checkpoint/关闭连接/跨日会重建 base。 |
| 17 | Windows/Android 客户端 | 不交付 | 非目标 N6；只留 core 模型位与 sync-v1 协议位 | Windows 与 Android 客户端不交付；仓库中仅保留 core 模型位与 sync-v1 协议位，不能作为可用客户端。 |

## 2. 非目标边界

- **平台**：`0.1.0` 只交付 Arch Linux x86_64 桌面（pacman）与 Web/自托管同步服务；`0.2.0` 增加 Windows/Android
  在线客户端（见 §5）。离线本地库、DPAPI 与移动端后台同步仍不交付。
- **安装包**：只做 Arch pacman；deb、rpm、AppImage、自动更新、代码签名/公证不做（见第 14 条）。
- **部署形态**：单团队自托管；多租户 SaaS、默认迁移 Postgres、跨机房 HA 自动切换不在本期范围。
- **未测项处理**：以上 17 条在 `docs/STATUS.md`、`s9/STATE.md` 与验收报告中保持原状态；本文件不将其改写为 PASS。后续版本若要改变状态，需提供新的可复现证据并单独更新本文件。

## 3. 关联入口

- 原始未测清单：`deliverables/施工与验收报告.md` §10.2（本文件逐条照录）。
- 验收与风险边界：`deliverables/施工与验收报告.md` §11、`docs/STATUS.md`。
- 发行状态与范围：`docs/release/RELEASE-NOTES.md`、`docs/release/README.md`。
- 依赖与许可证：`docs/release/THIRD-PARTY-NOTICES.md`、`docs/release/SBOM.json`。

## 4. 2026-12-17 UI 质量修复增补

> 与 §1 的 17 条历史状态并存；本轮修复不改写历史判断，只记录新增真实验收与仍未覆盖的边界。逐项证据见 `crm-car-ui-remediation/remediation-output/evidence/`。

- **已补真实浏览器验证（不改 §1 状态）**：F1–F11 在真实 Chromium 159/CDP、1440×900/1024×768/390×844 下 15/15 自动断言通过；详见 §1 第 10 条相关的“用户管理 UI 真实浏览器”在本次覆盖到三视口渲染/390 布局，但用户管理的剪贴板、批量操作与全部交互仍未做真实浏览器全量覆盖，原条目的“未测（原因）”性质保留。
- **契约内缺口**：R-001(1) 自定义字段真实 UI（account/opportunity）、R-008(1) viewer 导出禁用+API 403、R-009(3) 候选差异与 override reason、R-011(2) 201 条后台作业进度/失败清单、BR-07 逐字段冲突 UI，均在临时库真实数据下验证；证据与范围见修复工作区报告。
- **仍未覆盖**：真实移动浏览器、Tauri 桌面端回归、en-US 全量翻译、无权限角色全矩阵、超大规模数据分页；不属于本轮修复范围，不因此改写为 PASS。
- **数据边界**：本轮所有运行使用 `/tmp` 临时库并显式设置 `CRM_DB`/`CRM_KEY_HEX`/`CRM_BIND`，产品 `data/crm-server.db*` 的 sha256 前后一致；该文件不宣称恢复或清理产品库。

## 5. 0.2.0 平台客户端增补（2026-12-17）

- **已交付（在线）**：Windows x64 NSIS 安装包 `CRM-Car_<version>_x64-setup.exe` 与 Android
  universal APK `CRM-Car_<version>_universal.apk`；两者复用 Web 前端并连接自托管 `crm-server`，
  登录页可配置服务器地址。架构、构建与使用见 [`PLATFORM-CLIENTS.md`](./PLATFORM-CLIENTS.md)。
- **Windows 未测（原因）**：在 Linux 上用 `cargo-xwin` 交叉编译并生成 NSIS 安装包，但没有
  Windows 主机/显示环境执行安装、WebView2 加载或登录流程；不能把“已生成 PE/安装包”写成
  “已在 Windows 上运行验证”。
- **Android 已测范围**：在 Android API 37 x86_64 模拟器上验证安装、登录页、服务器地址输入、
  登录与改密流程；真实 ARM 真机、Android 24–36 兼容路径与厂商 WebView 差异未测。
- **导出路径**：Android 导出按钮依赖已保存视图；导出命令的完整 UI 文件落盘未单独实测。
- **签名**：Windows 安装包未签名（跳过 Authenticode）；Android APK 使用本机发布密钥签名
  （v2/v3），私钥不入库，未上架 Google Play，未做 Play App Signing。
- **能力边界**：Windows/Android 在线客户端没有本地 SQLCipher、离线 profile、Windows DPAPI、
  后台同步、系统托盘或自动更新；完整离线能力仍只在 Linux 桌面端。它们不能替代对
  R-013 本机离线加密和 S9 多 profile 的验收结论。
- **权限与环境**：Android 17 起需要 `ACCESS_LOCAL_NETWORK` 运行时权限，客户端启动时请求；
  服务端继续按 CORS 白名单裁决浏览器/WebView 来源，可用 `CRM_CORS_ORIGINS` 追加部署来源。
