# 发行执行契约（release/）

> 本文件与 `CRM-Car/AGENTS.md` 同时生效；发行阶段以本文件为准，冲突时以用户最新指令为准并在 `STATE.md` 记录。
> 基线：S0–S9 已收口（tag `s9`）。本工作区只做发行层，不改业务功能。

## 1 目标与优先级

- 目标：核实 CRM-Car 还缺什么、需要做什么，然后按单元补齐，产出**完整可交付发行包**。
- 优先级：**token 消耗 = 产品质量 > 项目效率**。token 消耗与产品质量同等重要，高于项目效率；不得为省 token 或赶进度省略验证、证据、独立验收或关键文档。
- 渐进式按需加载：只加载当前单元需要的文件；磁盘是长期记忆，上下文只放当前工作集。按需加载是降噪，不是降低验收标准的借口。
- 交付物边界：本工作区是执行工作区，不是发行包；R6 才组装发行包。工作区内不写业务代码。

## 2 已验证基线（2026-12-15 审计；R0 必须复核）

- 仓库：`CRM-Car/`（执行时以当前工作目录/仓库根为准，不写死绝对路径到脚本）。
- S0–S9 已收口；tag `s9`；S9.12 全量门禁：workspace 316 passed / Web 30 / desktop 8 / tsc、fmt 0 / static ok=true / verify 硬错误 0（见 `deliverables/施工与验收报告.md` §10.3、`s9/STATE.md`）。
- 版本 `0.1.0` 在四处一致：根 `Cargo.toml`、`desktop/src-tauri/Cargo.toml`、`desktop/src-tauri/tauri.conf.json`、`web/package.json`。
- 已有产物只在 `target/` 与 `web/dist/`（均 git 忽略）：pacman 包、`crm-server`/`crm-backup`/`crm-seed`/`crm-perf` 及 web 构建；**`target/release` 缺少 `crm-dr`**（`target/debug/crm-dr` 存在，源码 `server/src/bin/crm-dr.rs` 在）；这些产物早于 HEAD，不能直接当发行物（见 `AUDIT.md` §2）。
- 服务端配置：`CRM_DB`、`CRM_KEY_HEX` / `CRM_KEY_FILE`（0600/0400）/ systemd `LoadCredential=crm_key:...`（`$CREDENTIALS_DIRECTORY/crm_key`）、`CRM_ADMIN_PASSWORD`、`CRM_BIND`（默认 `127.0.0.1:8787`）；健康检查 `/health`。
- `crm-server` 不提供 Web 静态资源；CORS 只允许 `http://localhost:5173` / `https://localhost:5173`；生产 Web 需要同源反向代理或明确配置（R3）。
- 现有 systemd 只有备份 `scripts/systemd/crm-backup.{service,timer}`；缺 `crm-server` 服务单元、Web 反向代理示例与生产部署文档。
- README 的快速开始偏开发；`docs/STATUS.md`/报告 §11 有内部交付与回滚口径，但缺面向发行用户的 INSTALL/UPGRADE/ROLLBACK/DEPLOY、RELEASE-NOTES/CHANGELOG、第三方许可/SBOM、SHA256 清单。
- 仓库无 `.github/` 工作流；无 `CHANGELOG`、无 `SBOM`、无 `SHA256SUMS`。
- 工具链复核（2026-12-15 R0）：cargo/rustc 1.100.1、pnpm 12.15.0、node 26.15.0、python3 3.14.10、makepkg 7.1.0、fakeroot 1.37.2、zstd 1.6.0、systemd-analyze 262 可用，`web/node_modules` 存在；**`tauri` CLI 与 `cargo tauri` 缺失**（`cargo tauri --version` exit 101）。R2 前置：先安装/提供 tauri CLI 或采用等价的、可复现的 pacman 构建路径；缺工具时构建脚本须非 0 失败并给出原因。
- 报告 §10.2 的未测清单（真实 S3/SFTP、200GB、真实 systemd OnFailure、桌面 GTK、真实 TCP 双端等）必须如实进入发行说明；不得写成 PASS。

## 3 完整可交付发行包的定义（DoD）

「完整可交付」= 拿到发行包的人不读源码、不重新构建，就能按文档安装、升级、回滚、校验，并清楚知道未测边界。至少包含：

1. **身份与版本**：统一版本号；干净基线提交；发行 tag（如 `v0.1.0`）；源码归档；保留 MIT `LICENSE`。
2. **可复现构建**：从干净检出可用**一条命令/脚本**重出全部发行产物；记录工具链版本、构建命令、产物 sha256；产物晚于基线 HEAD；不依赖临时手工步骤。
3. **发行产物（Arch Linux x86_64 优先，本期范围）**：
   - 桌面 pacman 包（`crm-car-bin`，含 `crm-desktop`、`web-dist`、desktop/图标）；
   - 同步服务端包：`crm-server`、`crm-backup`、`crm-dr`（容灾 CLI）、迁移 SQL、systemd 单元/环境模板（`crm-seed`/`crm-perf` 可作为可选开发工具，不混入生产必需集）；
   - Web 构建（生产静态资源）与反向代理示例；
   - 源码归档。
