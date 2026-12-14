# 发行缺口审计（初稿，2026-12-15；**R0 复核定稿（2026-12-15）**）

> 初稿：2026-12-15 对 `CRM-Car/` 的初次核实（S9 收口后）。**R0 复核（2026-12-15）**：逐条重跑只读命令，命令/退出码/关键计数与偏差见 §7；原始日志在 `release/evidence/r0/*.log`（git 忽略），提交摘要 `release/evidence/r0/SUMMARY.md`。
> 方法：在 `CRM-Car/` 根运行只读命令并记录关键输出；复核**没有**重跑 `cargo`/`pnpm` 单测之外的自定义演练，全量门禁结论由 `bash release/scripts/full-gate.sh r0` 实测（§7.3）。
> 结论（复核后仍成立）：**业务交付已收口，缺的是「发行层」**；发行层按 R1–R6 补齐。R0 新增事实与风险见 §7.4。

## 1 基线（实测，R0 复核）

| 项 | 观察 | 证据/命令 |
|---|---|---|
| HEAD | `cb61d30c1a10a2e7f9502fea3a12b38a9d786013`（2026-12-15 02:13:19 +0800，`docs: 重构中英文 README（GitHub 展示版）`） | `git log -1 --format='%H %ci %s'`（exit 0，`baseline.log`） |
| tag | `s9` → `4f8531ef2315f7a352b6eefbc310e08a0d32cdf5`；`git describe --tags` = `s9-1-gcb61d30`；`git status --short` 仅 `?? release/`（1 行）；除未跟踪的 `release/` 工作区外干净 | `git describe --tags`、`git rev-parse 's9^{commit}'`、`git status --short`（均 exit 0，`baseline.log`） |
| S9 门禁 | 316 passed / Web 30 / desktop 8 / tsc、fmt 0 / static ok / verify 硬错误 0（S9.12，2026-12-15）；`s9/evidence/12/` 日志在 | `s9/STATE.md` 只读确认（`s9-baseline.log`）、报告 §10.3；R0 `full-gate` 见 §7.3 |
| 版本 | `0.1.0` 四处一致：根 `Cargo.toml` L7、`desktop/src-tauri/Cargo.toml` L3、`desktop/src-tauri/tauri.conf.json` L4、`web/package.json` L4 | 四处提取并断言相等（exit 0，`versions.log`） |
| 许可 | MIT，`Copyright (c) 2026 Cloudy Wong` | `LICENSE` L1–L3（`versions.log`） |
| 工具链 | 见 §7.2；**`tauri` CLI 与 `cargo tauri` 缺失**（exit 127 / 101） | `toolchain.log` |

## 2 已有产物（都在 git 忽略的 `target/` 与 `web/dist/`，不是发行物）

| 产物 | 路径 | 时间 | 备注 |
|---|---|---|---|
| pacman 包 | `desktop/src-tauri/target/release/bundle/pacman/crm-car-bin-0.1.0-1-x86_64.pkg.tar.zst` | 2026-12-13 16:17（7,882,205 bytes） | sha256 `9536da1ed02067cf6d8d3e94b75b15ec230e04844558e105dd74735ecca5aa78`（与初稿一致）；内含 web-dist 资源 `index-onlpitr6.css` / `index-qmYbXImv.js`、`web-dist/index.html`、`usr/bin/crm-desktop`、图标与 gstreamer 资源 |
| pacman 同目录附加物 | `CRM-Car_0.1.0_x86_64.tar.gz`（8,309,853 bytes）、`PKGBUILD`、`.SRCINFO` | 2026-12-13 16:17 | 初稿未列；R2 重建时需确认去留 |
| 桌面二进制 | `desktop/src-tauri/target/release/crm-desktop`（21,360,104 bytes） | 2026-12-13 16:17:00 | sha256 `b55fa21e11ef3dc4ac3d153f562c25c3d9e825f0700d49dd36a96995b5cd6268` |
| server 二进制 | `target/release/{crm-server,crm-backup,crm-seed,crm-perf}` | 2026-12-14 04:07 | **无 `target/release/crm-dr`**（exit 2）；但 `target/debug/crm-dr` 存在（2026-12-14 16:11，sha256 `8a410cf7b48088cc6d56e16d0ff8f24d3f631108544693c56a9f3315ef20c036`；debug 产物随 `cargo test` 重建会漂移，R0 门禁后实测 2026-12-15 04:11、sha256 `cd58633d5a4a36d29e85ca704de41e9a52f14931208be1bbe3ccdb741f8f7c0b`，非发行物、不作验收依据），源码 `server/src/bin/crm-dr.rs` 在；release 版需 R2 补建。sha256：crm-server `3651979d…`、crm-backup `bbd45c82…`、crm-seed `77d58c8b…`、crm-perf `383dabba…`（完整值见 `artifacts.log`） |
| web 构建 | `web/dist/assets/{index-onlpitr6.css,index-qmYbXImv.js}`、`web/dist/index.html` | 2026-12-13 15:44 | 资源名与 pacman 包内一致；sha256 css `0e2f97349d07…`、js `4e064679b998…`；最后一次 web 改动 `6453e8b`（2026-12-14 02:21，S9.A6） → 现有 web dist/pacman 包**早于 S9.A6**，可能缺少 S9.A6 前端行为 |
| 源码 | — | — | 无发行用源码归档 |

