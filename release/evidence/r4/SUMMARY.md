# R4 发行文档与声明摘要（2026-12-15）

- 单元：R4（fresh worker；未改业务代码、`requirements/`、`specs/`、`crm-car-design/`、`s9/`、`release/STATE.md`、`release/queue/**`、`release/prompts/**`；未 commit/tag，未动既有 `s9*` tag）。
- 结论：**完成（verifier findings 已修复，待独立复核）**。安装/升级/回滚/部署文档与声明补齐并统稿；文档一致性脚本正例/干净检出/反例通过；`full-gate.sh r4` exit 0。
- 白名单唯一扩展（经主会话批准）：新增只读脚本 `scripts/release/check-release-docs.py`，未改其它 `scripts/` 文件。

## 命令、退出码与关键结果

| 命令 | 退出码 | 关键结果（原始日志） |
|---|---|---|
| `bash release/scripts/full-gate.sh r4` | 0 | cargo **316 passed / 0 failed**（57 个 test result）；Web **30**（7 文件）；desktop **8**；tsc/fmt/fmt_desktop **0 字节**；static `ok=true checked=14 failures=[]`；verify selftest ok；verify report `checked=58 hard_failures=[] warnings=[]`；workspace PASS |
| `python3 scripts/release/check-release-docs.py`（正例） | 0 | `PASS`：files=11、versions=4、path_refs=1314、links=153、doc_env_vars=23、skipped_build_refs=0、crm_dr_commands=15、crm_dr_flags=21、placeholders=0、promises=0、absolute_paths=0（`release-docs-positive.log`） |
| 反例：隔离副本注入 `docs/release/DOES-NOT-EXIST.md` 引用 | 1 | 报 `[missing-path] ... docs/release/DOES-NOT-EXIST.md`，`detected_missing_ref=yes`（`release-docs-counterexample.log`） |
| 反例：隔离副本注入 `CRM_DOES_NOT_EXIST` | 1 | 报 `[unknown-env] ... CRM_DOES_NOT_EXIST（源码中未出现）`，`detected_unknown_env=yes`（`release-docs-counterexample-env.log`） |
| 反例：注入 `crm-dr verify ... <归档> --config` 位置参数与未知 flag | 1 | 报 `[crm-dr-positional]` 与 `[crm-dr-flag] --bogus-flag`，两者均检出（`release-docs-counterexample-crmdr.log`） |
| 干净检出正例：隔离根移除 `dist/`、`web/dist/`、`web/node_modules/`、`target/`、`desktop/src-tauri/target/` | 0 | `PASS`，`skipped_build_refs=61`，源码/文档/脚本/配置引用仍校验（`release-docs-clean-checkout.log`） |
| `bash scripts/release/check-versions.sh` | 0 | 四处均 `0.1.0`，`PASS`（`version-check.log`） |
| 第三方声明/SBOM 一致性：固定时间戳重跑 `scripts/release/gen-third-party.py` 并 diff | 0 | notices/SBOM 与 `docs/release/` 逐字节一致；SBOM 860 组件；`LICENSE` 与 `dist/r2/licenses/LICENSE` sha256 一致（`third-party-consistency.log`） |
| 已知限制对照（`KNOWN-LIMITATIONS.md` 17 行 vs 报告 §10.2） | 0 | 17/17 项名与状态一致；未测（原因）13、部分 2、不做 1、不交付 1；无 PASS（`known-limitations-check.log`） |

## verifier findings 修复（2026-12-15）

1. **严重**：`docs/release/ROLLBACK.md` §4 的 `crm-dr verify`/`restore` 改为 `--archive <归档路径>`（实现只解析 `--archive`，位置参数被忽略）；全仓 `docs/release/**`、README 的 `crm-dr` 命令已复查，仅该两处有误。`ROLLBACK.md` §4 与 `DEPLOY.md` §7 如实记录 usage 文本 `[ARCHIVE]` 与实现不一致（未改业务代码）。
2. **一般**：校验脚本对被 git 忽略的构建产物根（`dist/`、`web/dist/`、`web/node_modules/`、`target/`、`desktop/src-tauri/target/`）改为条件校验：根不存在时跳过并计 `skipped_build_refs`，根存在时仍校验具体路径；源码/文档/脚本/配置引用始终必须存在。干净检出正例 exit 0（skipped=61），当前工作区正例 skipped=0（dist 等存在时仍校验）。
3. **建议**：脚本新增 `crm-dr` 轻量 CLI 校验（从 `server/src/bin/crm-dr.rs` 提取子命令、`arg_value`/`has_flag` flag，检查文档代码块/行内命令的未知子命令、未知 flag、缺取值及位置参数）；实测可检出本次 finding 1 类错误。
4. **建议**：`UPGRADE.md` §2.2 按 `core/src/store/mod.rs` 真实注册顺序改写为 0001、0002、0003、0004、0006（置 `user_version=5`）、0005（置 `user_version=6`）；终态 `user_version=6`、44 张表不变。

## 交付与改动

