# 发行状态（唯一进度源）

> 读法：先看「当前单元」，再看对应 `ROADMAP.md` 单元与 `TASKS.md` 验收；会话结束必须更新本文件。
> 更新时间：2026-12-17（0.2.0 平台客户端发行完成；`master`、`v0.2.0` tag 与 GitHub Release 已发布）。
> 历史记录：2026-12-15 R6 完成 `v0.1.0` 组装与发布（保留于下文）。

## 0.2.0 平台客户端发行（2026-12-17，已完成）

- 代码基线：`0d7d01f`（`feat: 增加 Windows/Android 在线客户端并准备 0.2.0 发行`）；合并了
  `fix/ui-quality-remediation`（`730d525`）、profile 修复（`35c98aa`）与平台客户端变更。
- 构建：干净树执行 `bash scripts/release.sh` exit 0（853s；`head_commit=0d7d01f7d1e59e613abd7c8ad3800875a9db0fe5`、
  `worktree_clean=yes`），产出 `dist/r2/`；`bash scripts/release/assemble-release.sh` exit 0，
  组装 `dist/crm-car-v0.2.0/`（52 文件、51 项 `SHA256SUMS`、50 行 `MANIFEST.md`），
  `--verify dist/crm-car-v0.2.0` 再通过。
- 客户端：Windows x64 NSIS `CRM-Car_0.2.0_x64-setup.exe`（1,786,215 字节，未签名）；
  Android universal APK `CRM-Car_0.2.0_universal.apk`（22,268,240 字节，v2/v3 签名，
  证书 SHA-256 `4f85029d7afe747e629d80c4b4f84831bfafa2d51c241f122ed7641f53c15f2a`）。
- 验证：`cargo test --workspace` 317/0、Web 45/9、desktop 9/0、Windows/Android 壳各 2/0；
  `static_check.py` ok=true；`verify.py` 自检与主报告 exit 0、硬错误 0；`docs/release` 检查
  PASS（path_refs=1406、links=160、versions=8、expected_version=0.2.0）；Android API 37
  x86_64 模拟器完成权限→登录→强制改密→账户页，最终签名 APK 再次安装登录通过。
- 证据：`deliverables/evidence/platform-clients/`、`deliverables/平台客户端与0.2.0发行报告.md`、
  `target/logs/release-0.2.0.log`、`target/logs/assemble-0.2.0.log`。
- 远端发布：`git push --atomic origin master fix/ui-quality-remediation feat/platform-clients v0.2.0`
  成功；annotated tag `v0.2.0` → `0d7d01f7d1e59e613abd7c8ad3800875a9db0fe5`；
  <https://github.com/cloudy-wong/crm-car/releases/tag/v0.2.0> 已发布 6 项资产：
  `crm-car-v0.2.0.tar.gz`、`CRM-Car_0.2.0_x64-setup.exe`、`CRM-Car_0.2.0_universal.apk`、
  `crm-car-bin-0.2.0-1-x86_64.pkg.tar.zst`、`crm-car-0.2.0-src.tar.gz`、
  `crm-car-v0.2.0-assets.sha256`；`gh release view v0.2.0` 核对摘要与本地一致。
- 未测边界：Windows 真实主机运行与 Authenticode 签名、Android 真实 ARM 设备/Android 24–36、
  Android 导出 UI 全链路文件落盘、Windows/Android 离线本地库/DPAPI/后台同步均未测或不交付；
  见 `docs/release/KNOWN-LIMITATIONS.md` §5 与 `deliverables/evidence/platform-clients/gate.txt`。
- 下一步：如需新功能或离线客户端，先更新契约/需求基线再立项；不自动排期。

## 当前单元

**R6 · 组装与发布**（**完成（worker 阶段 B）**；R0–R6 全部单元完成；会话链已停）。