结论：现有产物**不可直接作为发行物**；R2 必须基于当前 HEAD 重建，并补 release 版 `crm-dr`。

## 3 缺失清单（还缺什么）

| 类别 | 缺失 | 影响 |
|---|---|---|
| 发行身份 | `v0.1.0` 发行 tag、干净基线决定、源码归档 | 无法复现/追溯「发了什么」 |
| 构建 | 一条命令的发行构建脚本；构建工具版本记录；产物清单/sha256 | 手工步骤易错、产物 stale |
| 产物 | 最新 pacman 包；server 包（含 release 版 `crm-dr`）；源码归档；debug/符号策略未定 | 无法交付可安装/可升级物 |
| 部署件 | `crm-server` systemd 单元、环境/密钥模板、同源反向代理示例、Web 生产托管 | 生产部署仍靠开发脚本/手工 |
| 文档 | `INSTALL`/`UPGRADE`/`ROLLBACK`/`DEPLOY`/`RELEASE-NOTES`/`CHANGELOG`/`KNOWN-LIMITATIONS`/`THIRD-PARTY-NOTICES`/`SBOM`、README 发行段 | 用户不读源码无法安装/升级/回滚/判断边界 |
| 校验 | `SHA256SUMS`、`MANIFEST`、清单自校验/篡改反例、发行包 secret 扫描 | 分发不可校验 |
| CI/自动门禁 | `.github/workflows`（可选但建议） | 每次手工；不阻塞发行，但应记录 |
| 发布 | GitHub Release/资产上传（凭据相关）；本地发行目录 | 发布结果不可见/不可复现 |
| 已知边界 | §10.2 未测清单尚未进入发行说明 | 用户误以为全量已验证 |

R0 复核（2026-12-15）：上表缺失项仍全部缺失（逐项 `MISSING`，见 `missing-items.log`）；`scripts/systemd/` 仅 3 个文件（`crm-backup.service`、`crm-backup.timer`、`README.md`），无 `crm-server.service`；`dist/` 不存在；`release/` 工作区已存在且未跟踪（`git ls-files release` = 0，`git status --short` = `?? release/`）；报告 §10.2 未测清单**存在**，共 **17 条**数据行（表头/分隔行除外，`untested-and-s9.log`）。

## 4 已有可复用资产（需要做什么时直接用）

- 门禁：`s9/scripts/full-gate.sh`（测试/静态/verify）、`scripts/static_check.py`、`kit/scripts/verify.py`。
- 安装演练：`scripts/s8_4_install_test.sh`（fakeroot + 真实 pacman 事务到隔离 root；可复用/改编为发行安装演练）。
- 打包命令：`docs/STATUS.md` L185/L425–L428（`tauri build --bundles pacman --ci` + `makepkg -f --noconfirm`；沙箱需要时改 PKGBUILD `cp -a` 为 `--no-preserve=ownership`）。**R0 复核：本机缺 `tauri`/`cargo tauri`（§7.2），R2 前需安装/提供 CLI 或改用等价的可复现构建**。
- 备份/容灾：`scripts/systemd/crm-backup.{service,timer}`、`crm-backup`（15min 增量/全量）、`crm-dr`（DR CLI，源码在 `server/src/bin/crm-dr.rs`，release 二进制待 R2 构建）；设计见 `s9/design/dr.md`、`s9/design/dr-minio-deploy.md`、`docs/S8.4-D-页级增量设计.md`。
- 回滚口径：报告 §11.2（tag 回退、`crm-backup` 恢复、迁移 down/up 说明）。
- 服务端环境：`CRM_DB`、`CRM_KEY_HEX`/`CRM_KEY_FILE`/systemd `LoadCredential=crm_key:...`、`CRM_ADMIN_PASSWORD`、`CRM_BIND`（默认 127.0.0.1:8787）、`/health`（R0 复核 grep 命中，见 `contract-facts.log`）。
- 未测清单：报告 §10.2（17 条）是 R4 `KNOWN-LIMITATIONS` 的直接输入，必须逐条保留。
- 许可/README：MIT `LICENSE`、`README.md`/`README.zh-CN.md`。

