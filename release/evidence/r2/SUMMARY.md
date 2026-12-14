# R2 可复现构建与产物生产摘要（2026-12-15）

- 单元：R2（fresh worker；未改业务代码/依赖/既有 tag/requirements/specs/s9；未改 STATE/queue；未提交产物）。
- 结论：**完成，独立 verifier PASS（2026-12-15）**。`scripts/release.sh` 从仓库根真实重建并连续两次成功，`full-gate.sh r2` PASS，产物在 git 忽略的 `dist/r2/`。
- 基线：HEAD `ab59a2a519251fa4bd46c66425943717fd248203`（提交时间 2026-12-15T05:25:44+08:00，无 tag；workspace-selfcheck 通过）。
- 主会话独立干净 clone 验证（2026-12-15）：`git clone` 到 `/dev/shm/crm-car-r2-clean`（无 `target/`、`node_modules/`、`dist/`），拷贝候选 R2 文件后临时提交 `32a701c5cabf31245a7d02eff1ea5306a4c1dd23`（tree `b1801acd11e0812c1325c6f0f6230d890785c80b`），默认 `bash scripts/release.sh` **exit 0**、453s、`worktree_clean=yes`；源码归档 479 个文件含 `scripts/release.sh`；`sha256sum -c` 25 项 PASS（日志 `clean-clone-build.log`）。

## 命令、退出码与关键结果

| 命令 | 退出码 | 结果 |
|---|---|---|
| `RELEASE_ALLOW_DIRTY=1 bash scripts/release.sh`（run1） | 0 | 183s；真实重建 web/server/desktop+pacman/source；产物全部晚于 HEAD；`sha256sum -c` 通过 |
| `RELEASE_ALLOW_DIRTY=1 bash scripts/release.sh`（run2） | 0 | 178s；连续重跑成功；server 3 二进制、源码归档、web tree hash 与 run1 相同 |
| 提交 `REL.R2` + tag `rel.r2` 后在干净树 `bash scripts/release.sh`（最终） | 0 | 179s；HEAD=`b57c6a1…` tags=`rel.r2`、`worktree_clean=yes`；源码归档 479 项含 `scripts/release.sh`；25 项 `sha256sum -c` PASS |
| `cd dist/r2 && sha256sum -c --quiet SHA256SUMS`（最终） | 0 | 25 个文件全部匹配；`SHA256SUMS` sha256=`0a306e16d9943a7131c549273df4c462c1fa06a4526f1db2a15b4dd21b5572b8` |
| `bash release/scripts/full-gate.sh r2` | 0 | cargo **316 passed/0 failed**；Web **30**；desktop **8**；tsc/fmt 0；static ok=true checked=14；verify selftest ok；verify report hard=0 warnings=0；workspace PASS |
| 反例：默认脏工作树 `bash scripts/release.sh` | 1 | `ERROR: 工作区不是干净检出（4 项）；请先提交或清理后重试；仅受控测试/开发可设 RELEASE_ALLOW_DIRTY=1 覆盖` |
| 反例：`RELEASE_ALLOW_DIRTY=1 MAKEPKG_BIN=__missing_makepkg__ bash scripts/release.sh` | 1 | `ERROR: 缺少必需命令: makepkg（未找到 '__missing_makepkg__'…）`，preflight 即失败 |
| 反例：PATH 注入 no-op `pnpm`（不产出 web/dist） | 1 | `ERROR: 前端构建后缺少 web/dist/index.html（前端 dist 缺失…）` |
| 反例：PATH 注入 `cargo` 假构建（产出其余 4 个 bin、不产出 crm-dr） | 1 | `ERROR: release 二进制缺失: crm-dr（cargo build 未产出…缺 crm-dr 即失败）` |
| 反例：pnpm 版本不匹配（PATH shadow 输出 `Downloading...` + `12.29.0`） | 1 | `ERROR: pnpm 实际版本与固定版本不一致：期望 12.15.0，实际 '12.29.0'` |

> 反例构造说明：缺 makepkg 用工具路径注入（`command -v` 同一校验路径；本机 /usr/bin 无法从 PATH 安全剥离）；缺 dist / 缺 crm-dr 用隔离 shadow 可执行文件真实走脚本主流程，分别验证 web 构建后产物检查与 server 构建后二进制检查，未改受跟踪业务文件；测试后已由最终构建恢复产物。缺 makepkg/dist/crm-dr 三个反例因当前开发工作区有未提交 R2 文件，带 `RELEASE_ALLOW_DIRTY=1` 仅越过工作树检查，失败仍发生在各自目标检查；dirty 默认反例不带覆盖。日志：`counterexample-*.log`。

