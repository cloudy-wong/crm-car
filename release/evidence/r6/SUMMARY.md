# R6 组装与发布摘要（2026-12-15）

- 单元：R6 组装与发布。
- 当前状态：**阶段 A（组装脚本与最终文档）完成，PREP READY**；阶段 B（干净树重建、最终组装、自校验/篡改反例/扫描、`full-gate.sh r6`）待主会话 prep 提交并通知后执行。本文件将在阶段 B 完成后更新为最终摘要（最终命令、退出码、计数、哈希与证据路径）。

## 阶段 A 改动

- 新增 `scripts/release/assemble-release.sh`：可复现发行组装与自校验脚本（`assemble` 默认 / `--verify <目录>` / `--dry-run`；`--stage-dir`/`--out-dir` 可覆盖；支持 `RELEASE_ALLOW_DIRTY=1`、`RELEASE_ALLOW_STALE_STAGE=1` 受控预览覆盖并记录到 `MANIFEST.md`）。
  - 组装前校验：暂存 `dist/r2/` `SHA256SUMS` 自校验与文件数覆盖、`BUILD-INFO` 版本、当前 HEAD 与暂存基线 HEAD 一致、工作树干净、`check-versions.sh`。
  - 先清理旧输出；复制 pacman 包、server 二进制（`crm-server`/`crm-backup`/`crm-dr`，可选开发工具 `crm-seed`/`crm-perf` 仅放 `server/x86_64/optional/` 并附说明，不混入生产必需集）、迁移 SQL、systemd/环境模板、同源反代示例与 `install-web.sh`、web dist、源码归档、`BUILD-INFO`、`licenses/LICENSE`、`docs/*`（含 RELEASE-NOTES/README/SBOM/CHANGELOG/THIRD-PARTY-NOTICES/KNOWN-LIMITATIONS 等）、根 `README.md`/`RELEASE-NOTES.md`/`CHANGELOG.md`；生成含版本/构建信息/逐文件用途与哈希的 `MANIFEST.md` 和覆盖除自身外全部文件的 `SHA256SUMS`。
  - 组装后立即自校验：布局必需项、二进制可执行、包内文档与仓库逐字节一致、`sha256sum -c SHA256SUMS`、`MANIFEST`/`SHA256SUMS` 覆盖与哈希自洽、禁带文件名/私钥头/64-hex 主密钥赋值扫描、解包 pacman（`.PKGINFO`、web-dist 与包内 `web/dist` 一致）与源码归档（路径安全、禁带文件、内容扫描；仓库既有测试/文档固定测试常量 2 处白名单报告）扫描；失败非 0 且清理部分输出。
  - 文档一致性：组装后调用 `python3 scripts/release/check-release-docs.py`。
- 最终文档更新：`docs/release/{RELEASE-NOTES,README,INSTALL,UPGRADE,ROLLBACK,DEPLOY}.md`（R5/R6 最终状态、`dist/r2` 命令路径更新为最终发行包 `dist/crm-car-v0.1.0/`、包内路径映射说明、48 项校验）、`CHANGELOG.md`（R5/R6 条目与升级注意）、根 `README.md`/`README.zh-CN.md` 发行状态段（经主会话批准的白名单精确扩展）。
- 证据/交接草稿：`release/evidence/r6/SUMMARY.md`、`release/handoff/r6.md`（阶段 B 完成后更新为最终版）。

## 阶段 A 实测（预览验证，非最终发行证据）

基线：HEAD `eb13ab0`；当前 `dist/r2/` 为 R5 时基于 `bdf8106` 的旧构建；用受控覆盖做组装预览，验证脚本与文档正确性。

