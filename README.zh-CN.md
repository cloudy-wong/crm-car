<a name="readme-top"></a>

<div align="center">
  <h1 align="center">CRM-Car</h1>
  <p align="center"><strong>面向 5–30 人销售团队的本地优先 B2B CRM</strong></p>
  <p align="center">Arch Linux 桌面端 · Web 端 · 自托管同步服务</p>
</div>

<div align="center">
  <a href="https://github.com/cloudy-wong/crm-car/blob/master/LICENSE"><img src="https://img.shields.io/github/license/cloudy-wong/crm-car?style=for-the-badge&color=blue" alt="MIT License"></a>
  <a href="https://github.com/cloudy-wong/crm-car/stargazers"><img src="https://img.shields.io/github/stars/cloudy-wong/crm-car?style=for-the-badge&color=blue" alt="GitHub stars"></a>
  <img src="https://img.shields.io/badge/status-v0.1.0%20released-brightgreen?style=for-the-badge" alt="状态：v0.1.0 已发布">
  <img src="https://img.shields.io/badge/tests-316%20%2B%2030%20%2B%208%20passed-brightgreen?style=for-the-badge" alt="测试通过">
  <br/>
  <img src="https://img.shields.io/badge/platform-Arch%20Linux-1793D1?style=for-the-badge&logo=archlinux&logoColor=white" alt="平台：Arch Linux">
  <img src="https://img.shields.io/badge/Rust-1.85%2B-orange?style=for-the-badge&logo=rust&logoColor=white" alt="Rust 1.85+">
  <img src="https://img.shields.io/badge/Tauri-2-24C8DB?style=for-the-badge&logo=tauri&logoColor=white" alt="Tauri 2">
  <img src="https://img.shields.io/badge/React-18-61DAFB?style=for-the-badge&logo=react&logoColor=black" alt="React 18">
  <br/>
  <img src="https://img.shields.io/badge/SQLCipher-AES--256-4B8BBE?style=for-the-badge" alt="SQLCipher AES-256">
  <img src="https://img.shields.io/badge/sync-incremental%20%2B%20field--level-2F6FED?style=for-the-badge" alt="增量同步">
  <img src="https://img.shields.io/badge/attachments-SHA--256%20%2B%20AES--256--GCM-2F6FED?style=for-the-badge" alt="加密附件">
  <hr>
</div>

[English](./README.md) | **简体中文**

CRM-Car 是一套**自托管、本地优先**的 B2B 客户关系管理系统，面向 **5–30 人的销售团队**。它由三部分组成：Arch Linux 桌面端（Tauri 2 + SQLCipher）、React/TypeScript Web 端，以及自托管 Rust 同步服务。三者共用同一套领域模型、同一套迁移脚本和同一套由服务端裁决的业务规则。

你可以用它管理**客户、联系人、商机、合同与明细行、产品、活动、任务和标签**；在 **5 套状态机**上执行 **16 条业务规则**；用 **12 种自定义字段类型**和保存视图扩展数据模型；导入/导出 CSV 与 XLSX；查看 **12 个销售指标和 10 张图表**；并通过角色/数据范围权限、字段级掩码、只追加审计和可裁决冲突的同步进行多人协作。桌面端数据保存在本地加密数据库中，可离线访问。