## 5 风险与注意

- 默认管理员密码 `AdminPassw0rd!` 仅开发用（`server/src/main.rs`、`crm-seed`/`crm-perf` 的缺省值）；发行文档/单元不得把它当生产默认，必须要求设置 `CRM_ADMIN_PASSWORD` 并在首登强制改密。
- 开发密钥（`scripts/dev.sh` 的固定 `CRM_KEY_HEX`）不得进入发行说明以外的生产路径；部署必须用 `CRM_KEY_FILE`/systemd 凭据（0600/0400）。
- `crm-server` 不托管 Web 静态资源（`server/src/main.rs`/`http.rs` 无静态服务代码）；CORS 仅 `http://localhost:5173` / `https://localhost:5173`；生产必须同源反向代理（R3）或明确改配置（需评审）。
- 现有产物在 `target/`（`target` 约 53G、`desktop/src-tauri/target` 约 21G）且早于 HEAD；任何「已构建」结论必须基于当前 HEAD 重建与 sha256。
- 报告 §10.2 未测项（17 条，含真实 S3/SFTP、200GB、真实 systemd OnFailure、桌面 GTK、真实 TCP 双端、内部附件查看器、用户管理 UI 真实浏览器等）必须如实进入 `KNOWN-LIMITATIONS`/发行说明。
- **新增（R0）：`tauri` CLI 缺失**——`command -v tauri` 无、`cargo tauri --version` exit 101、`web/node_modules/.bin/tauri` 不存在；`docs/STATUS.md` 记录的打包命令 `tauri build --bundles pacman` 在 R2 无法直接执行。R2 前置条件：安装/提供 tauri CLI（或采用等价的、可复现的 pacman 构建路径），并在构建脚本中把缺工具做成非 0 失败并给出清晰原因。
- **新增（R0）：`target/release/crm-dr` 缺失但 `target/debug/crm-dr` 存在**；R2 验收必须生成 release 版并用 `cargo build --release --workspace --bins` 覆盖全部 bin（`server/src/bin/{crm-backup,crm-dr,crm-perf,crm-seed}.rs` + `server/src/main.rs`）。
- **新增（R0）：`workspace-selfcheck.sh` 的覆盖边界**——临时副本探针（`placeholder-probe.log`）实测：注入占位符词 → exit 1 `PLACEHOLDER found`；删必需文件 → exit 1 `MISSING/EMPTY`；注入绝对路径 → exit 1 `ABSOLUTE PATH found`；但**空章节（只有标题无正文）→ exit 0 未检出**。因此 M0 的「无占位符」可由脚本证明，**空章节须人工/verifier 逐节检查**；本次已人工核对本文件各节非空。
- `release/` 未跟踪属预期；复核期间 `git status --short` 只有 `?? release/`，正文未动业务代码/未建 `dist/`。
- `crm-car-design/` 禁止读写；`requirements/`、`specs/` 只读；不改 `s9*` tag。
- `git push`/GitHub Release 需要凭据；无凭据时记录 blocked。
- `CHAIN` 与 `STATE` 一致性：`release/queue/CHAIN` = `enabled=0, next=R0, max_units=7`，与 `STATE.md`「当前单元 R0」一致（`s9-baseline.log`）。

## 6 缺口 → 单元