- 本单元完成：prep 提交 `81aadb9`（`REL.R6-prep`）后干净树执行 `bash scripts/release.sh` exit 0（309s；`dist/r2/BUILD-INFO` `head_commit=81aadb9279f16466aa120558d521c01b2478ff1b`、`worktree_clean=yes`、`build_start_utc=2026-12-15T05:07:56Z`、`build_end_utc=2026-12-15T05:13:05Z`）；`bash scripts/release/assemble-release.sh`（默认严格模式，stage HEAD=当前 HEAD、工作树干净）exit 0，生成 `dist/crm-car-v0.1.0/`（49 文件、48 项 `SHA256SUMS`、47 行 `MANIFEST.md`）；`--verify dist/crm-car-v0.1.0` exit 0（`sha256sum_rc=0 ok=48 failed=0`、MANIFEST/SHA256SUMS 自洽、扫描 0 命中）；篡改反例（复制到临时目录改 1 字节）exit 1 且原包哈希未变；`bash release/scripts/full-gate.sh r6` PASS（cargo 316/0、Web 30、desktop 8、tsc/fmt/fmt_desktop 0 字节、static ok=true checked=14、verify hard=[] warnings=[]、workspace PASS）。
- 关键哈希（最终包）：pacman `fd2b74d034253177b0c71d8d50e981f79182349b4bc621c9844dee89f8c43209`；源码归档 `7b18374329cb3bc5532e631ed7d762576d1a63e2e1cce6f7195996b1e8f781dc`；`SHA256SUMS` `a87511bde9fe9c585d5e8e86de0c3c09cfc1f1d554b3ad955986165563414ed3`；`MANIFEST.md` `7a57f197a0a27d78f534561475bf739dd4164a1ba31908b231a81dfb09b4577f`；`README.md` `55ff9a768e5fe208dd4768256fa4adb71b275e1636f44eebd1d9cf5f51f479b1`。
- 出口状态：发行包自校验/篡改反例/扫描与 `full-gate.sh r6` 已通过；独立 verifier PASS（2026-12-15，只读复核 + 独立复跑 `--verify`/`sha256sum -c`/篡改反例/full-gate r6）；主会话已提交 `REL.R6`、创建 annotated tag `v0.1.0`（指向含发行文档的提交，不 force-update 既有 tag）。用户 2026-12-15 明确授权后，已执行 `git push --atomic origin master rel.r0 rel.r1 rel.r2 rel.r3 rel.r4 rel.r5 v0.1.0`；README 发布状态更新提交 `53550c7` 已推送；`v0.1.0` tag 指向 `781d9fc`；远端 `master` 以 `git ls-remote` 为准；README/发行文档已更新并推送。GitHub Release v0.1.0 已发布并上传资产。
- 下次第一条命令：复核用 `bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r6`；收口已完成（`REL.R6` + annotated tag `v0.1.0`）；发布已执行（`master` + 发行标签）；GitHub Release v0.1.0 已发布并上传资产。
- 会话链：**已停链**；`queue/CHAIN` = `enabled=0, next=R6, max_units=6`；R0–R6 已于 2026-12-15 全部完成（`REL.R0`+`rel.r0` … `REL.R5`+`rel.r5`、`REL.R6`+`v0.1.0`）。R6 由一次性 schedule `schedule-aa1289d8-0a9d-4dca-9e32-ede29d79c0d1`（`target:new`，2026-12-15 12:32:55 +08:00，见 `queue/r6.lock`）启动；R6 完成即停链；无下一单元。

## 单元状态

| 单元 | 标题 | 状态 | 证据 | tag |
|---|---|---|---|---|
| R0 | 复核缺口与契约定稿 | **完成（verifier PASS）** | `evidence/r0/` | `rel.r0` |
| R1 | 版本与分发元数据 | **完成（verifier PASS）** | `evidence/r1/` | `rel.r1` |
| R2 | 可复现构建与产物生产 | **完成（verifier PASS）** | `evidence/r2/` | `rel.r2` |
| R3 | 部署件与运维文档 | **完成（verifier PASS）** | `evidence/r3/` | `rel.r3` |
| R4 | 发行文档与声明 | **完成（verifier PASS）** | `evidence/r4/` | `rel.r4` |
| R5 | 验证与安装演练 | **完成（独立 verifier PASS；含 R5F 修复）** | `evidence/r5/` | `rel.r5` |
| R6 | 组装与发布 | **完成（独立 verifier PASS；发行包自校验/篡改反例/扫描与 full-gate r6 PASS）** | `evidence/r6/` | `v0.1.0` |

## 已完成

