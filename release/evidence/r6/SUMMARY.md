# R6 组装与发布摘要（2026-12-15）

- 单元：R6 组装与发布（fresh worker；未改业务代码/`requirements/`/`specs/`/`s9/`/既有 `s9*` tag/`deliverables/evidence/` 既有证据；收口提交 `REL.R6` 与 annotated tag `v0.1.0` 已由主会话执行）。
- 结论：**完成（worker 阶段 A+B）**。prep 提交 `81aadb9` 后在干净树重建 `dist/r2/` 并组装最终发行包 `dist/crm-car-v0.1.0/`；自校验、篡改反例、扫描与 `full-gate.sh r6` 全部通过。发布动作已执行（2026-12-15 用户授权后推送 `master` 与发行标签；GitHub Release v0.1.0 已发布并上传资产）。
- 基线：HEAD `81aadb9279f16466aa120558d521c01b2478ff1b`（`REL.R6-prep`；prep 内容含组装脚本与最终发行文档）；工作树在构建/组装时干净；`dist/r2/BUILD-INFO` `head_commit=81aadb9279f16466aa120558d521c01b2478ff1b`、`worktree_clean=yes`、`build_start_utc=2026-12-15T05:07:56Z`、`build_end_utc=2026-12-15T05:13:05Z`、`head_tags=none`。

## 阶段 A（prep，已提交于 `81aadb9`）

- 新增 `scripts/release/assemble-release.sh`（`assemble` 默认 / `--verify <目录>` / `--dry-run`；`--stage-dir`/`--out-dir` 可覆盖；`RELEASE_ALLOW_DIRTY=1`、`RELEASE_ALLOW_STALE_STAGE=1` 仅受控预览并记录到 `MANIFEST.md`）。
  - 组装前：暂存 `SHA256SUMS` 自校验与文件数覆盖、`BUILD-INFO` 版本、暂存基线 HEAD=当前 HEAD、工作树干净、`check-versions.sh`。
  - 组装：清理旧输出；复制 pacman 包、`server/x86_64/{crm-server,crm-backup,crm-dr}`、可选开发工具仅入 `server/x86_64/optional/{crm-seed,crm-perf}`（附说明，不进生产必需集）、迁移 SQL、systemd/环境模板、同源反代示例与 `install-web.sh`、`web/dist`、源码归档、`BUILD-INFO`、`licenses/LICENSE`、`docs/*`、根 `README.md`/`RELEASE-NOTES.md`/`CHANGELOG.md`；生成 `MANIFEST.md` 与 `SHA256SUMS`。
  - 组装后：布局必需项、二进制可执行、包内文档与仓库逐字节一致、`sha256sum -c`、MANIFEST/SHA256SUMS 覆盖与哈希自洽、禁带文件名/私钥头/64-hex 主密钥赋值扫描、解包 pacman（`.PKGINFO`、web-dist 与 `web/dist` 一致）与源码归档扫描、文档一致性 `check-release-docs.py`；失败非 0 并清理部分输出。
- 最终文档（prep）：`docs/release/{RELEASE-NOTES,README,INSTALL,UPGRADE,ROLLBACK,DEPLOY}.md`（R5/R6 最终状态、`dist/r2` 命令路径更新为 `dist/crm-car-v0.1.0/`、包内路径映射、48 项校验）、`CHANGELOG.md`（R5/R6 条目）、根 `README.md`/`README.zh-CN.md` 发行状态段（经主会话批准的精确扩展）。

## 阶段 B 命令、退出码与关键结果（最终）

