# R5 验证与安装演练摘要（2026-12-15）

- 单元：R5（fresh worker）；结论：**FAIL / 阻塞（未完成）**——全量门禁、安装/卸载、服务端冒烟、SHA256 正反例、发行包扫描均执行并留证，但安装路径 `crm-desktop` 启动/健康检查被**产品缺陷**阻塞（非环境原因）；按「失败即停、不改业务代码」停止，等待后续代码单元修复。
- 新增：`scripts/release-verify.sh`（白名单内；`all|install|smoke|checksums|scan`，日志落 `release/evidence/r5/`，不写 `dist/r2` 与既有交付证据；未 commit/tag）。
- 门禁：`bash release/scripts/full-gate.sh r5` → **exit 0**：cargo 316 passed/0 failed（57 个 test result）、Web 30（7 文件）、desktop 8、tsc/fmt/fmt_desktop 0 字节、static ok=true checked=14 failures=[]、verify selftest ok、verify report ok=true hard_failures=[] warnings=[]、workspace PASS（`full-gate-console.log` 等）。

## 阻塞缺陷（产品，非环境）

| 项 | 事实 |
|---|---|
| 发送端 | `desktop/src-tauri/src/lib.rs:1258` `HttpProfileApi::register_device` 发送 `{"platform":"desktop"}` |
| 约束端 | `migrations/0001_init.sql:581` `platform TEXT NOT NULL CHECK (platform IN ('linux','web','windows','android'))`；`server/src/auth.rs::register_device` 原样落库 |
| 实测 | 安装路径 `crm-desktop` 用 S9 无图形首登入口（临时 `crm-server` + `CRM_FIRST_LOGIN_{SERVER,LOGIN,PASSWORD,UNLOCK}` + `CRM_DISABLE_SECRET_SERVICE=1`）：`/auth/login` 200、`profiles/<ulid>/profile.json` 已生成（0600）并分配本地端口，但 `POST /sync/devices` 返回 **500** `CHECK constraint failed: platform IN ('linux','web','windows','android')`；本地 `/health` 永不启动，托盘/运行未测 |
| 漏检原因 | S9.A4 `test_http_profile_api_contract` 仅用 mock axum 契约，未走真实迁移约束（见 `s9/evidence/a4/SUMMARY.md`） |
| 证据 | `install.log`、`verify-console.log` |
| 最小修复建议（交后续代码单元；本单元未改业务代码） | 统一 `device.platform` 枚举：desktop 改发 `linux`（无需迁移/旧库兼容），或 server 归一化 `desktop→linux` 并同步迁移/文档；修复后必须重建 `dist/r2/` 再复测 |

## 命令、退出码与关键计数

| 命令 | 退出码 | 关键结果 |
|---|---|---|
| `bash scripts/release-verify.sh all` | **1**（预期：install 失败） | install=1、smoke=0、checksums=0、scan=0 |
| `bash scripts/release-verify.sh install` | **1** | 隔离 root 真实 `pacman -U -dd --root` exit 0；`pacman -Q`=`crm-car-bin 0.1.0-1`；文件清单 10/10、内容哈希不一致 0、关键文件存在；桌面首登 500 致 `/health` 超时（上述缺陷）；真实 `pacman -R` exit 0；卸载后 `-Q`/`-Ql` exit 1（未找到）、安装文件残留 0、pacman local DB 条目 0、进程残留 0、临时 root/home/server 目录已删 |
| 环境事实（如实记录） | — | `sudo -n true` exit 1（系统根 `/` 安装未执行）；本会话 bwrap+NoNewPrivs 下 `fakeroot chown 0:0` exit 1 EINVAL，改用 `unshare -Ur` + 临时 `pacman.conf`（`DownloadUser = root`；pacman 7 默认 `alpm`=970 在 userns 中 chown EINVAL）执行真实 pacman 事务 |
| `bash scripts/release-verify.sh smoke` | **0** | 0600 key：`/health` 200、首启 `初始化：<admin_id>`、`POST /auth/login` 200（`must_change_pwd=true`）、`GET /auth/me` 200；0400 key 再启 `/health` 200、`初始化：exists`；`crm-backup --help` exit 2（无独立 help，输出用法 JSON）；`crm-backup tick --now 2026-12-15T00:05:00Z` exit 0 产出 daily 备份、`verify` exit 0；停止后端口释放、临时 DB/key/备份已删、进程残留 0 |
| `bash scripts/release-verify.sh checksums` | **0** | 正例 `sha256sum -c` exit 0：25/25 OK（`SHA256SUMS` sha256=`0a306e16…b2b8`，自身不列入）；反例：复制到临时目录篡改 `web/dist/index.html` 1 字节 → exit 1，24 OK/1 FAILED；`dist/r2` 原文件哈希未变、临时副本已删 |
| `bash scripts/release-verify.sh scan` | **0** | `dist/r2` 26 文件 / 源码归档 479 项 / 解包 pacman 13 文件（10 安装文件+3 元数据）：禁带名称（target/node_modules/临时库/日志/密钥/.env）0；私钥头 0；解包包密钥内容 0；源码归档仅命中既有测试/文档用 64-hex 常量 2 处（`docs/STATUS.md:411`、`scripts/s8_4_install_test.sh:73`，值 `000102…1e1f`）与 2 个源码/测试文件名（`secret_roundtrip.rs`、`secret_service_test.sh`），非真实密钥 |
| `bash scripts/release/check-versions.sh` | 0 | 四处 `0.1.0` 一致 |
| `python3 scripts/release/check-release-docs.py` | 0 | PASS：files=11 path_refs=1314 links=153 skipped=0 crm_dr 15 命令/21 flag placeholders=0 promises=0 absolute_paths=0 |
| `bash release/scripts/workspace-selfcheck.sh` | 0 | PASS |