- **R6（2026-12-15）**：新增 `scripts/release/assemble-release.sh`（assemble/--verify/--dry-run；校验暂存 `SHA256SUMS`、`BUILD-INFO` 版本与基线 HEAD=当前 HEAD、工作树干净；清理旧输出→复制产物/部署件/文档→生成包内 `README.md`/`MANIFEST.md`/`SHA256SUMS`→自校验+扫描；失败非 0 并清理部分输出）；最终文档更新 `docs/release/{RELEASE-NOTES,README,INSTALL,UPGRADE,ROLLBACK,DEPLOY}.md`、`CHANGELOG.md`、`README.md`/`README.zh-CN.md` 发行状态段（prep 提交 `81aadb9`）。干净树 `bash scripts/release.sh` exit 0（309s、HEAD `81aadb9`、`worktree_clean=yes`；pacman `fd2b74d0…`、源码 `7b183743…`（505 项）、阶段 `dist/r2/SHA256SUMS` 25 项 `db419b9a…`）；`bash scripts/release/assemble-release.sh` exit 0 生成 `dist/crm-car-v0.1.0/`（49 文件/48 项 SHA/47 行 MANIFEST/包内文档与仓库逐字节一致/扫描 0 命中；源码归档 2 处既有测试常量已白名单）；`--verify` exit 0（48/48 OK、MANIFEST/SHA256SUMS 自洽）；篡改反例 exit 1（原包未变）；`full-gate.sh r6` PASS（cargo 316 passed/0 failed、Web 30、desktop 8、tsc/fmt/fmt_desktop 0、static ok=true checked=14、verify 硬错误 0 warnings=[]、workspace PASS）；`docs/release` 一致性 checker 当前工作区/干净检出均 exit 0；`check-versions.sh` exit 0。用户 2026-12-15 授权后已推送 master 与发行标签 rel.r0…rel.r5、v0.1.0（publish.log）；GitHub Release v0.1.0 已发布并上传资产；独立 verifier PASS（只读复核 + 独立复跑 `--verify`/`sha256sum -c`/篡改反例/full-gate r6；findings 仅 1 条待收口（已收口）+3 条建议）；提交 `REL.R6`、annotated tag `v0.1.0`。证据 `evidence/r6/SUMMARY.md`、`handoff/r6.md`。未测边界同 `KNOWN-LIMITATIONS.md` 17 条（R6 未改变其状态）。
- **R5（2026-12-15，含用户授权 R5F 修复）**：初测发现桌面首登 `platform:"desktop"` 与迁移 CHECK 冲突（`POST /sync/devices` 500、本地 `/health` 不启动），按失败停链并提交 `022edcf` 快照。用户授权 R5F 后，commit `bdf8106` 仅改 `desktop/src-tauri/src/lib.rs`（改发 `"linux"`、同步 mock/断言、枚举注释）；干净树 `bash scripts/release.sh` exit 0（246s、HEAD `bdf8106`、worktree_clean=yes、pacman sha `e8694df9…`、源码 sha `ca715e54…`、`SHA256SUMS` sha `34d1b2f0…`、25 项自校验）；`bash scripts/release-verify.sh all` exit 0（install/smoke/checksums/scan：隔离 root 真实 pacman -U/-R、10/10 文件哈希、安装路径桌面首登 + `/health` 200 + 托盘、`crm-backup` tick/verify、SHA 25/25 与篡改反例、扫描禁带/密钥 0）；`full-gate.sh r5` PASS（cargo 316/0、Web 30、desktop 8、tsc/fmt 0、static ok=true checked=14、verify 硬错误 0、workspace PASS）；独立 verifier PASS；提交 `REL.R5`、tag `rel.r5`。未测：真实系统根安装、真实 systemd/nginx/Caddy/TLS、`crm-dr` 真实后端与桌面全量业务 UI。
- **R4（2026-12-15）**：新增 `docs/release/{INSTALL.md,UPGRADE.md,ROLLBACK.md}`（桌面 pacman/服务端 systemd/Web 反代安装、备份先行升级 `user_version=6`、代码/备份/DR/桌面 profile 回滚）与 `scripts/release/check-release-docs.py`（唯一白名单扩展：校验四处版本、路径/互链/`CRM_*` 环境变量/占位符/`crm-dr` CLI flag；被忽略的构建产物根缺失时跳过并计 skipped）；更新 `DEPLOY.md` 统稿、`RELEASE-NOTES.md`、`KNOWN-LIMITATIONS.md`（17 条原样保留 + Windows/Android 不交付、deb/rpm/AppImage 不做）、`docs/release/README.md`、`CHANGELOG.md`、中英文 README 发行段；校验正例 exit 0（path_refs=1314、links=153、skipped=0、crm_dr 15 命令/21 flag），反例（缺失引用、未知 env、crm-dr 位置参数/未知 flag）均 exit 1 检出，干净检出正例 skipped=61；`full-gate.sh r4` PASS（cargo 316 passed/0 failed、Web 30、desktop 8、tsc/fmt 0、static ok=true checked=14、verify 硬错误 0 warnings=[]、workspace PASS）；独立 verifier 首轮 FAIL（1 严重：`ROLLBACK.md` 的 `crm-dr` 归档位置参数与实现只认 `--archive` 不符；1 一般：checker 干净检出假失败；2 建议），worker 修复后 fresh verifier 复核 PASS（无新问题）；提交 `REL.R4`，tag `rel.r4`。未测：真实主机安装/systemd/反代与 TLS/备份与 DR 恢复（留 R5），17 条未测状态未改。
- **R3（2026-12-15）**：新增 `scripts/systemd/crm-server.service`（非 root `crm`、`EnvironmentFile`、`LoadCredential=crm_key`、`StateDirectory`、`Restart`、最小加固 + `ReadWritePaths`）、`crm-server.env.example`（无密钥/默认口令，警示代码缺省回退）、`scripts/proxy/{nginx.conf,caddy.Caddyfile,runtime-config.js,install-web.sh}`（同源静态、`/api` 剥离、TLS、200MiB、运行期 API base 注入）、`docs/release/DEPLOY.md`；冒烟 `/health` 200、admin 首启登录 200、`/auth/me` 200、0644 key exit 2 且不建库、隔离 root `systemd-analyze verify` exit 0；`full-gate.sh r3` PASS（cargo 316 passed/0 failed、Web 30、desktop 8、tsc/fmt 0、static ok=true checked=14、verify 硬错误 0 warnings=[]、workspace PASS）；独立 verifier PASS（4 项文档/配置 findings 已修正并复核 PASS，复现脚本建议留 R5）；提交 `REL.R3`，tag `rel.r3`。未测：真实 nginx/Caddy 语法/TLS、真实 systemd 实例、备份恢复与 crm-dr 后端。
- **R2（2026-12-15）**：新增 `scripts/release.sh`（从仓库根一条命令：预检/版本断言/web 构建 → `cargo build --release --workspace --bins --locked`（含 `crm-dr`）→ Tauri CLI 2.13.1 + `makepkg` pacman 包 → `git archive HEAD` 源码归档；默认要求干净工作树、失败非 0；pnpm 经 corepack 固定 12.15.0；产物输出 git 忽略的 `dist/r2/`，含 BUILD-INFO/MANIFEST/SHA256SUMS；反例：缺 makepkg/缺前端 dist/缺 `crm-dr`/脏工作树/pnpm 版本不符均 exit 1 且原因清晰）；主会话独立干净 clone（无 target/node_modules/dist）默认 `bash scripts/release.sh` exit 0、453s、`worktree_clean=yes`、源码归档 479 项含脚本、`sha256sum -c` 25 项 PASS；`full-gate.sh r2` PASS（cargo 316 passed/0 failed、Web 30、desktop 8、tsc/fmt 0、static ok=true checked=14、verify 硬错误 0、workspace PASS）；独立 fresh verifier PASS（3 条建议：提交后干净树复跑、补版本不符反例、脚本 `set -e` 建议）；提交 `REL.R2`，tag `rel.r2`；提交后在主仓库干净树复跑 `bash scripts/release.sh` exit 0（179s、clean=yes、tags=rel.r2）。
- **R1（2026-12-15）**：版本四处一致断言 `scripts/release/check-versions.sh`（正例 exit 0；隔离副本改 `web/package.json` 反例 exit 1 并指出该文件）；`CHANGELOG.md`、`docs/release/{RELEASE-NOTES.md,KNOWN-LIMITATIONS.md,THIRD-PARTY-NOTICES.md,SBOM.json,README.md}` 索引；`KNOWN-LIMITATIONS.md` 逐条照录报告 §10.2 的 17 条（未测 13/部分 2/不做 1/不交付 1）；`scripts/release/gen-third-party.py` 离线生成（SBOM 860 组件 = Rust 600 + npm 260，UNKNOWN 190；固定 `--timestamp` 重跑逐字节 diff=0）；README 中英文发行段与索引；根 `.gitignore` 增加 `/dist/`；`full-gate.sh r1` PASS（cargo 316 passed/0 failed、web 30、desktop 8、tsc/fmt 0、static ok=true checked=14、verify 硬错误 0、workspace PASS）；独立 fresh verifier PASS（仅 2 条建议，权限已统一 644、CHANGELOG 措辞已微调）；提交 `REL.R1`，tag `rel.r1`。
- **R0（2026-12-15）**：`AUDIT.md` 复核定稿（§1–§5 按实测修正、§7 复核记录含 20 条命令/退出码/计数、§7.5 契约/布局/凭据策略确认、§7.4 偏差与新增风险）；`EXECUTION-CONTRACT.md` §2 仅事实校正；`evidence/r0/SUMMARY.md`；`handoff/r0.md`；`full-gate.sh r0` PASS（cargo 316 passed/0 failed、web 30、desktop 8、tsc/fmt 0、static ok=true checked=14、verify selftest ok、verify report ok hard=[] warnings=[]、workspace PASS）；独立 fresh verifier PASS（只读复核+独立复跑门禁）；提交 `REL.R0`，tag `rel.r0`。
- 工作区交付（2026-12-15）：按 S9 形态建立本工作区（入口、契约、审计、路线图、任务、角色提示词、单元任务包、门禁脚本、证据/交接/队列目录）。
- 既有 S9 状态只读：`s9/STATE.md`、`docs/STATUS.md`、`deliverables/施工与验收报告.md`。报告 §10.2 未测清单（17 条）必须在发行说明中如实保留。