| 命令 | 退出码 | 结果（日志） |
|---|---|---|
| `bash scripts/release.sh`（干净树，HEAD `81aadb9`；`release/evidence/r6/rebuild-release.log`） | **0** | 耗时 309s；`head_commit=81aadb9…`、`worktree_clean=yes`；pacman sha `fd2b74d034253177b0c71d8d50e981f79182349b4bc621c9844dee89f8c43209`；源码归档 505 项 sha `7b18374329cb3bc5532e631ed7d762576d1a63e2e1cce6f7195996b1e8f781dc`；server 3 二进制 sha `b4d866e5…`/`6b46c436…`/`107b2eda…`；web-dist 3 文件 tree sha `b92d1733…` 且包内一致；`dist/r2/SHA256SUMS` 25 项 `db419b9a…` 自校验 PASS |
| `bash scripts/release/assemble-release.sh`（默认严格模式；`assemble-release.log`） | **0** | stage HEAD=当前 HEAD `yes`、工作区干净 `yes`（`dirty=no stale=no`，无覆盖）；生成 `dist/crm-car-v0.1.0/`：49 文件、`SHA256SUMS` 48 项、`MANIFEST.md` 47 行；`sha256sum_rc=0 ok=48 failed=0`；`manifest_rows=47 checksums_entries=48 files=49 sha256sums_coverage=48/48 manifest_coverage=47/47`；`package_forbidden_name_hits=0`、`package_private_key_header_hits=0`、`package_hex_key_assignments=0`；解包 pacman 13 文件、`package_unpacked_forbidden_name_hits=0`、`package_unpacked_secret_content_hits=0`、`package_web_dist_matches_package=yes`；源码归档 505 项、`source_forbidden_name_hits=0`、`source_db_log_key_files=0`、`source_private_key_header_hits=0`、`source_hex_key_assignments=2`（`docs/STATUS.md`、`scripts/s8_4_install_test.sh` 既有固定测试常量，白名单报告）；内部 `check-release-docs.py` PASS（files=11 path_refs=1378 links=154 skipped=0 placeholders=0）；`RELEASE PACKAGE VERIFY PASS` |
| `bash scripts/release/assemble-release.sh --verify dist/crm-car-v0.1.0`（`verify-package.log`） | **0** | `sha256sum_rc=0 ok=48 failed=0`；manifest/checksums 自洽 47/48 与 48/48；扫描 0 命中；`RELEASE PACKAGE VERIFY PASS` |
| 篡改反例：复制发行包到临时目录，向 `web/dist/index.html` 追加 1 字节后 `--verify`（`tamper-counterexample.log`） | **1** | `web/dist/index.html: FAILED`、`FAIL: SHA256SUMS 自校验失败`、`RELEASE PACKAGE VERIFY FAIL`；原包该文件 sha 前后均为 `08b751db6ec336162be10bb4939d57397905f0bd3f44bdecbf0abcbadb820d46`（原包未改），临时副本已删除 |
| 直接 `cd dist/crm-car-v0.1.0 && LC_ALL=C sha256sum -c SHA256SUMS`（`sha256sum-check.log`） | **0** | 48 行 `OK`（48/48） |
| `bash scripts/release/assemble-release.sh --dry-run`（`dry-run.log`） | **0** | 只检查输入并打印将组装目标，不写/不删文件 |
| `bash release/scripts/full-gate.sh r6`（`full-gate-console.log`） | **0** | cargo **316 passed / 0 failed**（57 个 test result）；Web **30**；desktop **8**；tsc/fmt/fmt_desktop 0 字节；static `ok=true checked=14 failures=[]`；verify selftest ok；verify report `ok=true checked=58 hard_failures=[] warnings=[]`；workspace `WORKSPACE SELFCHECK PASS`；`RELEASE GATE PASS · r6` |
| `python3 scripts/release/check-release-docs.py`（最终收口后复核） | **0** | `files=11 versions=4 path_refs=1378 links=154 skipped_build_refs=0 placeholders=0 promises=0 absolute_paths=0` |
| `bash release/scripts/workspace-selfcheck.sh`（最终收口后复核） | **0** | `WORKSPACE SELFCHECK PASS` |
| `bash scripts/release/check-versions.sh` | **0** | 四处版本均为 `0.1.0` |

阶段 A 另已验证（预览日志保留）：`--dry-run` exit 0；暂存 HEAD 不符 → exit 1（`assemble-negative-stale.log`）；脏工作树（临时 stage 副本）→ exit 1（`assemble-negative-dirty.log`）；未知参数 → exit 2；隔离干净检出副本 `check-release-docs.py --root` exit 0（`skipped_build_refs=101`，`docs-clean-checkout-preview.log`）；预览组装/验证/篡改反例日志 `assemble-preview.log`、`verify-preview.log`、`tamper-preview.log`。

## 最终发行包事实与哈希

- 目录：`dist/crm-car-v0.1.0/`（git 忽略；布局按 `release/design/RELEASE-LAYOUT.md`，另含包内 `README.md`/`CHANGELOG.md`/`docs/CHANGELOG.md`；`crm-seed`/`crm-perf` 仅在 `server/x86_64/optional/`）。
- 生产必需集：pacman 包 + `server/x86_64/{crm-server,crm-backup,crm-dr}` + `web/dist` + 源码归档；包内 `docs/*` 与仓库 `docs/release/*`、根 `CHANGELOG.md`、`licenses/LICENSE` 逐字节一致（`--verify` 校验）。
- 包内 `MANIFEST.md`：版本 `0.1.0`/包名 `crm-car-bin`/pkgrel `1`；构建基线 `BUILD-INFO head_commit=81aadb9279f16466aa120558d521c01b2478ff1b`；当前仓库 HEAD 一致 `yes`；`worktree_clean=yes`；组装工作区干净 `yes`（`dirty_count=0`；覆盖 `dirty=no stale=no`）；组装时间 UTC `2026-12-15T05:13:24Z`；47 行逐文件字节数/SHA256/用途。
- 关键 SHA256：
  - pacman 包 `arch/x86_64/crm-car-bin-0.1.0-1-x86_64.pkg.tar.zst`：`fd2b74d034253177b0c71d8d50e981f79182349b4bc621c9844dee89f8c43209`
  - 源码归档 `source/crm-car-0.1.0-src.tar.gz`：`7b18374329cb3bc5532e631ed7d762576d1a63e2e1cce6f7195996b1e8f781dc`
  - `SHA256SUMS`（48 项）：`a87511bde9fe9c585d5e8e86de0c3c09cfc1f1d554b3ad955986165563414ed3`
  - `MANIFEST.md`：`7a57f197a0a27d78f534561475bf739dd4164a1ba31908b231a81dfb09b4577f`
  - `README.md`：`55ff9a768e5fe208dd4768256fa4adb71b275e1636f44eebd1d9cf5f51f479b1`
