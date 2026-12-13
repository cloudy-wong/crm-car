# Tauri 桌面真机手测清单（S8.3）

> 目的：补齐 ArchLinux 桌面端（Tauri 2 + WebKitGTK）的窗口级手测证据。
> 当前环境：**有 KDE Wayland 会话**（2026-12-13 实测 `DISPLAY=:1`、`WAYLAND_DISPLAY=wayland-1`、WebKitGTK 2.54.4）。
> 已完成：桌面内嵌本地 axum 服务 + 本地 SQLCipher，窗口加载 `http://127.0.0.1:18787/`；
> **6 步交互已于 S8.3 全部执行**，记录与截图见 `deliverables/evidence/tauri-manual/S8.3-手测记录.md`。
> 截图工具：`python3 scripts/kwin_screenshot.py <out.png>`（KWin ScreenShot2）。
> 输入自动化：`wtype` 在本机报 “Compositor does not support the virtual keyboard protocol”，`ydotool` 无 `/dev/uinput`；
> 本次用 **debug 构建 + `CRM_DEV_EVAL=1`** 的 `/dev/eval` 驱动页面 JS（release 不编译）。

## 前置条件

1. ArchLinux 图形会话（X11 或 Wayland），WebKitGTK 2.54+、`libsecret`。
2. 构建：`pnpm --dir web build`，再 `cd desktop/src-tauri && cargo build`。
3. 主密钥：`CRM_KEY_HEX` 或 `CRM_KEY_FILE`（0600）；本地库路径 `CRM_DB`；本地端口 `CRM_LOCAL_BIND`（默认 `127.0.0.1:18787`）。
4. 造数：`CRM_DB=... cargo run -p crm-server --bin crm-seed -- --accounts 3000 ...`。
5. 启动：`CRM_KEY_HEX=... CRM_DB=... ./target/debug/crm-desktop`。
6. 记录人、日期、提交号与截图目录 `deliverables/evidence/tauri-manual/s8.3/`。

## 6 步手测

| # | 步骤 | 期望结果 | 证据 |
|---|---|---|---|
| 1 | **启动**：首次运行桌面端，创建/打开本地 SQLCipher 库，注入 libsecret 主密钥 | 窗口 ≤5s 可操作；库文件存在且 `strings` 无明文；无密钥时给出恢复码/初始化引导，不崩溃 | 截图 + `file <db>`、`strings -a <db> \| grep -c <业务探针>`；启动耗时记录 |
| 2 | **登录**：输入 admin 初始口令；首登强制改密；退出后重新登录 | 首登进入改密页，业务页不可达；改密后进入客户列表；错误口令 5 次锁定 15min；token 过期回登录页 | 截图 + `audit_log` 中 `action=login/login_fail` 行；`/auth/me` 返回 |
| 3 | **列表**：客户列表默认 50 行，搜索 1 个关键词，切换保存视图 | 1 万客户下列表可滚动；搜索 ≤500ms 或显示降级提示；视图列/过滤复现；掩码字段按角色显示 | 截图 + 搜索耗时/`degraded` 提示；`saved_view` 行 |
| 4 | **详情**：打开客户详情，修改行业/电话，保存；再打开商机详情推进阶段 | 保存 ≤300ms；`row_version` +1；审计新增 update；商机阶段守卫（缺金额/日期/原因）在 UI 报错而非静默失败 | 截图 + `audit_log` 新行；`row_version` 前后值 |
| 5 | **冲突裁决**：Web 改电话 A，桌面离线改电话 B 后同步；打开冲突页裁决「保留客户端/服务端」 | 冲突进入列表并显示双方字段；裁决后 `row_version` +1、其他设备可拉到新值；不可见字段不可借裁决写入 | 截图 + `conflict` 行 + `sync/changes` 拉取结果 |
| 6 | **导出**：在客户视图导出 CSV 与 XLSX，打开文件检查列/过滤/掩码 | CSV 含 UTF-8 BOM；XLSX 可被 Excel/LibreOffice 打开；仅当前视图列与过滤；rep 税号尾 4 位、viewer 全掩码；viewer 无导出入口/接口 403 | 导出文件 + 打开截图；`audit_log action=export` 行 |

## 未测项与后续

- **6 步交互**：已执行；记录见 `deliverables/evidence/tauri-manual/S8.3-手测记录.md`。
- **导出文件落盘**：验证的是 WebView 内 Blob（CSV/XLSX magic）；WebKitGTK 的“另存为”对话框/文件落盘未验证。
- **附件/远程同步**：附件端口用 `MemoryFiles`（不落盘）；本地库 ↔ 远端 server 的自动同步未接线。
- **图表 PNG**：已用真实 Chromium 159 验证 `exportSvgAsPng`（720×360，`deliverables/evidence/png/chart-export.png`）；Tauri 的 WebKitGTK 路径仍可在 6 步中顺带确认。
- **30 人并发 / 异地容灾**：自托管单进程未压测；异地容灾按需求不做。本地备份已有 `tick` + systemd/cron 模板，15 分钟 slot 正常时 RPO≤15min、RTO 演练见报告 §8.3。
- 若手测发现 UI 缺陷：按 `docs/STATUS.md` 记录复现步骤、提交号与影响，先修再更新本清单；不得用「下次再说」跳过。