## 基线（R4 完成确认）

- R4 收口提交为 `REL.R4`，tag `rel.r4`；随后由 `REL.chain` 记录 R5 调度；`rel.r0`–`rel.r3` 保留；tag `s9` → `4f8531e` 未动；R5 开工前 `git status --short` 应为空。
- 全量门禁（R4 完成，2026-12-15）：workspace 316 passed / Web 30 / desktop 8 / tsc、fmt 0 / static ok=true checked=14 / verify 硬错误 0 warnings=[] / workspace PASS；`python3 scripts/release/check-release-docs.py` exit 0；证据 `release/evidence/r4/SUMMARY.md`。
- 版本四处为 `0.1.0`：根 `Cargo.toml`、`desktop/src-tauri/Cargo.toml`、`desktop/src-tauri/tauri.conf.json`、`web/package.json`；断言 `bash scripts/release/check-versions.sh`。
- 构建入口：`bash scripts/release.sh`（默认要求干净工作树；`RELEASE_ALLOW_DIRTY=1` 仅受控覆盖并记 BUILD-INFO）；产物在 git 忽略的 `dist/r2/`：pacman 包、`server/x86_64/{crm-server,crm-backup,crm-dr}`（+`optional/{crm-seed,crm-perf}`）、web/dist、源码归档、`BUILD-INFO`/`MANIFEST.md`/`SHA256SUMS`。当前 `dist/r2/` 为提交后干净树构建（HEAD=`b57c6a1…`、tag=`rel.r2`、`worktree_clean=yes`、179s）：pacman `f0433d6a…`、crm-server `b4d866e5…`、crm-backup `6b46c436…`、crm-dr `107b2eda…`、源码 `7753b9f1…`（479 项含 `scripts/release.sh`）、`SHA256SUMS` `0a306e16…`；完整清单见 `evidence/r2/SUMMARY.md`。
- R2 工具链事实：Tauri CLI 通过 `npx --yes --prefer-offline @tauri-apps/cli@2.13.1` 固定（不要求 PATH 有 `tauri`）；pnpm 通过 `COREPACK_HOME=target/corepack` + `corepack prepare pnpm@12.15.0 --activate` 固定；首次解析依赖 npm registry（缓存 `target/npm-cache`、`target/corepack`）；PKGBUILD 由脚本确定性把 `cp -a` 改为 `cp -a --no-preserve=ownership`。跨路径 server 二进制 hash 不同、pacman 含 `builddate`，非逐字节可复现（已如实记录）。
- 发行元数据入口：`CHANGELOG.md`、`docs/release/*`、`scripts/release/{check-versions.sh,gen-third-party.py}`；`KNOWN-LIMITATIONS.md` 已逐条整理报告 §10.2 的 17 条，是 R4 的直接输入。
- 部署入口（R3）：`scripts/systemd/crm-server.service`、`scripts/systemd/crm-server.env.example`、`scripts/proxy/{nginx.conf,caddy.Caddyfile,runtime-config.js,install-web.sh}`、`docs/release/DEPLOY.md`；冒烟与 0644 反例证据 `release/evidence/r3/SUMMARY.md`。
- 发行文档入口（R4）：`docs/release/{INSTALL,UPGRADE,ROLLBACK,DEPLOY,RELEASE-NOTES,KNOWN-LIMITATIONS,THIRD-PARTY-NOTICES,README}.md`、`docs/release/SBOM.json`、`scripts/release/check-release-docs.py`；`crm-dr verify/restore` 归档必须用 `--archive <归档路径>`（实现忽略位置参数；usage 文本 `[ARCHIVE]` 与实现不一致已如实记录，代码侧待后续修正）。