## 构建信息与产物 sha256（当前 `dist/r2/` 为提交后干净树构建）

- 版本 `0.1.0`（四处一致）；包名 `crm-car-bin`，pkgrel `1`；平台 Arch Linux x86_64。
- 工具：rustc/cargo 1.100.1；node 26.15.0；**pnpm 12.15.0（固定）**：`COREPACK_HOME=target/corepack` + `corepack 0.36.0` 执行 `corepack prepare pnpm@12.15.0 --activate`，preflight 断言 `pnpm --version` 等于固定值，失败即非 0；日志显示 `using pnpm v12.15.0`，BUILD-INFO/MANIFEST 记录实际 `12.15.0`；npm/npx 12.2.3；**Tauri CLI 2.13.1**（`npx --yes --prefer-offline @tauri-apps/cli@2.13.1`，不依赖 PATH 中的 tauri；npm cache=`target/npm-cache`）；makepkg 7.1.0；fakeroot 1.37.2；zstd 1.6.0；pacman 7.1.0；git 2.56.1；python 3.14.10。
- 构建序列：`pnpm --dir web install --frozen-lockfile` → `pnpm --dir web build` → `cargo build --release --workspace --bins --locked` → `cargo clean --release -p crm-desktop` 后 `tauri build --bundles pacman --ci` → PKGBUILD `cp -a` 改为 `cp -a --no-preserve=ownership` → `makepkg -f --noconfirm` → `git archive HEAD`。
- pacman：`dist/r2/arch/x86_64/crm-car-bin-0.1.0-1-x86_64.pkg.tar.zst` sha256=`f0433d6ac711ef1f3186dfec8a34a98aea19cada58c972f09a486ae9ba249af8`（32 项；`builddate` 在 `.PKGINFO`）；历史 run2 包 sha256=`b83b708e04d2ba27d04f2713426cefe1108813f9ee68bfff9b18d232ce7dc44e`、run1 包 sha256=`6b659e762e65b4e45f1f3b15cb94f133df5f8201e93cdab03a5064aeecf1dade`（均非当前产物）。
- server：`crm-server` `b4d866e5e5287e82fb4e723d453ec58aa5ef3e24eb15f9a5c973087ec08e698ba1`；`crm-backup` `6b46c4362f1ce94962a47fe4c29b7b1486333b34626250c061e9f99b80efcf59`；`crm-dr` `107b2eda5828b1c36f81074503036958a049479894a4275028868ac64220d2c5`（均在 `dist/r2/server/x86_64/`）。
- 可选开发工具（非生产必需集）：`dist/r2/server/x86_64/optional/crm-seed` `e007c77e…33ca`；`crm-perf` `f0f1caff…a64`。
- web：`dist/r2/web/dist/` 3 个文件，tree sha256=`b92d17332a57ab3b63ead523b2c0340a5fa2d482e565b6b2f1042aa57e0e61fb`；源码：`dist/r2/source/crm-car-0.1.0-src.tar.gz` sha256=`7753b9f100e8dc0ac105d4fbd049ce3651813f5c080053d639e4616d94d607ce`（479 项，含 R2 脚本/证据/设计；无 target/node_modules/dist/密钥/库）。历史 run2 源码（基于提交前 HEAD，475 项，不含 `scripts/release.sh`）sha256=`4d796aaaa951e333a72e4cbf3c40486a1706c3447903d30fcc53dcab936adbc0`。
- 元数据：`MANIFEST.md` sha256=`9f15077359c53e033b2b99dce960bc1733186412fff3d7cc30faef07ca7703d1`；`BUILD-INFO` sha256=`e3eb091ceabd95475c197f0c3d1f8f7b9dbea7057575cb66753fb14aa15d4d76`；`SHA256SUMS` sha256=`0a306e16d9943a7131c549273df4c462c1fa06a4526f1db2a15b4dd21b5572b8`；`BUILD-INFO` 记 `head_commit=b57c6a12…`、`head_tags=rel.r2`、`worktree_clean=yes`、`pnpm=12.15.0`、`tauri_cli=tauri-cli 2.13.1`。
- 包内校验：解包后 `diff -r` 包内 `usr/lib/CRM-Car/web-dist` 与仓库 `web/dist` **一致**（3/3 文件），含 `usr/bin/crm-desktop`；包内不含 target/node_modules。包内 desktop sha=`3be0affd…45b1`，本次构建 sha=`26dbd1a5…8d66`，仅 Tauri 打包标记 `__TAURI_BUNDLE_TYPE_VAR_UNK`→`_PAC` 不同（脚本归一化比对通过）。
- 工作区与覆盖：脚本默认要求干净工作树（dirty 非 0 失败）；提交前 run1/run2 以 `RELEASE_ALLOW_DIRTY=1` 重跑（历史 `BUILD-INFO` 记 `worktree_clean=no`、`worktree_dirty_count=4`、`worktree_allow_dirty_override=yes`）。提交 `REL.R2`/tag `rel.r2` 后最终 `dist/r2/` 为默认模式干净树构建（`worktree_clean=yes`、`worktree_allow_dirty_override=no`）。
- 可复现性说明：同路径 run1/run2/最终构建的 server 3 二进制与 web tree hash 完全一致；源码归档因提交后纳入 R2 文件由 475 项变 479 项；pacman 包因 `.PKGINFO` 的 `builddate` 等构建时间元数据、以及由时间/包哈希派生的 BUILD-INFO/MANIFEST/SHA256SUMS hash 不同（非逐字节可复现）。

