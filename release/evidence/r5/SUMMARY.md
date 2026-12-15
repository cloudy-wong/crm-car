# R5 验证与安装演练摘要（2026-12-15）

- 单元：R5 验证与安装演练。
- 结论：**PASS（经用户授权 R5F 修复 platform 契约并重建 `dist/r2/` 后复测）**；独立 verifier PASS（见文末）。
- 用户授权：2026-12-15 授权对 R5 阻塞缺陷实施修复单元（允许修改本次修复所需业务代码）；此前失败的停链快照为 `022edcf`（`REL.R5-blocked`）。

## 修复前阻塞与 R5F 修复

- 阻塞缺陷（产品，非环境）：`desktop/src-tauri/src/lib.rs:1258` 首次登录注册设备发送 `platform:"desktop"`，与 `migrations/0001_init.sql:581` 的 `device.platform` CHECK（`linux|web|windows|android`）冲突；真实 `POST /sync/devices` 返回 500，profile 已生成但安装路径 `crm-desktop` 的本地 `/health` 不启动。S9.A4 使用 mock 契约测试，未命中真实迁移约束。证据：`022edcf` 快照与本目录 `pre-fix-install.log`。
- R5F 修复（commit `bdf8106`，仅 `desktop/src-tauri/src/lib.rs`）：桌面端注册设备改发合法平台 `"linux"`（本发行仅 Arch Linux 桌面），同步更新 mock 返回平台与断言并加枚举一致注释；未改 server/migrations。目标测试 `cargo test --manifest-path desktop/src-tauri/Cargo.toml test_http_profile_api_contract -- --nocapture` exit 0（1 passed / 7 filtered），desktop 全测 8 passed / 0 failed，desktop fmt check exit 0。
- 重建：修复提交后在干净工作树执行 `bash scripts/release.sh`，**exit 0**、耗时 246s、HEAD `bdf8106`、`worktree_clean=yes`；pacman 包 sha256 `e8694df9e6c0cc89d1c98a4db9978500fb32aeb32c6dcd46bd253fba0f51f95a`；源码归档 sha256 `ca715e548ee4829c04cbaa5ad4e4cd6f38b08d9762f0ff496b352630ebabcca8`；`SHA256SUMS` sha256 `34d1b2f015744158a68b52f40d3887195c786de5bb784d75fbde7dcb7ebc66c7`。

## 最终命令、退出码与关键计数

| 命令 | 退出码 | 关键结果 |
|---|---|---|
| `bash release/scripts/full-gate.sh r5` | **0** | cargo **316 passed / 0 failed**（57 个 test result）、Web **30**（7 文件）、desktop **8**、tsc/fmt/fmt_desktop 0 字节、static `ok=true checked=14 failures=[]`、verify selftest ok、verify report `ok=true hard_failures=[] warnings=[]`、workspace PASS（`post-fix-full-gate-console.log` 与各 `*.log`） |
| `bash scripts/release-verify.sh all` | **0** | install=0、smoke=0、checksums=0、scan=0（`post-fix-verify-console.log`） |
| `bash scripts/release-verify.sh install` | 0 | 隔离 root 真实 `pacman -U -dd --root` exit 0；包/安装文件清单 10/10、内容哈希不一致 0；安装路径 `crm-desktop` 无图形首登成功（profile 0600、本地端口分配）→ **`/health` 200**；托盘 StatusNotifierItem 已注册且菜单可读；真实 `pacman -R` exit 0，卸载后 `-Q`/`-Ql` exit 1、安装文件残留 0、pacman local DB 条目 0、进程 0、临时目录已清 |
| `bash scripts/release-verify.sh smoke` | 0 | 0600 key：`/health` 200、首启管理员初始化、`POST /auth/login` 200、`GET /auth/me` 200；0400 key 再启 `/health` 200；`crm-backup --help` exit 2（实现无独立 help，输出用法 JSON，如实记录）；`crm-backup tick --now 2026-12-15T00:05:00Z` exit 0、`verify` exit 0；端口/进程/临时 DB、密钥、备份清理 0 残留 |
| `bash scripts/release-verify.sh checksums` | 0 | 正例 `sha256sum -c` exit 0、25/25 OK；复制到临时目录篡改 `web/dist/index.html` 1 字节 → exit 1、24 OK / 1 FAILED；`dist/r2` 原文件哈希未变、临时副本已删 |
| `bash scripts/release-verify.sh scan` | 0 | `dist/r2` 26 文件、源码归档 501 项、解包 pacman 13 文件；禁带名称（target/node_modules/临时库/日志/密钥/.env）0；私钥头 0；解包包密钥内容 0；源码归档仅命中既有测试/文档用 64-hex 常量 2 处（`docs/STATUS.md:411`、`scripts/s8_4_install_test.sh:73`，非真实密钥）与 2 个源码/测试文件名 |
| `bash scripts/release.sh`（干净树） | 0 | 246s、HEAD `bdf8106`、clean=yes；重建校验结论：包内 web-dist 与 `web/dist` 一致、25 文件 `SHA256SUMS` 自校验通过 |
| `bash scripts/release/check-versions.sh` | 0 | 四处 `0.1.0` 一致 |
| `python3 scripts/release/check-release-docs.py` | 0 | PASS（files=11 path_refs=1314 links=153 skipped=0 crm_dr 15 命令/21 flag） |
| `bash release/scripts/workspace-selfcheck.sh` | 0 | PASS |