## 基线（R6 完成确认）

- R6 构建基线：prep 提交 `81aadb9`（`REL.R6-prep`）；`dist/r2/BUILD-INFO` `head_commit=81aadb9279f16466aa120558d521c01b2478ff1b`、`worktree_clean=yes`；最终发行包 `dist/crm-car-v0.1.0/`（git 忽略）由 `bash scripts/release/assemble-release.sh` 严格模式（stage HEAD=当前 HEAD、工作区干净、无覆盖）组装，`MANIFEST.md` 记录构建/组装信息与覆盖状态 `dirty=no stale=no`。
- R6 全量门禁（2026-12-15）：cargo 316 passed / 0 failed（57 个 test result）、Web 30、desktop 8、tsc/fmt/fmt_desktop 0 字节、static `ok=true checked=14 failures=[]`、verify selftest ok、verify report `ok=true hard_failures=[] warnings=[]`、workspace PASS；`python3 scripts/release/check-release-docs.py` 当前工作区/隔离干净检出（skipped_build_refs=101）均 exit 0；`bash scripts/release/check-versions.sh` exit 0。
- 最终发行包事实：49 文件；`SHA256SUMS` 48 项（覆盖除自身外全部文件），`MANIFEST.md` 47 行（不列自身与 `SHA256SUMS`）；包内 `docs/*` 与仓库 `docs/release/*`、`CHANGELOG.md`、`licenses/LICENSE` 逐字节一致；解包 pacman 13 文件、web-dist 3 文件与 `web/dist` 一致；源码归档 505 项、禁带文件名/私钥头/临时库日志密钥 0（既有测试/文档 2 处 64-hex 常量按白名单报告）；`crm-seed`/`crm-perf` 仅在 `server/x86_64/optional/`，不进生产必需集。哈希：pacman `fd2b74d034253177b0c71d8d50e981f79182349b4bc621c9844dee89f8c43209`、源码归档 `7b18374329cb3bc5532e631ed7d762576d1a63e2e1cce6f7195996b1e8f781dc`、`SHA256SUMS` `a87511bde9fe9c585d5e8e86de0c3c09cfc1f1d554b3ad955986165563414ed3`。
- 收口结果（主会话）：已提交 `REL.R6`、已创建 annotated tag `v0.1.0`（指向含发行文档的提交；未 force-update 既有 `s9*`/`rel.*` tag）；独立 verifier PASS（发布前最后一次）；未提交 `dist/`、日志、密钥、临时库。
- 证据：`release/evidence/r6/SUMMARY.md`（原始日志 `*.log` 被 git 忽略）、`release/handoff/r6.md`。

