# 发行任务清单与验收口径

> 勾选状态以 `STATE.md` 为准；本文件是「每个单元必须做什么 / 怎么算过」的详细清单。
> 验收必须有正例与反例；「大概可以」「应该能通过」不算过。

## R0 复核缺口与契约定稿

- [ ] 复核 `AUDIT.md` 每条：运行 `git describe --tags`、`git status --short`、版本四处、产物路径与 sha256、缺失项检查；把本次命令、退出码、关键计数写回 `AUDIT.md`。
- [ ] 若与初稿不一致（新产物/new tag/新分支），更新 `AUDIT.md` 与 `STATE.md`；不改契约范围。
- [ ] 确认版本与发行布局（`design/RELEASE-LAYOUT.md`）与发布凭据策略；需用户决策的写入 `STATE.md` 阻塞。
- [ ] 反例：缺口无命令/输出证据，或工作区仍有空章节/占位符 → verifier 必须 FAIL。
- [ ] 不构建发行包、不改业务代码。
- 证据：`evidence/r0/SUMMARY.md`（命令/退出码/关键计数/路径）。

## R1 版本与分发元数据

- [ ] 版本 `0.1.0`（或确定升级后的同一版本）在根 `Cargo.toml`、`desktop/src-tauri/Cargo.toml`、`desktop/src-tauri/tauri.conf.json`、`web/package.json` 四处一致；给出断言命令/脚本；反例：改一处不一致必须被检出。
- [ ] 根 `CHANGELOG.md`：0.1.0 条目覆盖 S0–S9 能力摘要、升级注意、已知限制链接。
- [ ] `docs/release/RELEASE-NOTES.md` 骨架；`docs/release/KNOWN-LIMITATIONS.md` 必须逐条包含报告 §10.2 的未测项。
- [ ] `docs/release/THIRD-PARTY-NOTICES.md`：由 `Cargo.lock` + `web/pnpm-lock.yaml` 生成（包名/版本/许可证；不联网也能生成，可写脚本或给出可复现命令）。
- [ ] `docs/release/SBOM.json`（或等价格式）：依赖清单，含名称/版本/许可证；与 THIRD-PARTY 不矛盾；说明生成方式。
- [ ] 根 `.gitignore` 增加 `/dist/`；`docs/release/` 不被忽略。
- [ ] README（英文/中文）增加简短的发行段与文档索引；不改既有事实。
- [ ] 门禁通过；不改业务逻辑。
- 证据：`evidence/r1/`。

## R2 可复现构建与产物生产

- [ ] `scripts/release.sh`（或 `scripts/release/*`）从仓库根运行：前置检查（工作区、web 依赖、cargo、tauri CLI、makepkg、git）；失败即非 0 且原因清晰；产物输出到 `dist/`（git 忽略）或 git 忽略的构建目录；不覆盖已跟踪文件。
- [ ] 记录构建信息：`git rev-parse HEAD`/tag、rustc/cargo/node/pnpm/tauri/makepkg 版本与平台，写入发行包的 `BUILD-INFO`/`MANIFEST`。
- [ ] 构建顺序：`pnpm --dir web install --frozen-lockfile`（或记录既有依赖）→ `pnpm --dir web build` → `cargo build --release --workspace --bins`（确认得到 `crm-server`/`crm-backup`/`crm-dr`/`crm-seed`/`crm-perf`，至少 `crm-dr` 存在）→ `tauri build --bundles pacman --ci` + `makepkg -f --noconfirm`（沙箱按 STATUS 记录处理 PKGBUILD 所有权参数）→ `git archive` 源码归档。
- [ ] 产物晚于当前 HEAD；pacman 包内 web-dist 与 `web/dist` 对应；全部产物 sha256 记录。
- [ ] 反例：缺前端 dist/缺 makepkg/缺 `crm-dr` 时必须失败而非静默跳过；错误信息可读。
- [ ] 不提交产物；不改既有 tag；不改业务代码。
- 证据：`evidence/r2/`（命令、工具版本、耗时、sha256、产物清单；原始日志可 git 忽略）。

## R3 部署件与运维文档

- [ ] `scripts/systemd/crm-server.service`：非 root 用户（如 `crm`）、`EnvironmentFile=/etc/crm/crm-server.env`、`LoadCredential=crm_key:/etc/crm/crm.key`（与 `bootstrap` 的 `$CREDENTIALS_DIRECTORY/crm_key` 一致）、`ExecStart=/usr/local/bin/crm-server`、数据目录权限、`Restart=`、`After=network.target`；`systemd-analyze verify` 如可用，不可用则记录原因。
- [ ] `scripts/systemd/crm-server.env.example`：`CRM_DB`、`CRM_BIND`、`CRM_KEY_FILE` 或凭据说明、`CRM_ADMIN_PASSWORD` 说明、`CRM_BLOB_DIR`（如适用）；**不得包含真实密钥/默认生产密码**；示例值标注仅示例。
- [ ] 反向代理示例（nginx/caddy，同源托管 `web/dist` 与 `/api`）：CORS、TLS、上传大小（200MB）、`CRM_BIND=127.0.0.1:8787`；不得把 dev CORS `localhost:5173` 当生产方案。
- [ ] 备份/容灾：部署文档引用 `scripts/systemd/crm-backup.*`、`crm-backup`、`crm-dr`；写清 key/恢复码分离、RPO/RTO 口径与未测边界。
- [ ] 服务端冒烟：临时目录 + 临时密钥（不落仓库）+ 随机端口启动 `crm-server`，`curl /health` 200；用临时 `CRM_ADMIN_PASSWORD` 首启建管理员；停止并清理；证据。
- [ ] 反例：密钥文件权限 0644 必须被 server 拒绝（用 `CRM_KEY_FILE` 验证）。
- [ ] `DEPLOY.md` 与 unit/env 模板一致（路径/变量/用户）；不提交真实密钥/DB/日志；不改业务逻辑。
- 证据：`evidence/r3/`。