| 缺口 | 单元 |
|---|---|
| 复核/契约定稿 | R0 |
| 版本、CHANGELOG、许可/第三方/SBOM、发行文档索引 | R1 |
| 构建脚本与最新产物（pacman/server/web/源码） | R2 |
| systemd/环境/密钥/反代/部署与运维文档 | R3 |
| INSTALL/UPGRADE/ROLLBACK/DEPLOY/RELEASE-NOTES/KNOWN-LIMITATIONS/README 发行段 | R4 |
| 全量门禁、安装演练、校验反例、证据 | R5 |
| 组装 dist、SHA256SUMS、MANIFEST、tag、发布 | R6 |

## 7 R0 复核记录（2026-12-15）

### 7.1 复核命令、退出码与关键结果

| # | 命令 | 退出码 | 关键结果 / 计数 | 日志 |
|---|---|---|---|---|
| 1 | `git log -1 --format='%H %ci %s'` | 0 | `cb61d30c1a10a2e7f9502fea3a12b38a9d786013 2026-12-15 02:13:19 +0800 docs: 重构中英文 README（GitHub 展示版）` | `baseline.log` |
| 2 | `git describe --tags` | 0 | `s9-1-gcb61d30` | `baseline.log` |
| 3 | `git rev-parse 's9^{commit}'` | 0 | `4f8531ef2315f7a352b6eefbc310e08a0d32cdf5` | `baseline.log` |
| 4 | `git status --short` | 0 | 仅 `?? release/`，1 行（初稿「工作区干净」已按实际修正，见 §7.4） | `baseline.log` |
| 5 | 四处版本提取+比较（awk/python3 断言） | 0 | 4 处均 `0.1.0`；`VERSION CONSISTENT = 0.1.0` | `versions.log` |
| 6 | `sha256sum` pacman 包 | 0 | `9536da1ed02067cf6d8d3e94b75b15ec230e04844558e105dd74735ecca5aa78`；mtime 2026-12-13 16:17；7,882,205 bytes | `artifacts.log` |
| 7 | `tar --zstd -tf` pacman 包 | 0 | 含 `web-dist/assets/index-onlpitr6.css`、`index-qmYbXImv.js`、`web-dist/index.html`、`usr/bin/crm-desktop` 等 | `artifacts.log` |
| 8 | `sha256sum desktop/src-tauri/target/release/crm-desktop` | 0 | `b55fa21e11ef3dc4ac3d153f562c25c3d9e825f0700d49dd36a96995b5cd6268`；21,360,104 bytes；mtime 2026-12-13 16:17:00 | `artifacts.log` |
| 9 | `ls target/release/crm-*` + `sha256sum` | 0 | 4 个可执行：crm-server / crm-backup / crm-seed / crm-perf（均 2026-12-14 04:07） | `artifacts.log` |
| 10 | `ls target/release/crm-dr` / `ls -l target/debug/crm-dr` | 2 / 0 | release 缺失；debug 存在（2026-12-14 16:11，sha256 `8a410cf7b48088cc6d56e16d0ff8f24d3f631108544693c56a9f3315ef20c036`）；源码 `server/src/bin/crm-dr.rs` 在 | `artifacts.log`、`artifacts-extra.log` |
| 11 | `find web/dist -type f` + `sha256sum` | 0 | 3 个文件，mtime 2026-12-13 15:44；css `0e2f97349d07…`、js `4e064679b998…`；资源名与 pacman 包一致 | `artifacts.log` |
| 12 | `git log -1 --format='%h %ci %s' -- web/` | 0 | `6453e8b 2026-12-14 02:21:40 +0800 S9.A6: 归属/转交/离线拒绝（实现，verifier 2 轮 PASS）` → 产物早于最后 web 改动 | `artifacts.log` |
| 13 | 缺失项逐项 `[ -e ]` / `ls`（`.github`、`CHANGELOG.md`、`SHA256SUMS`、`docs/release/`、`dist/`、`SBOM`、`scripts/systemd/crm-server.service`、`.env.example`） | 非 0 | 全部 `MISSING`；`scripts/systemd/` 仅 3 文件；无 SBOM 文件 | `missing-items.log`、`baseline.log` |
| 14 | 工具链探测（`command -v`、`--version`） | 见 §7.2 | tauri 缺失（127）、`cargo tauri` 缺失（101）、`web/node_modules` 存在、`web/node_modules/.bin/tauri` 缺失（2） | `toolchain.log` |
| 15 | 报告 §10.2 提取计数；`s9/STATE.md` 只读核对；`ls s9/evidence/12/` | 0 | §10.2 存在，17 条数据行；`s9` tag 已收口，316/30/8/static 14/verify 0；s9 证据日志 9 个在 | `untested-and-s9.log`、`s9-baseline.log` |
| 16 | `cat release/queue/CHAIN` + 对照 `release/STATE.md`「当前单元」 | 0 | `enabled=0`、`next=R0`、`max_units=7`；与 STATE 当前单元 R0 一致 | `s9-baseline.log` |
| 17 | 契约事实 grep（环境变量/`/health`/CORS/`LoadCredential`/静态托管） | 0 | 全部命中预期；无 `ServeDir`/静态托管；CORS 仅 5173 | `contract-facts.log` |
| 18 | 反例探针（临时副本注入占位符/删必需文件/绝对路径/空章节） | 1 / 1 / 1 / 0 | 前 3 项被 `workspace-selfcheck.sh` 检出失败；**空章节未被检出**（见 §7.4） | `placeholder-probe.log` |
| 19 | `bash release/scripts/workspace-selfcheck.sh`（定稿后） | 0 | `WORKSPACE SELFCHECK PASS` | `workspace-selfcheck.log` |
| 20 | `bash release/scripts/full-gate.sh r0`（`2>&1 \| tee`；`GATE_EXIT=0`） | 0 | PASS；cargo 316 passed/0 failed、web 30 passed、desktop 8 passed、tsc/fmt/fmt_desktop 0、static ok=true checked=14、verify selftest ok、verify report ok/hard=[]/warnings=[]、workspace PASS | `full-gate.log` + 各子项 `release/evidence/r0/*.log` |