| 命令 | 退出码 | 结果 |
|---|---|---|
| `RELEASE_ALLOW_DIRTY=1 RELEASE_ALLOW_STALE_STAGE=1 bash scripts/release/assemble-release.sh`（日志 `assemble-preview.log`） | 0 | 预览组装 `dist/crm-car-v0.1.0/`：布局/文档一致/`sha256sum -c`（48/48 OK）/MANIFEST 自洽（47 行、48 项、49 文件）/禁带项 0/解包 pacman 13 文件 0 命中/源码归档 501 项 0 禁带（2 处既有测试常量已识别）；MANIFEST 如实记录 stale/dirty 覆盖 |
| `bash scripts/release/assemble-release.sh --verify dist/crm-car-v0.1.0`（`verify-preview.log`） | 0 | `sha256sum_rc=0 ok=48 failed=0`；`manifest_rows=47 checksums_entries=48 files=49 sha256sums_coverage=48/48 manifest_coverage=47/47`；package_private_key_header_hits=0；`RELEASE PACKAGE VERIFY PASS` |
| 篡改反例：复制包到临时目录并给 `web/dist/index.html` 追加 1 字节后 `--verify`（`tamper-preview.log`） | 1 | `web/dist/index.html: FAILED`、`FAIL: SHA256SUMS 自校验失败`、`RELEASE PACKAGE VERIFY FAIL`；原包该文件哈希未变 |
| `bash scripts/release/assemble-release.sh --dry-run` | 0 | 只检查输入并告警旧暂存/脏树，不写/不删文件 |
| 反例：暂存 HEAD 与当前 HEAD 不符且无覆盖 | 1 | `FAIL: 暂存产物不是基于当前 HEAD 构建…请先在干净树重新运行 bash scripts/release.sh`（`assemble-negative-stale.log`） |
| 反例：暂存 HEAD 匹配但工作树脏且无覆盖（临时 stage 副本） | 1 | `FAIL: 工作区不是干净检出（12 项）…`（`assemble-negative-dirty.log`），未产生输出目录 |
| 反例：未知参数 `--version` | 2 | 打印用法并报未知参数（`assemble-negative-unknown-arg.log`） |
| `python3 scripts/release/check-release-docs.py` | 0 | `files=11 versions=4 path_refs=1378 links=154 skipped_build_refs=0 crm_dr_commands=15 crm_dr_flags=21 placeholders=0 promises=0 absolute_paths=0` |
| 干净检出模拟（隔离副本移除 `dist/`、`target/`、`node_modules/`、`web/dist` 后 `check-release-docs.py --root`，`docs-clean-checkout-preview.log`） | 0 | `PASS`；`path_refs=1277 skipped_build_refs=101` |
| `bash scripts/release/check-versions.sh` | 0 | 四处均为 `0.1.0`（`check-versions-preview.log`） |
| `bash release/scripts/workspace-selfcheck.sh` | 0 | `WORKSPACE SELFCHECK PASS` |

## 阶段 B 待办（主会话 prep 提交并通知后）

1. 干净树执行 `bash scripts/release.sh` 重建新 HEAD 的 `dist/r2/`（日志落 `release/evidence/r6/`）。
2. 执行 `bash scripts/release/assemble-release.sh` 生成最终 `dist/crm-car-v0.1.0/`（默认严格要求 stage HEAD=当前 HEAD、工作树干净）。
3. 复跑 `--verify dist/crm-car-v0.1.0`、篡改反例（复制到临时目录、不得改原包）、发行包/解包 pacman/源码归档扫描。
4. `bash release/scripts/full-gate.sh r6` exit 0。
5. 更新 `release/STATE.md`、`release/ROADMAP.md`、`release/TASKS.md`（R6 勾选）、`release/queue/CHAIN`（`enabled=0` 停链）、本摘要与 `release/handoff/r6.md`；不 commit/tag（主会话做 `REL.R6` 提交与 annotated tag `v0.1.0`）。
6. 发布检查：`git remote -v` 有 `origin`；`gh auth status` 显示已登录（凭据可用），但未获用户明确 push/GitHub Release 授权 → 不推送、不创建 Release，记 blocked（缺失条件：用户明确授权）。