## 阻塞 / 待用户决策

- 发布已执行（2026-12-15，用户授权）：`git push --atomic origin master rel.r0 rel.r1 rel.r2 rel.r3 rel.r4 rel.r5 v0.1.0` 成功；首次 push 后远端 `master` 为 `781d9fc`；README 发布状态提交 `53550c7` 已推送；`v0.1.0` tag 指向 `781d9fc`，`rel.r0`…`rel.r5` 已推送；远端 `master` 以 `git ls-remote` 为准（`release/evidence/r6/publish.log`）。GitHub Release v0.1.0 已发布并上传资产：<https://github.com/cloudy-wong/crm-car/releases/tag/v0.1.0>（`crm-car-v0.1.0.tar.gz`、`crm-car-bin-0.1.0-1-x86_64.pkg.tar.zst`、`crm-car-0.1.0-src.tar.gz`、`crm-car-v0.1.0-assets.sha256`）。
- R5 的 platform 契约阻塞已通过 `bdf8106` 修复、干净树重组装并复测通过；原失败证据在停链快照 `022edcf` 与 `pre-fix-install.log`。
- R1 无新增阻塞：190 条依赖本地无许可元数据已如实标 `UNKNOWN（本地无 license 元数据）`，非阻塞；完整缓存环境可重跑生成器补齐。
- R2 前置已解除：`tauri` CLI 通过固定版本 npx 解析、pnpm 经 corepack 固定；首次解析依赖网络，缓存落 `target/`（全新断网环境未测，非阻塞）。R2 产物仅含构建层；R3 部署件/R4 文档/R5 演练/R6 组装已完成。
- R3 无新增阻塞：本机无 nginx/caddy、无 `crm` 用户/root，反代真实语法/TLS 与真实 systemd 启动未测；已写入 `DEPLOY.md` §9 与 `evidence/r3/`。`crm-dr` 当前从 `dr.toml` 读取 S3/SFTP 凭据，与 `s9/design/dr.md` 的 LoadCredential 设计差异已在 DEPLOY §7 标注，留 R4/R5 如实记录。
- R4 无新增阻塞：文档一致性脚本的构建产物路径引用在对应产物根缺失时跳过（干净检出正例 skipped=61），根存在时仍校验；真实主机安装/systemd/反代/TLS/备份与 DR 恢复留 R5；`crm-dr` usage 文本 `[ARCHIVE]` 与实现 `--archive` 不一致属代码侧，R4 未改业务代码，已在 `ROLLBACK.md`/`DEPLOY.md` 如实记录。
- R6 发布已完成 `git push` 与发行标签推送；GitHub Release v0.1.0 已发布并上传资产；最终 `v0.1.0` tag 已创建并推送。
- R0 已确认契约默认值（记 DESIGN §5）：版本保持 `0.1.0`；发行布局采用 `design/RELEASE-LAYOUT.md`；`crm-seed`/`crm-perf` 不进生产必需集；`.github/workflows` 可选、默认不新增；布局可在 R1/R2/R3 细化并回写设计文件。

