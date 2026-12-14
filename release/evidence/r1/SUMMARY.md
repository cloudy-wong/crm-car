# R1 版本与分发元数据摘要（2026-12-15）

- 单元：R1 · 版本与分发元数据（fresh worker；未改业务逻辑、未改 requirements/specs/s9、未改 STATE/queue）。
- 结论：**完成，独立 verifier PASS（2026-12-15）**。版本四处一致 `0.1.0`；发行元数据/文档/许可入口就绪；`full-gate.sh r1` PASS。

## 命令、退出码、关键计数

| 命令 | 退出码 | 关键结果 |
|---|---|---|
| `bash scripts/release/check-versions.sh` | 0 | 四处均为 `0.1.0`，PASS |
| 反例：隔离副本改 `web/package.json` 为 `0.1.1` 后跑同脚本 | 1 | FAIL，指出 `web/package.json = 0.1.1` 与其余三处不一致；工作区未改、版本仍 `0.1.0` |
| `python3 scripts/release/gen-third-party.py` | 0 | `Cargo.lock` 353 条（第三方 351）；`desktop/src-tauri/Cargo.lock` 603 条（第三方 600）；Rust 去重第三方 600（许可已知 482 / UNKNOWN 118）；`web/pnpm-lock.yaml` 260 条（已知 188 / UNKNOWN 72）；SBOM 组件 860；UNKNOWN 合计 190 |
| 固定同一 timestamp 在临时目录重跑生成器两次并 `diff -q` | 0 | 两次输出与 `docs/release/` 逐字节一致；notices sha256 `f3af48c5…c496d`，SBOM sha256 `2055c1b3…c5e3` |
| 第三方/SBOM 一致性校验（内联 Python） | 0 | Cargo/npm 组件集合与锁文件集合完全相等；输入文件 sha256 与 metadata 一致；无绝对路径/用户名；RESULT PASS |
| 已知限制检查 | 0 | `KNOWN-LIMITATIONS.md` 编号行 `1..17` 共 17；状态照录：未测（原因）13、部分 2、不做 1、不交付 1；空泛承诺短语 0 命中；占位词 0 命中 |
| `git check-ignore` | 0 / 1 / 0 | `/dist/` 被忽略（`.gitignore:4`）；`docs/release/` 不被忽略（exit 1）；`release/evidence/r1/*.log` 被 `release/.gitignore` 忽略 |
| `bash release/scripts/workspace-selfcheck.sh` | 0 | PASS |
| `bash release/scripts/full-gate.sh r1` | 0 | cargo **316 passed/0 failed**；Web **30**；desktop **8**；tsc 0；fmt/fmt_desktop 0；static ok=true checked=14；verify selftest ok；verify report checked=58 hard_failures=0 warnings=0；workspace PASS |
| verifier 独立复跑 `workspace-selfcheck.sh && full-gate.sh r1` | 0 | 与上行计数一致；独立复核版本正/反例、17 条未测项 17/17、SBOM 860 组件/UNKNOWN 190 与锁文件集合相等、生成器固定时间戳逐字节 diff=0、tag `s9` 未动；结论 **PASS**，仅 2 条建议（文件权限已统一 644、CHANGELOG 措辞已微调） |

## 生成物与计数口径

- 许可证元数据来自离线本机缓存：cargo registry `src`/`cache` 内 `Cargo.toml` + `web/node_modules` 已安装包 `package.json`；不联网。
- 190 条 UNKNOWN 为本地无许可元数据的依赖（Rust 118 多为未下载到本机的平台相关 crate，npm 72 为未安装的其他平台可选二进制包），如实标记，未编造。
- `THIRD-PARTY-NOTICES.md` 与 `SBOM.json` 由同一脚本、同一批锁文件与同一时间戳生成；SBOM 为 CycloneDX 1.5，含生成方式、时间与输入 sha256，无绝对路径/用户名。

## 失败 / 跳过原因

- 无失败。未做 R2 构建/发行包、R3 部署件、R4 安装/部署文档、R5 安装演练、R6 组装与 tag（按单元边界）。
- 离线复现依赖本地 cargo registry 缓存与 `web/node_modules`；完整缓存环境可补齐 UNKNOWN。

## 证据路径

- 提交：`release/evidence/r1/SUMMARY.md`、`release/handoff/r1.md`、`CHANGELOG.md`、`docs/release/*`、`scripts/release/*`。
- 原始日志（git 忽略，不提交）：`release/evidence/r1/*.log`（versions-positive、versions-counterexample、third-party-gen、third-party-repro、third-party-consistency、known-limitations-check、gitignore-check、workspace-selfcheck、full-gate-console、cargo_test、web_test、web_tsc、fmt、fmt_desktop、desktop_test、static、verify_selftest、verify_report、workspace）。

## 残留风险 / 下次第一条命令

- 残留：190 条本地无许可元数据；R2 前置 tauri CLI 仍缺失（R0 已记 STATE，非 R1 范围）；生成时间随运行变化，复现字节一致需固定 `--timestamp`。
- 下次第一条命令（verifier/后续）：`bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r1`；R1 PASS 后由编排者进入 R2。