## R4 发行文档与声明

- [ ] `docs/release/INSTALL.md`：桌面（pacman 安装/首次启动/同步服务器地址/登录/管理员初始化/密钥）、服务端（二进制/用户/目录/密钥/env/systemd/迁移/健康检查）、Web（反代/同源/CORS/HTTPS）；命令可复制执行；覆盖 Arch x86_64。
- [ ] `docs/release/UPGRADE.md` 与 `ROLLBACK.md`：版本升级、迁移 `user_version=6`、备份先行、代码 tag 回退、数据库备份恢复、`crm-backup`/`crm-dr` 恢复、验证。
- [ ] `docs/release/DEPLOY.md`：拓扑（桌面/浏览器 → 反代 → crm-server；附件/备份/DR）、配置、TLS、密钥保管、systemd、备份 timer、容灾后端、日志/故障处理。
- [ ] `RELEASE-NOTES.md` + `CHANGELOG.md`：0.1.0 功能、变更、升级注意、已知限制（逐条 §10.2）；不写未证实的「已修复/已测试」。
- [ ] `KNOWN-LIMITATIONS.md`：逐条搬运报告 §10.2 并说明影响；补充「Windows/Android 不交付」「deb/rpm/AppImage 不做」。
- [ ] `THIRD-PARTY-NOTICES.md`、`SBOM`（与 R1 一致）、`LICENSE` 复制进发行物（R6）；README 发行段/索引更新。
- [ ] 文档一致性：脚本/路径/变量/文件名与 R2/R3 产物一致（给出校验命令/脚本）；无占位符、无「保证能」；反例：文档引用不存在的文件必须被校验检出。
- [ ] 不改业务代码；门禁通过。
- 证据：`evidence/r4/`。

## R5 验证与安装演练

- [ ] `bash release/scripts/full-gate.sh r5` 全过（cargo test workspace、web test、tsc、fmt、fmt_desktop、desktop test、static、verify selftest/report、workspace selfcheck）。
- [ ] 隔离根 pacman 安装/卸载/运行：复用/改编 `scripts/s8_4_install_test.sh`，安装 R2 产出的新包到隔离 root，校验文件清单/关键文件/（可行时）desktop 启动/卸载后的 pacman DB 与文件清理；失败项如实记录；证据 `evidence/r5/`。
- [ ] 不得覆盖既有交付证据：`deliverables/evidence/s8.4-install.txt`、`deliverables/evidence/s9-load.json` 等既有文件只读；安装/校验用新脚本或新参数，输出到 `release/evidence/r5/`，不直接运行写死旧路径的原脚本。
- [ ] 服务端冒烟（与 R3 的 systemd/env 方案至少本地等价）：临时 DB/密钥、`/health` 200、管理员初始化、`crm-backup` 最小 tick / `--help`；不留运行进程/临时文件；证据。
- [ ] 校验：生成/校验 `SHA256SUMS`（`sha256sum -c` 通过）；反例：篡改一个产物字节必须校验失败；扫描发行包无 `target/`、`node_modules/`、密钥/临时库/日志（记录扫描命令与结果）。
- [ ] 独立 verifier PASS（`prompts/verifier.md`，只读 diff + 日志 + 独立复跑关键命令）。
- [ ] 失败即停并记录，不跳过；证据摘要提交。
- 证据：`evidence/r5/`。

## R6 组装与发布

- [x] 组装 `dist/crm-car-v<version>/`（布局见 `design/RELEASE-LAYOUT.md`）：pacman 包、server 二进制（含 `crm-dr`）、迁移、systemd 单元/环境模板、反代示例、web dist（可选）、源码归档、docs、licenses、SBOM、RELEASE-NOTES、README、`SHA256SUMS`、`MANIFEST.md`（逐文件用途/版本/构建信息）。
- [x] `MANIFEST` 与 `SHA256SUMS` 自校验通过；反例：篡改任一文件失败；无密钥/日志/开发库/`target`/`node_modules` 混入。
- [x] 仓库干净（worker 阶段 B 干净树构建/组装完成；`dist/` 被忽略）；发行文档与脚本在 prep 提交 `81aadb9`；主会话已提交 `REL.R6`、创建本地 annotated tag `v0.1.0`（不 force-update 既有 tag）。
- [x] 不覆盖既有交付证据：R6 只写 `dist/` 与 `release/evidence/r6/`；未覆盖 `deliverables/evidence/` 下 s8.4/s9 文件。
- [x] 发布：2026-12-15 用户授权后已执行 `git push` 与发行标签推送（`master` + `rel.r0`…`rel.r5` + `v0.1.0`）；GitHub Release v0.1.0 已发布并上传资产；已在 `STATE.md`/`handoff/r6.md` 记录，未伪造 URL。
- [x] 最终一屏交付说明：版本、安装入口、校验方式、已知限制、发布状态；`STATE.md` 全部完成 + `handoff/r6.md`。
- [x] 独立 verifier PASS（发布前最后一次，2026-12-15；只读复核 + 独立复跑 `--verify`、`sha256sum -c`、篡改反例、`full-gate.sh r6`）。
- 证据：`evidence/r6/`。