## 会话日志

| 日期 | 单元 | 结果 | 下次第一条命令 |
|---|---|---|---|
| 2026-12-15 | 工作区交付 | 完成（审计初稿、契约、路线图、任务、提示词、脚本） | 读 `release/README.md` → `release/STATE.md` → `release/prompts/units/r0.md` |
| 2026-12-15 | R0 复核缺口与契约定稿 | 完成：worker + 独立 verifier PASS；full-gate r0 PASS（316/30/8）；`REL.R0` + `rel.r0` | `bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r1` |
| 2026-12-15 | R1 版本与分发元数据 | 完成：worker + 独立 verifier PASS；full-gate r1 PASS（316/30/8）；`REL.R1` + `rel.r1`；证据 `evidence/r1/` | `bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r2` |
| 2026-12-15 | R2 可复现构建与产物生产 | 完成：worker + 独立 verifier PASS；full-gate r2 PASS（316/30/8）；`REL.R2` + `rel.r2`；证据 `evidence/r2/` | `bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r3` |
| 2026-12-15 | R3 部署件与运维文档 | 完成：worker + 独立 verifier PASS；full-gate r3 PASS（316/30/8）；`REL.R3` + `rel.r3`；证据 `evidence/r3/` | `bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r4` |
| 2026-12-15 | R4 发行文档与声明 | 完成：worker + 独立 verifier PASS；full-gate r4 PASS（316/30/8）；checker 正例/反例通过；`REL.R4` + `rel.r4`；证据 `evidence/r4/` | `bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r5` |
| 2026-12-15 | R5 验证与安装演练 | 完成（含用户授权 R5F）：初测 FAIL/停链（`022edcf`）→ 修复 `bdf8106` → 干净树重建 246s → `release-verify.sh all` exit 0、`full-gate.sh r5` PASS（316/30/8）、安装路径桌面首登/`/health` 200；独立 verifier PASS；提交 `REL.R5`、tag `rel.r5`；证据 `evidence/r5/`、`handoff/r5.md` | 按 CHAIN 调度 R6；R6 入口：`bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r6` |
| 2026-12-15 | R6 组装与发布 | 完成：worker 阶段 B + 独立 verifier PASS；prep `81aadb9` → 干净树 `bash scripts/release.sh` exit 0（309s、clean=yes、HEAD `81aadb9`）→ `bash scripts/release/assemble-release.sh` 严格模式 exit 0（`dist/crm-car-v0.1.0/`：49 文件/48 项 SHA/47 行 MANIFEST/扫描 0 命中）→ `--verify` exit 0（48/48 OK）→ 篡改反例 exit 1 → `full-gate.sh r6` PASS（316/30/8）；提交 `REL.R6`、annotated tag `v0.1.0`；发布已执行（master + 发行标签已推送；GitHub Release v0.1.0 已发布并上传资产）；证据 `evidence/r6/`、`handoff/r6.md` | 停链（`enabled=0, next=R6`）；无下一单元；GitHub Release v0.1.0 已发布；复核：`bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r6` |
| 2026-12-15 | R6 发布动作（用户授权） | 推送 `master` 与发行标签 `rel.r0`…`rel.r5`、`v0.1.0` 到 GitHub；README 发布状态更新已推送（提交 `53550c7`）；`v0.1.0` tag 指向 `781d9fc`；远端 `master` 以 `git ls-remote` 为准；README/README.zh-CN.md 增加 3 张 CRM-Car 运行截图（`docs/images/`）；RELEASE-NOTES、CHANGELOG、STATE 更新为已发布；GitHub Release v0.1.0 已发布并上传资产（4 项） | 复核：`bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r6`；Release 已发布 |
| 2026-12-15 | 链控制（非单元） | R6 完成即停链：`queue/CHAIN enabled=0, next=R6, max_units=6`；无下一单元（R0–R6 完成） | 不再调度新单元；如需发布须用户明确授权 |
| 2026-12-15 | 链控制（非单元） | R5 PASS 后恢复链并调度 R6；`queue/CHAIN enabled=1, next=R6, max_units=6`；R6 调度 `schedule-aa1289d8-0a9d-4dca-9e32-ede29d79c0d1`（见 `queue/r6.lock`） | 新会话按 `release/CHAIN.md` 读 STATE/CHAIN 开工，R6 完成即停链 |
| 2026-12-15 | 链控制（非单元） | 用户 2026-12-15 授权 R5F 修复与停链快照提交；停链快照 `022edcf` 已提交；修复中 `queue/CHAIN` 保持 `enabled=0, next=R5, max_units=6`；未调度 R6 | 复测与独立 verifier PASS 后恢复链 |
| 2026-12-15 | 链控制（非单元） | R4 PASS 后调度 R5；`queue/CHAIN enabled=1, next=R5, max_units=6`；R5 调度 `schedule-c0f2a48d-29c7-463d-a56a-8dbd3664b0e2`（见 `queue/r5.lock`） | 新会话按 `release/CHAIN.md` 读 STATE/CHAIN 开工，PASS 后调度下一单元 |
| 2026-12-15 | 链控制（非单元） | R3 PASS 后调度 R4；`queue/CHAIN enabled=1, next=R4, max_units=6`；R4 调度 `schedule-5f04cae9-9722-4650-88f1-6e499cea9b1d`（见 `queue/r4.lock`） | 新会话按 `release/CHAIN.md` 读 STATE/CHAIN 开工，PASS 后调度下一单元 |
| 2026-12-15 | 链控制（非单元） | R2 PASS 后调度 R3；`queue/CHAIN enabled=1, next=R3, max_units=6`；R3 调度 `schedule-a7cd1e9b-e1a4-465c-8ac5-b7d65b2d3513`（见 `queue/r3.lock`） | 新会话按 `release/CHAIN.md` 读 STATE/CHAIN 开工，PASS 后调度下一单元 |
| 2026-12-15 | 链控制（非单元） | 用户授权开启 R1–R6；`queue/CHAIN enabled=1, next=R1, max_units=6`；R1 调度 `schedule-1d3b206b-384d-4d8d-8595-e42cf26c2a3a`（见 `queue/r1.lock`） | 新会话按 `release/CHAIN.md` 读 STATE/CHAIN 开工，PASS 后调度下一单元 |
| 2026-12-15 | 链控制（非单元） | R1 PASS 后调度 R2；`queue/CHAIN enabled=1, next=R2, max_units=6`；R2 调度 `schedule-8116c58f-1f98-41f9-8790-c8e3d07ff5a4`（见 `queue/r2.lock`） | 新会话按 `release/CHAIN.md` 读 STATE/CHAIN 开工，PASS 后调度下一单元 |

## 开工前检查

- 仓库在工作区外必须干净（`git status` 只应看到本工作区与预期改动）；不要有其他会话在改同一仓库。
- 不读/改 `requirements/`（只读输入）、`specs/`（只读）、`crm-car-design/`（用户私有，禁止读写）。
- 不修改既有 `s9*` tag；不提交二进制、日志、密钥、token、临时库（发行产物放 git 忽略的 `dist/`）。
- 发现契约与现场冲突：先写 `STATE.md` 阻塞项并问用户，不擅自扩范围。