## 未测 / 风险 / 证据

- 主会话干净 clone 发现并修复（2026-12-15）：独立干净 clone（无 target/node_modules）首次 `pnpm --version` 的 stdout 为 `Downloading the pnpm 12.15.0 binary for linux-x64...` 后接 `12.15.0`，旧 `awk` 取首行误判并 exit 1；现改为只匹配 `^[0-9]+\.[0-9]+\.[0-9]+$` 的行并取最后匹配，空或与固定值不符均非 0 失败；干净 `COREPACK_HOME` 复测下载提示+`12.15.0` 解析 PASS，模拟 `12.29.0` 经脚本 exit 1，无 semver 拒绝（`clean-corepack-version-parse.log`、`counterexample-pnpm-version-mismatch.log`）。修复后完整干净 clone 构建已 exit 0（见顶部）。
- 主会话提交前在含未提交 R2 文件的工作区运行，已用默认 dirty 反例证明非 0 失败及原因清晰；提交 `REL.R2`+`rel.r2` 后在干净树复跑 `bash scripts/release.sh` 生成最终 `dist/r2/`（exit 0、179s、clean=yes、日志 `final-clean-build.log`）。
- 跨路径差异：干净 clone 产物 `crm-server`=`912d0c89…`、`crm-backup`=`34ce9906…`、`crm-dr`=`aa7cc941…`、包=`9c0ac2ba…`、源码=`325e28de…`，与主工作区构建的 server 3 二进制不同（Rust 发布二进制路径相关，非逐字节跨目录可复现）；`web/dist` tree hash 相同=`b92d1733…`。
- `dist/r2/` 仅含 R2 产物（未含 R3 systemd/proxy、R4 docs、R6 最终组装）；未做 pacman 安装/运行演练（R5）。
- Tauri CLI 首次解析与 corepack 首次 prepare 依赖 npm registry/网络，成功解析后分别缓存于 `target/npm-cache`、`target/corepack`；全新断网环境未测。`crm-seed`/`crm-perf` 放 `optional/`，是否随最终发行由 R6 决定。
- 调试记录：首次两次脚本运行分别在最终校验处失败（desktop 二进制过严等值检查、含空格路径遍历），已修复并保留 `release-build-attempt1/2-*.log`（git 忽略）。
- 证据：提交 `release/evidence/r2/SUMMARY.md`、`release/handoff/r2.md`、`scripts/release.sh`、`release/design/RELEASE-LAYOUT.md`；原始日志（git 忽略）：`release/evidence/r2/{release-build.log,release-build-run2.log,final-clean-build.log,verify-artifacts.log,clean-corepack-version-parse.log,clean-clone-build.log,counterexample-*.log,full-gate-console.log,cargo_test.log,web_test.log,web_tsc.log,fmt.log,fmt_desktop.log,desktop_test.log,static.log,verify_selftest.log,verify_report.log,workspace.log}`。