### 7.2 工具链可用性（`toolchain.log`）

| 工具 | 结果 | 退出码 |
|---|---|---|
| cargo | `1.100.1 (3acc79c0c 2026-11-05)` | 0 |
| rustc | `1.100.1 (20ddd017e 2026-11-25)` | 0 |
| pnpm | `12.15.0` | 0 |
| node | `v26.15.0` | 0 |
| python3 | `Python 3.14.10` | 0 |
| makepkg | `makepkg (pacman) 7.1.0` | 0 |
| tauri | **缺失** | 127 |
| cargo tauri | **缺失**（`no such command: tauri`） | 101 |
| systemd-analyze | `systemd 262 (262.2-1-arch)` | 0 |
| fakeroot | `1.37.2` | 0 |
| zstd | `v1.6.0` | 0 |
| web/node_modules | 存在（10 个顶层条目） | 0 |
| web/node_modules/.bin/tauri | 缺失 | 2 |

### 7.3 门禁结果（R0）

命令：`bash release/scripts/workspace-selfcheck.sh`（exit 0）；`bash release/scripts/full-gate.sh r0 2>&1 | tee release/evidence/r0/full-gate.log`（`GATE_EXIT=0`）。

| 子项 | 退出码 | 关键结果 |
|---|---|---|
| cargo_test | 0 | `cargo test --workspace`：**316 passed / 0 failed / 0 ignored** |
| web_test | 0 | `pnpm --dir web test`：**7 test files passed / 30 tests passed** |
| web_tsc | 0 | `tsc --noEmit` 无输出 |
| fmt | 0 | `cargo fmt --all --check` 无输出 |
| fmt_desktop | 0 | `cargo fmt --manifest-path desktop/src-tauri/Cargo.toml --check` 无输出 |
| desktop_test | 0 | **8 passed / 0 failed / 0 ignored** |
| static | 0 | `ok=true, checked=14, failures=[]` |
| verify_selftest | 0 | `{"ok": true, "selftest": "good accepted / bad rejected"}` |
| verify_report | 0 | `ok=true, checked=58, hard_failures=[], warnings=[]` |
| workspace | 0 | `WORKSPACE SELFCHECK PASS` |

`full-gate.sh r0` 总结：`RELEASE GATE PASS · r0 · logs=release/evidence/r0`，`GATE_EXIT=0`（`full-gate.log`）。全部门禁日志在 `release/evidence/r0/{cargo_test,web_test,web_tsc,fmt,fmt_desktop,desktop_test,static,verify_selftest,verify_report,workspace}.log`。

### 7.4 与初稿的偏差、已做的修正、新增风险