> [!IMPORTANT]
> 这是一个**已验收的交付物**，不是演示原型。范围、验收矩阵、证据与已知缺口记录在[施工与验收报告](./deliverables/施工与验收报告.md)、[STATUS](./docs/STATUS.md) 和 [S9 状态](./s9/STATE.md) 中。当前状态：**v0.1.0 已发布**（tag [`v0.1.0`](https://github.com/cloudy-wong/crm-car/tree/v0.1.0)；S9 已于 tag `s9` 交付），全量门禁通过，R-001…R-018 验收矩阵完整。

<p align="center">
  <img src="./deliverables/evidence/png/chart-export.png" alt="图表导出示例" width="640">
  <br/>
  <sub>内置分析模块导出的 PNG 图表示例。</sub>
</p>

## 📸 界面截图

<p align="center">
  <img src="./docs/images/crm-car-customer-detail.png" alt="CRM-Car 客户详情界面" width="820">
  <br/>
  <sub>客户详情：列表、可编辑字段与附件（Arch Linux 桌面端运行，演示数据）。</sub>
</p>

| 客户列表 | 同步冲突裁决 |
|:---:|:---:|
| ![CRM-Car 客户列表](./docs/images/crm-car-customer-list.png) | ![CRM-Car 同步冲突裁决](./docs/images/crm-car-sync-conflict.png) |
| 客户列表、筛选与保存视图 | 服务端/本地冲突裁决界面 |

## ⚡ 快速开始

CRM-Car 在 **Arch Linux** 上开发与验证。前置条件：

- Rust 1.85 及以上，以及 C 工具链（SQLCipher 与 OpenSSL 通过 `rusqlite` 的 vendored 特性编译）
- Node.js 20 及以上与 pnpm
- Python 3（仓库脚本与门禁使用）
- 桌面端另需 GTK、WebKitGTK 2.54+ 和 libsecret

### Web 端 + 同步服务

```bash
pnpm --dir web install
bash scripts/dev.sh
```

- Web 界面：<http://localhost:5173>
- 同步服务：<http://127.0.0.1:8787>
- 首次登录账号为 `admin` / `AdminPassw0rd!`，**登录后强制改密**。可以用 `CRM_ADMIN_PASSWORD` 指定初始密码。
- `scripts/dev.sh` 使用固定的开发密钥和 `data/crm-server.db`。生产环境不要沿用这套配置：请设置 `CRM_KEY_FILE`（权限 0600/0400）或 systemd 凭据，并显式配置 `CRM_ADMIN_PASSWORD`、`CRM_DB`、`CRM_BIND`。
- 远程部署时把服务放在同源反向代理后面。默认绑定 `127.0.0.1:8787`，CORS 只允许本地 `http://localhost:5173` / `https://localhost:5173` 源，因此开发时请通过 `localhost` 访问界面（不要用 `127.0.0.1`）。

### 桌面端

```bash
pnpm --dir web build
(cd desktop/src-tauri && cargo build)
./desktop/src-tauri/target/debug/crm-desktop
```

先启动同步服务。首次启动时桌面端会要求填写**同步服务地址**、CRM 登录账号和**本地 profile 解锁密码**；之后启动只需本地解锁。每个用户在 `$XDG_DATA_HOME/crm-car/profiles/<ulid>`（默认 `~/.local/share/crm-car`）下拥有独立的 profile 目录、SQLCipher 密钥、设备 token 与同步游标。一个进程同一时间只能激活一个 profile，切换账号需先退出。

**离线解锁为只读**，直到 profile 能与服务端刷新。冲突和服务端拒绝不会被静默丢弃，而是保存下来并在 UI 中呈现，供用户裁决或处理。

> [!NOTE]
> 首次启动时如果通过 `CRM_DB` 指向旧的单用户数据库，会触发一次 `LegacyMigrate`，把旧库迁入 `admin` profile。迁移前请先备份。

### 造数

```bash
# 小型开发数据集
bash scripts/seed.sh --accounts 3000 --contacts 3000 --opps 3000 --activities 3000

# 完整性能数据集（耗时较长）
bash scripts/seed.sh --accounts 100000 --contacts 200000 --opps 300000 --activities 200000
```

### 打包 Arch Linux 安装包

桌面端以 pacman 包（`crm-car-bin`）分发。已验证的 `tauri build --bundles pacman`、`makepkg` 以及在隔离 root 中安装/卸载的命令见 [STATUS](./docs/STATUS.md) 与[施工与验收报告](./deliverables/施工与验收报告.md) §8.4。

## ✨ 功能特性

| 领域 | 能力 |
|---|---|
| **主数据** | 客户（层级 ≤5、移动时防环）、联系人（每个客户仅一个主联系人）、商机（S0–S3 / W / L）、合同与明细行（合计容差 0.01 元）、产品、活动、任务、标签。 |
| **销售流程** | 5 套状态机与 16 条业务规则：四类键去重（名称/域名/税号/手机+相似度）、合并与 7 天撤销、赢单校验、到期提醒、商机停滞任务、客户状态自动流转、批量操作。 |
| **扩展与数据操作** | 12 种自定义字段类型、按角色过滤字段值、保存视图（私有/团队/全员）、带排序与降级的关键词搜索、CSV/XLSX 导入（预检不落库、分块回滚）、按视图过滤的 CSV/XLSX 导出（服务层掩码）。 |
| **分析** | 12 个指标（M-01…M-12）与 10 张图表（C-01…C-10），支持 CSV/PNG 导出与下钻；指标缓存 5 分钟，写入即失效。 |
| **多用户** | 管理端用户管理 UI/API、团队、角色（`admin`、`director`、`manager`、`rep`、`viewer`）、数据范围（`self`、`team`、`team_tree`、`all`）、服务端字段级掩码（金额、税号、手机、内部备注）、最后管理员保护、首登强制改密、连续失败锁定。 |
| **同步与冲突** | 基于 `change_log` 的增量同步、`change_id` 幂等、`row_version` 乐观锁、不相交字段自动合并、冲突表与 UI 裁决、墓碑、服务端权威的身份同步，以及受控的归属/团队转交与 `rejected(server)` 可见拒绝。 |
| **桌面端** | Tauri 2 壳内嵌 axum 本地服务与本地 SQLCipher；一人一 profile；首次登录需联网、离线解锁只读；旧库迁移；后台同步循环与手动“立即同步”。 |
| **附件** | SHA-256 内容寻址、4 MiB 分块断点续传、单文件 200 MB、去重、AES-256-GCM；CEK/KEK 由服务端管理；内部附件仅 admin 可见、由服务端解密流式返回；客户端按需下载、重试、离线队列与 GC。 |
| **运维与容灾** | 15 分钟 WAL 页级本地增量备份、每日全量、S3 兼容/SFTP 加密异地快照（age）、GFS 保留策略、恢复/校验/演练 CLI；已通过 30 用户 × 30 分钟并发压测。 |

## 🏗️ 项目结构

```text
core/          Rust 领域层：模型、规则、6 个端口、SQLCipher 存储、同步、profile、附件客户端、备份
server/        axum API：认证、用户管理、同步、导出、附件服务、容灾；SQLCipher 数据库
web/           React 18 + TypeScript + Vite 客户端
desktop/       Tauri 2 壳：内嵌本地 axum + 本地 SQLCipher，加载 web 构建产物
migrations/    0001…0006 可逆 SQL 迁移（PRAGMA user_version = 6）
requirements/  只读需求（E01–E22、R-001…R-018、BR 规则）
specs/         只读施工手册（同步协议 v1、加密、指标口径）
kit/           报告验收脚本与报告模板
deliverables/  施工与验收报告、性能数据与证据
s9/            S9 计划、设计、证据与状态
```

- **唯一写入链**：所有变更经 `M7 鉴权 → M10 审计（同事务） → M11 缓存失效`；审计失败整事务回滚；跨模块 raw `UPDATE` 由静态审计拒绝。
- **一套领域模型**：桌面端与 Web 端共用 Rust 规则与迁移；同步走增量 HTTP 协议（`since`/`seq` 游标、`device_id`、`change_id`、`base_fields`），不直连数据库。
- **只追加历史**：`stage_history`、`audit_log`、`merge_log`、`change_log` 由数据库触发器拒绝 `UPDATE`/`DELETE`；业务主键为客户端 ULID，删除写墓碑。
- **数据模型**：22 张业务表（E01–E22）加支撑表，共 44 张表，当前 `user_version = 6`。
- **6 个端口**：`Repository`、`Notifier`、`Clock`、`Files`、`Identity`、`Fx` 均可注入，测试使用确定性实现。

## 🔐 安全与隐私

- **静态加密**：数据库使用 SQLCipher AES-256 页级加密，附件使用 AES-256-GCM；每个 profile 独立密钥。Web 主密钥由 Argon2id（64 MB、t=3、p=4）派生，经 WebCrypto 仅保存在内存中。
- **桌面密钥**：经 PAM 使用 Secret Service，或使用 0600/0400 密钥文件、systemd 凭据；换机通过恢复码解锁。
- **认证**：Argon2id 口令哈希、长度 ≥12、首登/重置强制改密、5 次失败锁定 15 分钟；access token 15 分钟、refresh token 7 天且可撤销，绑定 `user_id` 与 `device_id`；服务端只存 token 的 SHA-256。
- **授权**：角色 × 模块 × 操作与记录级 scope 在服务端裁决；税号、手机、金额、内部备注等字段按角色裁剪；对不可见字段的写入被静默忽略并记为 `audit(result=denied)`；冲突裁决也不能写入不可见字段。
- **审计**：只追加的 `audit_log` 记录操作人、前后值、结果与原因；审计写入失败会回滚业务写入与缓存失效。
- **部署边界**：CRM-Car 面向单团队自托管部署，不是多租户 SaaS。对外暴露前请先阅读下方已知边界。

## 📦 发行

当前版本：**0.1.0**。发行单元 R1–R6 已完成：发行元数据（版本一致性断言、变更日志、发行说明、已知限制、
第三方声明与 SBOM）、可复现构建脚本与暂存产物（git 忽略的 `dist/r2/`）、部署单元/反向代理示例、
安装/升级/回滚/部署文档、隔离 root 安装/卸载/冒烟验证（R5），以及最终发行包（git 忽略的
`dist/crm-car-v0.1.0/`，含 `MANIFEST.md`/`SHA256SUMS` 自校验，R6）与 annotated tag
[`v0.1.0`](https://github.com/cloudy-wong/crm-car/tree/v0.1.0)。`master` 分支与发行标签
（`rel.r0`…`rel.r5`、`v0.1.0`）已于 2026-12-15 推送到 GitHub；
[GitHub Release v0.1.0](https://github.com/cloudy-wong/crm-car/releases/tag/v0.1.0) 提供完整发行包
（`crm-car-v0.1.0.tar.gz`）、Arch Linux pacman 安装包、源码归档与校验文件。git 忽略的发行包也可以用
`bash scripts/release.sh` 与 `bash scripts/release/assemble-release.sh` 重新构建。未测边界仍以已知
限制文件为准。

| 发行文档 | 内容 |
|---|---|
| [发行说明](./docs/release/RELEASE-NOTES.md) | 0.1.0 范围、当前发行状态、升级注意 |
| [已知限制](./docs/release/KNOWN-LIMITATIONS.md) | 验收报告 §10.2 全部 17 条未测项与非目标边界 |
| [安装](./docs/release/INSTALL.md) | Arch x86_64 桌面 pacman 安装/首次登录/密钥；服务端安装（用户、目录、密钥、env、systemd、迁移、健康检查）；同源 Web/反代/TLS |
| [升级](./docs/release/UPGRADE.md) | 备份先行、自动迁移 `user_version=6`、服务端/Web/桌面升级与验证 |
| [回滚](./docs/release/ROLLBACK.md) | 代码/二进制回退、`crm-backup`/`crm-dr` 恢复、桌面 profile 回滚与验证 |
| [部署](./docs/release/DEPLOY.md) | 部署拓扑、systemd/密钥、同源反向代理、备份 timer、容灾入口、日志与 R3 未测边界 |
| [CHANGELOG](./CHANGELOG.md) | 0.1.0 能力摘要（S0–S9）与升级注意 |
| [第三方声明](./docs/release/THIRD-PARTY-NOTICES.md) | 由锁文件离线生成的依赖名/版本/许可证清单 |
| [SBOM](./docs/release/SBOM.json) | CycloneDX 1.5 JSON 依赖清单（与第三方声明同一数据源） |
| [发行文档索引](./docs/release/README.md) | 发行文档索引与生成/校验命令 |

版本断言：`bash scripts/release/check-versions.sh`；重新生成第三方声明/SBOM：
`python3 scripts/release/gen-third-party.py`。文档一致性校验：
`python3 scripts/release/check-release-docs.py`。

## 📖 文档

| 文档 | 内容 |
|---|---|
| [发行文档](./docs/release/README.md) | 安装、升级、回滚、部署、发行说明、已知限制、第三方声明、SBOM |
| [CHANGELOG](./CHANGELOG.md) | 版本历史与升级注意 |
| [施工与验收报告](./deliverables/施工与验收报告.md) | 11 节正文 + R-001…R-018 验收矩阵 + 未测清单 |
| [STATUS](./docs/STATUS.md) | 当前阶段、门禁、交接信息与可复现命令 |
| [R → 用例矩阵](./docs/R-MATRIX.md) | R-001…R-018 与对应用例 |
| [S9 状态](./s9/STATE.md) | S9 各单元、证据、门禁与残余风险 |
| [S9 设计](./s9/design/) | 身份与权限、附件、容灾 |
| [同步协议映射](./docs/S8.4-B-同步协议映射.md) | 本地库与远端 server 的同步语义 |
| [页级增量备份设计](./docs/S8.4-D-页级增量设计.md) | 15 分钟 WAL 增量备份 |
| [Tauri 手测清单](./docs/Tauri-手测清单.md) | 桌面端手工测试步骤 |
| [AGENTS.md](./AGENTS.md) | 施工契约（目标、约束、阶段与门禁） |
| [需求](./requirements/) 与 [施工手册](./specs/) | 只读需求原件与实现手册 |

如果你在 DSH 会话里继续开发，先读 [AGENTS.md](./AGENTS.md)，再读 [docs/STATUS.md](./docs/STATUS.md)。

## 🧪 验证与证据

```bash
# 单元测试与集成测试
cargo test --workspace
pnpm --dir web test
cargo test --manifest-path desktop/src-tauri/Cargo.toml

# 静态审计、全量门禁与交付自检
python3 scripts/static_check.py --repo .
bash s9/scripts/full-gate.sh 12
python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .
```

最近一次全量门禁（2026-12-15，tag `s9`）：

| 检查 | 结果 |
|---|---|
| `cargo test --workspace` | **316 passed / 0 failed** |
| Web 测试 | **30 passed / 7 files** |
| 桌面端测试 | **8 passed** |
| 静态审计 | `ok=true`，14 项 |
| 报告自检 | **硬错误 0、警告 0** |

- **30 用户 × 30 分钟**（`bash scripts/s9_load.sh --minutes 30`）：131,694 次请求、73.14 rps、0 错误、0 HTTP 5xx、0 `SQLITE_BUSY`、0 丢更新。P95：列表 89.38 ms、搜索 139.61 ms、保存 18.81 ms、push 17.51 ms、pull 88.57 ms。原始数据见 `deliverables/evidence/s9-load.json`。
- **参考规模 P95**（报告 §9.5）：列表 138.3 ms、搜索 120.8 ms、保存 7.4 ms、5 万行导入 15.3 s、12 指标报表 1467.9 ms、启动 182.4 ms。
- 证据位于 `deliverables/evidence/` 与 `s9/evidence/`。

## ⚠️ 已知边界

- 真实 S3/MinIO、SFTP 往返、TLS/CA、IAM 与 host key 行为未实测（验证环境没有后端与凭据）。异地容灾带宽（200 GB @ 242.42 Mbps）为公式核算。真实 systemd `OnFailure` 与生产库中的恢复审计 `E19 action=restore` 尚未接入。
- 桌面端 GTK 对话框未做自动化；第二实例锁通过 core 子进程验证。真实桌面端↔服务端的身份/归属/附件 TCP 端到端未做；客户端 200 MB 端到端下载与崩溃恢复未做；内部附件暂无 UI 查看器。
- 用户管理 UI 由 jsdom + mock API 覆盖，尚未在真实浏览器中验证。
- 服务端拒绝项的红点列表读取本地同步表；在独立 sync server 部署下该列表的端到端可见性未验证。
- Windows/Android 客户端、2FA/SSO、邮件找回、HA 自动切换、deb/rpm/AppImage、自动更新与代码签名不在本期范围。
- 导入导出支持 CSV 与 XLSX，不支持旧版 `.xls` 与 ODS。

完整清单与原因见[施工与验收报告](./deliverables/施工与验收报告.md) §10.2。

## 🤝 参与贡献

欢迎通过 GitHub Issues 与 Pull Request 参与贡献（<https://github.com/cloudy-wong/crm-car>）。

- 修改代码前先读 [AGENTS.md](./AGENTS.md)。`requirements/` 与 `specs/` 是只读输入。
- 每个行为变更都需要正反例测试与证据；同步更新 [docs/STATUS.md](./docs/STATUS.md) 与施工验收报告。
- 保持统一写入链、只追加表只追加、失败有审计。
- 提 PR 前跑完上面的验证命令，或执行 `bash s9/scripts/full-gate.sh 12`。
- 提交信息使用 `S<阶段>: ...` 或 `S9.<单元>: ...`，阶段 tag 为 `s<n>` / `s9.<单元>`。
- 不要提交二进制、临时数据库、密钥或日志文件。

安全问题请私下联系仓库维护者，不要直接开公开 issue。

## 📈 阶段状态

| 阶段 | 范围 | 状态 |
|---|---|---|
| S0–S8 | 骨架、数据模型、同步、权限/审计、主数据、合同、扩展治理、分析 | 已交付 |
| S8.1–S8.4 | XLSX、运行验证、桌面离线、本地↔远端同步、15 分钟增量备份 | 已交付 |
| S9 | 多用户、身份同步、桌面 profile、权限对齐、归属转交/拒绝、30 人并发、附件同步、容灾 | 已交付（tag `s9`） |

单元级历史见 [s9/ROADMAP.md](./s9/ROADMAP.md) 与 [s9/STATE.md](./s9/STATE.md)。本期范围外的内容见 [AGENTS.md](./AGENTS.md) §2 与施工验收报告。

## 📜 许可证

本项目采用 MIT 许可证，详见 [LICENSE](./LICENSE)。Copyright (c) 2026 Cloudy Wong。

## 🙏 致谢

CRM-Car 构建在 Rust 与 Web 开源生态之上：Rust、Tauri、axum、rusqlite/SQLCipher、React、Vite，以及 `Cargo.lock`、`desktop/src-tauri/Cargo.lock` 和 `web/pnpm-lock.yaml` 中列出的依赖包。感谢这些项目的维护者。

[回到顶部](#readme-top)