- 新增 `docs/release/INSTALL.md`、`UPGRADE.md`、`ROLLBACK.md`、`scripts/release/check-release-docs.py`；更新 `DEPLOY.md`（R4 统稿）、`RELEASE-NOTES.md`、`KNOWN-LIMITATIONS.md`（17 条原样保留 + 明确不交付/不做）、`docs/release/README.md`、`CHANGELOG.md`（0.1.0 R2–R4 条目）、`README.md`/`README.zh-CN.md` 发行段与索引。
- 脚本能力：四处版本、路径存在性（含构建产物条件跳过）、Markdown 互链、`CRM_*` 环境变量与代码一致、`crm-dr` 子命令/flag/位置参数轻量比对、占位符/空泛承诺/工作区绝对路径；支持 `--root` 隔离反例。**限制**：仅扫描指定 11 个 Markdown 文件（不扫 SBOM/JSON 与其它文档）；路径/CLI 为文本启发式，裸文件名、含 `*`/`<>` 的路径不解析，不校验其它二进制（`crm-server`/`crm-backup`/桌面/脚本）的 CLI 参数，不执行文档命令；`server/src/bin/crm-dr.rs` 缺失时跳过 CLI 比对。

## 未测 / 残留风险

- R4 未执行真实主机安装/升级/回滚、真实 systemd、nginx/Caddy 语法/TLS、`crm-backup` 实际恢复或 `crm-dr` 后端恢复（留 R5）；`KNOWN-LIMITATIONS.md` 17 条状态未变；0.1.0 首版无真实旧版可升级/回滚。
- `crm-dr` 从 `dr.toml` 读后端凭据（与 `s9/design/dr.md` 的 LoadCredential 设计不一致）、无 `crm-dr` systemd 单元；usage 的 `[ARCHIVE]` 与实现不一致（代码侧，已记文档）。桌面 GTK 首登/解锁与恢复码路径未自动化。
- 干净检出正例通过的条件是构建产物根整体缺失时跳过；若某个根存在但具体产物缺失，脚本仍会失败（预期），需先完成构建或由 R6 提供发行包。

## 证据路径

- 文档与脚本：`docs/release/{INSTALL,UPGRADE,ROLLBACK,DEPLOY,RELEASE-NOTES,KNOWN-LIMITATIONS,README,THIRD-PARTY-NOTICES}.md`、`docs/release/SBOM.json`、`CHANGELOG.md`、`README.md`、`README.zh-CN.md`、`scripts/release/check-release-docs.py`。
- 日志（git 忽略）：`release/evidence/r4/{full-gate-console,cargo_test,web_test,web_tsc,fmt,fmt_desktop,desktop_test,static,verify_selftest,verify_report,workspace,release-docs-positive,release-docs-counterexample,release-docs-counterexample-env,release-docs-counterexample-crmdr,release-docs-clean-checkout,version-check,third-party-consistency,known-limitations-check}.log`。
- 交接：`release/handoff/r4.md`。

## 下次第一条命令

`bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r4`（复核 R4）；R5 开工前读 `release/STATE.md` 的 R5 段后执行 `bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r5`。

## 独立 verifier 与主会话复核（2026-12-15）

- 独立 fresh verifier 首轮：**FAIL**。findings：① [严重] `ROLLBACK.md` 的 `crm-dr verify/restore` 以位置参数传归档，而 `crm-dr.rs` 只解析 `--archive`；② [一般] 校验脚本干净检出依赖 `web/node_modules`/`desktop/src-tauri/target` 等会假失败；③ [建议] 脚本不校验 CLI 参数、不解析含通配的路径；④ [建议] `UPGRADE.md` 迁移顺序表述与 `core/src/store/mod.rs` 不符。worker 已逐项修复（见上节“verifier findings 修复”）。
- worker 修复后 fresh verifier2 复核：**PASS**。findings 1–4 修复均经独立复核有效，无新问题；独立复跑 `bash release/scripts/full-gate.sh r4` exit 0（cargo 316 passed/0 failed、Web 30、desktop 8、tsc/fmt 0、static ok=true checked=14、verify checked=58 hard=[] warnings=[]、workspace PASS，日志 `verify2-*.log`）；`python3 scripts/release/check-release-docs.py` exit 0（path_refs=1314、links=153、skipped=0、crm_dr 15 命令/21 flag）；`bash scripts/release/check-versions.sh` exit 0；隔离反例（不存在路径、未知 env、crm-dr 位置参数/未知 flag）均 exit 1 检出；干净副本（缺五个构建产物根）exit 0 skipped=61；`KNOWN-LIMITATIONS.md` 17/17 与报告 §10.2 名称/状态一致且无 PASS；范围仅白名单 + 经批准的 `scripts/release/check-release-docs.py`，`s9` tag 仍为 `4f8531e`，无密钥/口令落盘。
- verifier2 非阻塞建议（未改内容）：① `UPGRADE.md` §2.1/§2.2 首个要点仍按数字序列出 0005/0006，后文已澄清实际注册顺序，建议后续统稿合并措辞；② `server/src/bin/crm-dr.rs:65` usage 的 `[ARCHIVE]` 位置参数与实现不一致（代码侧，R4 不改业务代码，已如实记入 `ROLLBACK.md`/`DEPLOY.md`）；③ 新文件权限原为 0600/0711，主会话已统一为文档/证据 0644、脚本 755；④ checker 只覆盖 11 个 Markdown、裸文件名与含 `*`/`<>` 路径不解析（已在 `docs/release/README.md` 与交接声明）。
- 主会话复核：`git status --short` 仅白名单文件 + `release/evidence/r4/` + `release/handoff/r4.md` + `scripts/release/check-release-docs.py`；复跑 `bash release/scripts/full-gate.sh r4` exit 0（本目录最新日志）；清理 `scripts/release/__pycache__/`；权限统一后提交 `REL.R4`、tag `rel.r4`；R5 调度见 `release/STATE.md` 与 `release/queue/r5.lock`。