1. **工作区状态**：初稿 §1 写「工作区干净」；实测 `git status --short` 为 `?? release/`（1 行）。`release/` 未跟踪是本工作区交付形态、属预期；已把 §1 改为「除未跟踪的 `release/` 外干净」。
2. **`crm-dr` 口径**：初稿写「无 `crm-dr`」；实测仅 `target/release/crm-dr` 缺失，`target/debug/crm-dr` 存在且 `server/src/bin/crm-dr.rs` 在。已在 §2 区分 debug/release，并在 §5 写入 R2 前置。
3. **pacman 同目录附加物**：初稿未列 `CRM-Car_0.1.0_x86_64.tar.gz`、`PKGBUILD`、`.SRCINFO`；已补 §2，R2 决定去留。
4. **sha256 细化**：初稿仅记 pacman 包哈希；已补 crm-desktop、4 个 server 二进制、web dist 资源哈希（见 §2/`artifacts.log`）。
5. **工具链事实（新增风险）**：初稿未复核工具链。实测 `tauri`/`cargo tauri` 缺失（exit 127/101），`docs/STATUS.md` 的 `tauri build --bundles pacman` 在 R2 前不可直接执行；已新增 §7.2、§5 风险与 R2 前置条件，并同步校正 `EXECUTION-CONTRACT.md` §2 的基线事实。
6. **反例与脚本边界**：临时副本探针证明 `workspace-selfcheck.sh` 能检出占位符词、缺必需文件、绝对路径（均 exit 1），但**不检出空章节**（exit 0）。已写入 §5；本次定稿人工逐节检查，§1–§7 均有实质内容，无空章节、无占位符。
7. **契约事实校正**：`EXECUTION-CONTRACT.md` §2 原称「已有产物只在 `target/`」，实测 `web/dist/` 亦为已有产物、`target/debug/crm-dr` 亦存在；已做事实性校正（不改范围/DoD/规则），并补工具链缺失与 R2 前置说明。
8. **未测清单计数**：初稿未计数；实测报告 §10.2 共 17 条数据行，已补 §3/§4。
9. **CHAIN/STATE**：`enabled=0, next=R0` 与 STATE「当前单元 R0」一致，无偏差。
10. **未发现**：未发现新 tag、新分支改动（`master` 仍在 `cb61d30`）、新产物或业务代码变化；未修改业务代码、未建 `dist/`、未提交、未改既有 `s9*` tag。
11. **debug 产物漂移**：`target/debug/crm-dr` 在 R0 门禁（`cargo test`）后由 12-14 16:11/`8a410cf7…` 变为 12-15 04:11/`cd58633d…`（见 §2 注）；「release 缺/debug 在」结论不变，verify 只以 HEAD 重建的 release 产物为准。

### 7.5 契约、发行布局与发布凭据策略确认（R0，对应 TASKS R0 第 3 条）

- 版本：保持 `0.1.0`（四处一致，见 §1）；R1 如需升级必须四处同步并在 CHANGELOG/发行说明体现。
- 发行布局：采用 `design/RELEASE-LAYOUT.md` §1 的 `dist/crm-car-v0.1.0/` 布局（R1/R2/R3 可细化并回写该设计文件；不得删「完整可交付」必需要素）。
- 产物集：生产必需 = pacman 桌面包 + `server/x86_64/{crm-server,crm-backup,crm-dr}` + migrations + systemd/env + proxy + `web/dist` + source + docs + licenses + SBOM + SHA256SUMS/MANIFEST/BUILD-INFO；`crm-seed`/`crm-perf` 为可选开发工具，不进入生产必需集。
- 发布凭据：`origin` = `https://github.com/cloudy-wong/crm-car.git`；R0 **未**验证/未使用任何凭据、未推送、未建远端 Release。`git push`/GitHub Release 仅在凭据可用且用户授权时于 R6 执行，否则 R6 在 `STATE.md` 记 blocked；本地 `v0.1.0` tag 必须可复核。
- CI：`.github/workflows` 可选、不阻塞发行，R1/R6 再定（默认不新增）。
- R2 前置：`tauri`/`cargo tauri` 缺失（§7.2），R2 必须先安装/提供 CLI 或采用等价可复现构建路径，缺工具须非 0 失败。
- 以上为 R0 对契约默认值的确认；无需要用户裁决的新阻塞（凭据项在 R6 处理）。