- 包内 `README.md` 写明版本/构建基线/发行状态（本地已组装，未 push/未创建 Release）、校验方式（`sha256sum -c SHA256SUMS`）、安装入口（`sudo pacman -U arch/x86_64/crm-car-bin-0.1.0-1-x86_64.pkg.tar.zst` 与 `docs/INSTALL.md`/`DEPLOY.md`）、已知限制（`docs/KNOWN-LIMITATIONS.md` 17 条保持未测/部分/不做/不交付状态）与包内导航/路径映射。
- 构建可复现性事实（沿用 R2）：同路径 server 3 二进制与 web-dist tree hash 可重复；pacman 因 `builddate` 等元数据、源码归档因 HEAD 变化，非逐字节可复现；跨路径 server 二进制 hash 不同（已如实记录）。

## 工作树与收口状态

- 阶段 B 构建/组装时 `git status --short` 为空（`81aadb9` 干净树）；之后仅更新收口文件：`release/STATE.md`、`release/ROADMAP.md`、`release/TASKS.md`（R6 勾选）、`release/queue/CHAIN`（`enabled=0, next=R6, max_units=6`，停链）、`release/evidence/r6/SUMMARY.md`、`release/handoff/r6.md`；未改 `docs/release/**`、`README*.md`、`CHANGELOG.md`、`scripts/**`、业务代码、`requirements/`、`specs/`、`s9/`、既有 tag，未覆盖 `deliverables/evidence/`。
- 已收口：主会话提交 `REL.R6`、annotated tag `v0.1.0`（指向含发行文档的提交；不 force-update 既有 tag）；独立 verifier PASS（发布前最后一次，见「独立 verifier 复核」）。

## 发布检查与结果

- `git remote -v`：`origin https://github.com/cloudy-wong/crm-car.git`（fetch/push 同址）。
- `gh auth status`：已登录 GitHub 账号 `cloudy-wong`（keyring；token scopes 含 `repo`），即凭据可用。
- **已执行 `git push`**：2026-12-15 用户明确授权后，`git push --atomic origin master rel.r0 rel.r1 rel.r2 rel.r3 rel.r4 rel.r5 v0.1.0` exit 0；首次 push 后远端 `master`=`781d9fc`；README 更新提交 `53550c7` 已推送；`v0.1.0`（annotated tag）指向 `781d9fc`，`rel.r0`…`rel.r5` 已确认；远端 `master` 以 `git ls-remote` 为准；`release/evidence/r6/publish.log`。
- **GitHub Release v0.1.0 已发布并上传资产**：`crm-car-v0.1.0.tar.gz`、`crm-car-bin-0.1.0-1-x86_64.pkg.tar.zst`、`crm-car-0.1.0-src.tar.gz`、`crm-car-v0.1.0-assets.sha256`；README/README.zh-CN/RELEASE-NOTES/CHANGELOG/STATE/handoff 已更新为已发布。

## 证据路径

- 摘要：`release/evidence/r6/SUMMARY.md`；交接：`release/handoff/r6.md`。
- 原始日志（`release/evidence/r6/`，`*.log` 被 git 忽略）：`rebuild-release.log`、`assemble-release.log`、`verify-package.log`、`tamper-counterexample.log`、`sha256sum-check.log`、`dry-run.log`、`full-gate-console.log`、`publish.log`、`cargo_test.log`、`web_test.log`、`web_tsc.log`、`fmt.log`、`fmt_desktop.log`、`desktop_test.log`、`static.log`、`verify_selftest.log`、`verify_report.log`、`workspace.log`、`check-versions-preview.log`、`docs-clean-checkout-preview.log`、`assemble-preview.log`、`verify-preview.log`、`tamper-preview.log`、`assemble-negative-stale.log`、`assemble-negative-dirty.log`、`assemble-negative-unknown-arg.log`；既有主会话基线日志 `baseline-verify/` 未改。
- 本次改动：`scripts/release/assemble-release.sh`、`docs/release/{RELEASE-NOTES,README,INSTALL,UPGRADE,ROLLBACK,DEPLOY}.md`、`CHANGELOG.md`、`README.md`、`README.zh-CN.md`（以上 prep 提交 `81aadb9`）；`release/STATE.md`、`release/ROADMAP.md`、`release/TASKS.md`、`release/queue/CHAIN`、`release/evidence/r6/SUMMARY.md`、`release/handoff/r6.md`（收口更新，随 `REL.R6` 提交）。

