# R0 复核摘要（2026-12-15）

- 单元：R0 · 复核缺口与契约定稿（fresh worker；未改业务代码、未建 `dist/`、未提交）。
- 结论：**复核通过，初稿结论成立**——业务交付已收口，缺发行层（R1–R6）；AUDIT 标题已标「R0 复核定稿（2026-12-15）」，新增 §7 复核记录；契约仅做事实性校正。`full-gate.sh r0` PASS；独立 fresh verifier PASS；编排者复跑 `full-gate.sh r0` PASS。

## 命令、退出码、关键计数

| 命令 | 退出码 | 关键结果 |
|---|---|---|
| `git log -1 --format='%H %ci %s'` | 0 | HEAD `cb61d30…`（2026-12-15 02:13:19 +0800，README 重构） |
| `git describe --tags` | 0 | `s9-1-gcb61d30` |
| `git rev-parse 's9^{commit}'` | 0 | `4f8531ef2315f7a352b6eefbc310e08a0d32cdf5` |
| `git status --short` | 0 | 仅 `?? release/`（1 行；除未跟踪 release 外干净） |
| 四处版本断言 | 0 | 根/desktop Cargo、tauri.conf、web package 均 `0.1.0`（assert exit 0） |
| `sha256sum` pacman 包 | 0 | `9536da1e…a5aa78`，7,882,205 bytes，mtime 2026-12-13 16:17（与初稿一致） |
| `tar --zstd -tf` pacman 包 | 0 | 内含 `web-dist/assets/{index-onlpitr6.css,index-qmYbXImv.js}` + `usr/bin/crm-desktop` |
| `ls/sha256sum` crm-desktop | 0 | 21,360,104 bytes，`b55fa21e…5cd6268`，mtime 2026-12-13 16:17 |
| `ls target/release/crm-*` | 0 | crm-server / crm-backup / crm-seed / crm-perf（均 2026-12-14 04:07） |
| `ls target/release/crm-dr` / `target/debug/crm-dr` | 2 / 0 | **release 缺失；debug 存在**（2026-12-14 16:11，`8a410cf7…`）；`server/src/bin/crm-dr.rs` 在 |
| `find web/dist` + `git log -1 -- web/` | 0 | 3 文件，2026-12-13 15:44；最后 web 改动 `6453e8b`（12-14 02:21）→ 产物早于 S9.A6 |
| 缺失项逐项检查 | 非 0 | `.github`、`CHANGELOG.md`、`SHA256SUMS`、`docs/release/`、`dist/`、SBOM、`crm-server.service`/`.env.example` 均 MISSING；`scripts/systemd/` 仅 3 文件 |
| 工具链探测 | 见风险 | cargo/rustc 1.100.1、pnpm 12.15.0、node 26.15.0、python3 3.14.10、makepkg 7.1.0、fakeroot 1.37.2、zstd 1.6.0、systemd-analyze 262 可用；**tauri 缺失(127)、cargo tauri 缺失(101)**；`web/node_modules` 存在 |
| 报告 §10.2 / s9 STATE / CHAIN | 0 | §10.2 存在 **17 条**；`s9` tag/门禁 316/30/8/verify 0 已确认；`CHAIN enabled=0,next=R0` 与 STATE 一致 |
| 反例探针（临时副本） | 1/1/1/0 | 占位符词/删必需文件/绝对路径均被 selfcheck 检出失败；**空章节未被 selfcheck 检出（exit 0）** |
| `bash release/scripts/workspace-selfcheck.sh` | 0 | PASS（定稿后复跑） |
| `bash release/scripts/full-gate.sh r0` | 0 | PASS：cargo **316/0**、web **30**、desktop **8**、tsc/fmt/fmt_desktop 0、static ok=true checked=14、verify selftest ok、verify report hard=[] warnings=[] |
| 独立 fresh verifier（只读+独立复跑） | 0 | **PASS**：基线/版本/缺失项/哈希/门禁均复核一致；4 条非阻塞建议（debug 哈希漂移已补注、§7.5 补策略确认、STATE/handoff 由编排者落盘） |
| 编排者复跑 `full-gate.sh r0`（定稿后，含 §7.5 更新） | 0 | PASS：同上计数；`full-gate-orchestrator.log` |

## 失败 / 跳过原因

- 无失败。未重跑自定义演练（安装/DR/负载）；S9 历史结论只读引用并通过本次 cargo/web/desktop 全量测试复跑。
- 反例探针仅在 `/tmp` 临时副本注入，不改工作区文件；空章节检查 selfcheck 不覆盖，已人工逐节核对无空章节/占位符。

## 证据路径

- `release/AUDIT.md`（§7 R0 复核记录）、`release/EXECUTION-CONTRACT.md` §2（事实校正）。
- 日志（git 忽略）：`release/evidence/r0/{baseline,versions,artifacts,artifacts-extra,missing-items,toolchain,report-10.2,s9-baseline,git-extra,contract-facts,untested-and-s9,placeholder-probe,workspace-selfcheck,cargo_test,web_test,web_tsc,fmt,fmt_desktop,desktop_test,static,verify_selftest,verify_report,workspace,full-gate}.log`

## 残留风险 / 偏差（详见 AUDIT §5、§7.4）

- 初稿偏差已修正：工作区状态（存在未跟踪 `release/`）、`crm-dr`（release 缺/debug 在）、pacman 附加物、sha256 细化、报告 17 条计数。
- **tauri CLI 缺失阻塞 R2**：`docs/STATUS.md` 的 `tauri build --bundles pacman` 不可直接执行；R2 前置=安装/提供 tauri CLI 或等价可复现构建，缺工具须非 0 失败。
- `crm-dr` release 版待 R2 构建；`target/` 约 53G（desktop 21G）需关注磁盘。
- selfcheck 不检测空章节，须 verifier 人工检查。
- 编排者已落盘：STATE 当前单元 R1、R0 完成/证据 `evidence/r0/`、R2 前置 tauri CLI、`handoff/r0.md`、CHAIN `next=R1`（enabled=0）。
- 下次第一条命令（抄自 STATE，下一单元 R1）：`bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r1`