4. **部署件**：`crm-server` systemd 单元（非 root、`LoadCredential` 密钥、重启策略、数据目录、环境文件）、环境模板（不写死开发密钥/默认密码）、反向代理/CORS 同源头说明、Web 托管、备份 timer（复用 `scripts/systemd`）、容灾/DR 配置入口（`crm-dr`，可选远端后端按凭据）、初始化管理员与首登改密说明。
5. **文档**：`INSTALL.md`、`UPGRADE.md`、`ROLLBACK.md`、`DEPLOY.md`、`RELEASE-NOTES.md`、`CHANGELOG.md`、`KNOWN-LIMITATIONS.md`（含 §10.2 未测清单）、`THIRD-PARTY-NOTICES.md`、`SBOM`（Cargo/pnpm 依赖清单，含许可证；可用 CycloneDX/SPDX 或等价格式）、`README` 的发行段。
6. **校验**：所有发行文件有 SHA256 清单（`SHA256SUMS`）并可 `sha256sum -c`；`MANIFEST` 说明每个文件用途；清单自校验与篡改反例；发行包不含 `target/`、`node_modules/`、密钥、token、开发数据库、日志。
7. **验证证据**：全量门禁（`cargo test --workspace`、`pnpm --dir web test`、`tsc --noEmit`、`cargo fmt`、`scripts/static_check.py`、`kit/scripts/verify.py`）、隔离根 pacman 安装/卸载/运行、服务端冒烟（`/health` 或登录）、备份/恢复说明、全部证据落在 `release/evidence/<unit>/`（日志可 git 忽略，摘要必须提交）。
8. **发布动作**：发行说明、变更日志、`v<version>` tag；`git push`/GitHub Release 仅在凭据可用时执行，否则在 `STATE.md` 记为 blocked（不伪造 URL/不假装已发布）。
9. **诚实边界**：未测写未测 + 原因；不写「保证能」；不把 S9 未测项改写成 PASS；不删既有失败/边界。

## 4 范围与非目标

- 本期发行范围：Arch Linux x86_64 桌面（pacman）+ 自托管 `crm-server` + Web 客户端（同源托管）+ 备份/容灾 CLI；S9 既定范围。
- 非目标：Windows/Android 客户端、deb/rpm/AppImage、自动更新、代码签名/公证、多租户 SaaS、HA 自动切换、默认迁移 Postgres、新业务功能。除用户明确授权外不做。
- 不改 `requirements/`、`specs/`；不读/改 `crm-car-design/`；不修改既有 `s9*` tag；不改只追加/加密/写入链等既有硬约束。
- 不在本次工作区里「顺手」修业务 bug；若发行过程发现阻塞性缺陷：先记录到 `STATE.md`/`AUDIT.md` 并问用户，或按既有流程单独立项。

## 5 规则

- token 消耗 = 产品质量 > 项目效率；按需加载不等于省略验证。
- 只写实测：命令、退出码、计数、输出摘要、证据路径；失败写失败；未测写未测与原因。
- 每个单元必须独立 verifier PASS 才算完成；未跑门禁不得声称完成；不伪造计数/路径/哈希。
- 一个会话一个单元；单元过大先拆（见 `SESSION-PROTOCOL.md`）。
- 提交规范：`REL.<unit>: <一句话>`；不提交二进制/日志/密钥/临时库；发行包放 git 忽略的 `dist/`；证据摘要提交。
- 不扩端、不扩功能、不改需求与规格；发布/推送无凭据时记 blocked。
- 用户若暂停/改变范围：更新 `STATE.md` 阻塞/范围，不自行推进。

## 6 发行物布局（建议，R1/R2 可细化并回写 `design/RELEASE-LAYOUT.md`）

```text
dist/crm-car-v<version>/            # git 忽略，不提交
  README.md                         # 包内导航（版本/校验/安装顺序）
  RELEASE-NOTES.md
  SHA256SUMS                        # 全文件（含自身之外的产物/文档/源码）
  MANIFEST.md                       # 文件用途/版本/构建环境
  arch/x86_64/crm-car-bin-<version>-<pkgrel>-x86_64.pkg.tar.zst
  server/x86_64/{crm-server,crm-backup,crm-dr}
  server/migrations/*.sql
  server/systemd/{crm-server.service, crm-backup.service, crm-backup.timer, crm-server.env.example}
  server/proxy/{nginx.conf, caddy.Caddyfile}   # 同源反代示例
  web/dist/                          # 可选独立托管
  source/crm-car-<version>-src.tar.gz
  docs/{INSTALL.md,UPGRADE.md,ROLLBACK.md,DEPLOY.md,KNOWN-LIMITATIONS.md,THIRD-PARTY-NOTICES.md,SBOM.json}
  licenses/LICENSE
```

- 发行 docs 正文放仓库（如 `docs/release/`），R6 复制进发行包；包内文档与仓库文档一致（可用脚本校验）。
- 版本命名：`<version>` = `0.1.0`（R1 可决定是否升级，但四处必须一致）；tag 用 `v<version>`。

## 7 发布凭据与外部动作

- 允许本地提交、本地 tag（发行 tag 必须可复核；不要 force-update 既有 tag）。
- `git push`、GitHub Release 上传资产：仅在可用凭据与用户授权时执行；否则在 `STATE.md`/`handoff` 写 blocked 与缺失凭据，不编造结果。
- 不把 token/密钥写进任何文档、日志或提交。

## 8 失败处理

- 单元失败：同单元最多退回 1 次（共 2 次尝试）；仍失败就停，写 `STATE.md` 阻塞、证据、下一步；向用户报告，不无限重试。
- 门禁/verifier FAIL：按 findings 最小修复；两次仍失败则停。
- 发现契约与现场不一致：先记录并问用户，不擅自扩范围。

## 9 与 S9 的关系

- `s9/` 是只读历史工作区与设计/证据参考（`s9/STATE.md`、`s9/EXECUTION-CONTRACT.md`、`s9/design/*`、`s9/scripts/full-gate.sh`）；不要改 `s9/` 的业务结论。
- 本工作区沿用 S9 的形态与纪律，但对象是发行层；不要把 S9 的未完成/未测项重新打开为业务实现任务，只如实进入发行说明。