## 未测 / 残余风险

- `KNOWN-LIMITATIONS.md` 17 条未测项状态未改变：真实系统根 `/` 的 `pacman -U`（已在隔离 root 验证真实 pacman 事务）、真实 systemd 主机/`OnFailure`、真实 nginx/Caddy 语法与 TLS、真实 S3/MinIO/SFTP 后端与 200GB 带宽、真实桌面 GTK 交互与部分 S9 端到端路径、`crm-dr` 真实后端等仍未测。
- 远端发布已执行（`master` + 发行标签已推送；GitHub Release v0.1.0 已发布并上传资产）；`v0.1.0` tag 与 `REL.R6` 提交已由主会话创建；独立 verifier PASS（见下节）。
- Tauri CLI 首次解析与 corepack prepare 依赖网络/缓存（缓存于 `target/`）；全新断网环境未测。跨路径二进制非逐字节可复现（沿用 R2 事实）。

## 独立 verifier 复核（2026-12-15）

- fresh verifier（只读）结论：**PASS，可收口**（`REL.R6` 提交 + annotated tag `v0.1.0`；发布已按 `push` 执行结果更新为已推送）。
- 独立复跑：`bash scripts/release/assemble-release.sh --verify dist/crm-car-v0.1.0` exit 0（`ok=48 failed=0`；`manifest_rows=47 checksums_entries=48 files=49`；扫描命中 0；`package_web_dist_matches_package=yes`；源码 505 项、2 处既有 64-hex 常量白名单）；`sha256sum -c SHA256SUMS` exit 0（48/48 OK）；篡改反例 exit 1（原包 `SHA256SUMS` 哈希未变）；`bash release/scripts/full-gate.sh r6` exit 0（cargo 316/0、Web 30、desktop 8、static ok、verify selftest/report ok、workspace PASS）；`workspace-selfcheck.sh` exit 0；`check-release-docs.py` exit 0；`check-versions.sh` exit 0。
- 独立核对：HEAD `81aadb9`；`rel.r5..HEAD` 未触及 `requirements/`、`specs/`、`s9/`、`deliverables/`；`s9` tag 仍为 `4f8531ef2315f7a352b6eefbc310e08a0d32cdf5`（`s9*` 14 个）；`v0.1.0` 此前不存在（release 前）；`git ls-files dist`=0；8 份 `docs/release/*.md` 与包内 docs 一致；`CHANGELOG.md`、`licenses/LICENSE` 与包内一致；`KNOWN-LIMITATIONS.md` 17 条未测状态未改；布局/扫描/失败清理逻辑真实；`queue/CHAIN`=`enabled=0`。
- verifier findings：1 条 [一般]（收口文件/`REL.R6`/`v0.1.0` 待主会话创建——已收口）；3 条 [建议]（MANIFEST 补 `licenses/LICENSE` 来源说明；STATE 保留重建命令+期望哈希以便离线复核；`full-gate.sh r6` 会刷新被忽略日志，CI 需明确日志位置），均非阻塞。


## 发布动作（2026-12-15 用户授权）

- 授权：确认推送；在 GitHub 增加标签；更新 README。
- 推送：`git push --atomic origin master rel.r0 rel.r1 rel.r2 rel.r3 rel.r4 rel.r5 v0.1.0` → exit 0（`release/evidence/r6/publish.log`）。
- 远端核对：`git ls-remote origin master refs/tags/v0.1.0 refs/tags/rel.*`；远端 `master` 以 `git ls-remote` 为准（README 发布状态更新提交 `53550c7` 已推送）；`v0.1.0` annotated tag 指向 `781d9fc`；`rel.r0`…`rel.r5` 已上传（`publish-verify.log`）。
- 文档：README/README.zh-CN/RELEASE-NOTES/CHANGELOG/STATE/handoff 更新为已发布；README 增加 3 张 CRM-Car 运行截图（`docs/images/`）；GitHub Release v0.1.0 已发布并上传资产：`crm-car-v0.1.0.tar.gz`、`crm-car-bin-0.1.0-1-x86_64.pkg.tar.zst`、`crm-car-0.1.0-src.tar.gz`、`crm-car-v0.1.0-assets.sha256`。
- Release URL：<https://github.com/cloudy-wong/crm-car/releases/tag/v0.1.0>；`gh release view v0.1.0 --json ...` 确认 `isDraft=false`、4 项资产与摘要；证据 `publish-release.log`。