## 证据与边界

- 证据：本目录 `SUMMARY.md`、`verify-console.log`、`install.log`、`smoke.log`、`checksums.log`、`scan.log`、`full-gate-console.log`、`cargo_test.log`、`web_test.log`、`web_tsc.log`、`fmt.log`、`fmt_desktop.log`、`desktop_test.log`、`static.log`、`verify_selftest.log`、`verify_report.log`、`workspace*.log`、`check-versions.log`、`check-release-docs.log`（`*.log` 被 git 忽略）。
- 未测/未完成：安装路径 `crm-desktop` 本地 `/health` 200 与托盘（被上述产品缺陷阻塞，非环境失败）；真实系统根安装；真实 systemd/nginx/Caddy/TLS（沿用 R3/R4 边界）。
- 残留风险：该缺陷阻断桌面「首次登录→本地库→/health」主流程，R6 在修复/重建/复测前不得组装发布 `v0.1.0`；`crm-dr` usage 文本 `[ARCHIVE]` 与实现 `--archive` 不一致（R4 已记录，代码侧待修）。
- 未 commit/未打 tag；未改业务代码、`requirements/`、`specs/`、`s9/`、`release/queue/**`、`release/prompts/**`；queue/CHAIN 由主会话处理停链。
- 下次第一条命令（后续代码单元修复并重建 `dist/r2/` 后）：`bash scripts/release-verify.sh all && bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r5`

## 独立 verifier 与主会话复核（2026-12-15）

- 主会话独立复跑 `bash release/scripts/full-gate.sh r5`：**exit 0**（cargo 316 passed/0 failed、Web 30、desktop 8、tsc/fmt/fmt_desktop 0 字节、static checked=14 failures=[]、verify selftest/report 通过、workspace PASS；`lead-full-gate-console.log` 与各 `*.log`）。
- 主会话独立复跑 `bash scripts/release-verify.sh all`：**exit 1**（仅 install 因 platform 缺陷失败；smoke/checksums/scan 各自 exit 0；`lead-verify-console.log`）。
- 独立 fresh verifier（只读）独立复现：`POST /sync/devices` 传 `platform:"desktop"` 返回 500，传 `platform:"linux"` 返回 200；源码链为 `desktop/src-tauri/src/lib.rs:1258` → `server/src/http.rs:1478-1489` → `server/src/auth.rs:455-456` → `migrations/0001_init.sql:581` 的 CHECK 枚举冲突；desktop mock 测试还断言 `"desktop"`（`lib.rs:1936`），因此 full-gate 绿仍漏检。verifier 结论：**FAIL / 阻塞，不可验收**。
- verifier findings：① [严重] platform 契约产品缺陷阻断安装路径首登与本地 `/health`，须后续代码单元修复、改测试、重建 `dist/r2/`、复测，R6 前不得发布；② [建议] worker 原始 `full-gate-console.log`/`verify-console.log` 被主会话复跑覆盖，建议后续按 run-id 分目录保留日志（本次 `lead-*.log` 保留）；③ [建议] 脚本/摘要未提交（按用户「仅 PASS 提交/tag」未 commit，停链快照保留在工作区）；④ [建议] `crm-backup --help` exit 2 已如实记录，可随修复单元处理。
- 边界复核：业务代码、`requirements/`、`specs/`、`s9/`、`s9*` tag（`s9` 仍为 `4f8531e`）、`dist/r2`、既有 `deliverables/evidence/` 均未改；无密钥/临时库落盘，无 `crm-server`/`crm-desktop` 残留进程。
- 停链：`release/queue/CHAIN` 已置 `enabled=0, next=R5`；未调度 R6；无 commit/tag。