## 环境事实（如实记录，不是产品失败）

- 系统根 `/` 安装未执行：`sudo -n true` exit 1（需密码）；以隔离可写 root 的真实 pacman 事务替代。
- 当前 bwrap+NoNewPrivs 环境下 `fakeroot chown 0:0` 探针 exit 1（EINVAL）；脚本自动改用 `unshare -Ur`（用户命名空间 root）+ 临时 `pacman.conf`（`DownloadUser = root`）执行真实 `pacman -U -dd --root`/`-Q`/`-R`，脚本优先探测 fakeroot。
- 空 HOME 首次启动会进入 S9 FirstLogin 图形对话框（阻塞），使用 `CRM_FIRST_LOGIN_SERVER/LOGIN/PASSWORD/UNLOCK` + `CRM_DISABLE_SECRET_SERVICE=1` 无图形入口复测，首登成功后由 profile 分配本地端口。
- `crm-backup` 无 `--help` 子命令，未知参数会输出用法 JSON 并 exit 2；最小 tick/verify 已实测通过。
- 托盘检查仅在 `org.kde.StatusNotifierWatcher` 可达时执行；本次 watcher 可达且托盘成功注册。

## 证据与边界

- 证据：本目录 `SUMMARY.md`、`post-fix-verify-console.log`、`post-fix-full-gate-console.log`、`install.log`、`smoke.log`、`checksums.log`、`scan.log`、`rebuild-release.log`、`cargo_test.log`、`web_test.log`、`web_tsc.log`、`fmt.log`、`fmt_desktop.log`、`desktop_test.log`、`static.log`、`verify_selftest.log`、`verify_report.log`、`workspace*.log`、`check-versions.log`、`check-release-docs.log`；修复前日志 `pre-fix-install.log`、`pre-fix-verify-console.log`。`*.log` 被 git 忽略，摘要提交。
- 收口：R5 通过后提交 `REL.R5`、打 tag `rel.r5`，恢复 `queue/CHAIN` 并调度 R6；未改 `requirements/`、`specs/`、`s9/`、`s9*` tag（`s9` 仍为 `4f8531e`）、`dist/r2` 既有交付证据；无密钥/临时库落盘。
- 仍未测/边界：真实系统根安装；真实 systemd/nginx/Caddy/TLS；`crm-dr` 真实后端；桌面真实业务 UI 的全量手工流程（本次验证到首登、本地服务、健康检查与托盘菜单）。

## 下次第一条命令（R6 入口）

`bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r6`

## 独立 verifier 复核（2026-12-15）

- fresh verifier（只读）结论：**PASS，可收口（提交 `REL.R5`、tag `rel.r5`、恢复链并调度 R6）**。
- 独立复跑：`bash release/scripts/full-gate.sh r5` exit 0（cargo 316/0、Web 30/7 文件、desktop 8、tsc/fmt/fmt_desktop 0 字节、static ok=true checked=14、verify ok=true checked=58 hard_failures=[] warnings=[]、workspace PASS）；`R5_EVIDENCE_DIR=/tmp/r5-verify-final bash scripts/release-verify.sh all` exit 0（install/smoke/checksums/scan 全通过；真实 pacman `-U`/`-R`、安装路径首登与 `/health` 200、托盘、清理；SHA256 25/25 与篡改反例；扫描禁带/密钥 0）。
- 独立核对产物：`BUILD-INFO` head_commit=`bdf8106`、worktree_clean=yes；源码归档解包与 `git archive HEAD` diff 一致；26/26 文件 mtime 晚于 HEAD；`SHA256SUMS` 25 项 OK；包内 web-dist 与 `dist/r2/web/dist` 哈希一致；安装包内桌面端实际发送平台 `linux`。
- 边界：`022edcf..HEAD` 仅 `desktop/src-tauri/src/lib.rs`；当前 diff 仅 `STATE`/`SUMMARY`/`handoff`；`rel.r4..HEAD` 对 `requirements/`、`specs/`、`s9/`、`deliverables/` 改动 0；`s9*` 14 个 tag 未动（`s9`=`4f8531e`）；无密钥/临时库/残留进程。
- verifier findings（非阻塞，[建议]）：① desktop 契约测试仍是 axum mock（`lib.rs:1746` 起），未直接触达真实迁移 CHECK，建议后续补 server 迁移集成反例（本次安装路径真实 DB 已覆盖）；② SUMMARY 的 verifier 引用已由本节补齐。
