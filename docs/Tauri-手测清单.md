# Tauri 桌面真机手测清单（S8.1）

> 目的：补齐 ArchLinux 桌面端（Tauri 2 + WebKitGTK）的窗口级手测证据。
> 当前环境：本机为无显示服务器的会话（无 `DISPLAY`/`WAYLAND_DISPLAY`），**本清单 6 步均未执行**，标记为「未测」。
> 影响：桌面业务逻辑已由 `core` 本地 SQLCipher 库、`scripts/s8_dual_sync.sh`（桌面侧本地建客户/商机 + 真实 server 同步）与 `desktop/src-tauri` 的 `cargo check` 覆盖；**窗口渲染、输入、托盘/文件对话框、打包安装**仍缺真机证据，不能据此宣称桌面端整体验收通过。

## 前置条件

1. ArchLinux 图形会话（X11 或 Wayland），已安装 WebKitGTK 2.54+ 与 `libsecret`。
2. `export PATH="$HOME/.cargo/bin:$PATH"`。
3. 后端：`bash scripts/dev.sh`（server `127.0.0.1:8787`，web `127.0.0.1:5173`）。
4. 造数：`bash scripts/seed.sh --accounts 10000 --contacts 30000 --opps 30000 --activities 20000`。
5. 桌面：`cd desktop/src-tauri && cargo run`（或 `pnpm tauri dev`，以本机 Tauri CLI 为准）。
6. 记录人、日期、提交号（`git rev-parse --short HEAD`）与截图目录 `deliverables/evidence/tauri-manual/`（截图不入库时在报告写路径）。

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

- **图表 PNG 手测**：`DashboardPage` 的 SVG→canvas PNG 需真实浏览器；自动化只覆盖 SVG/CSV，保留在报告 §10 未测清单。
- **30 人并发 / RPO / RTO**：本期为自托管单进程 + 手动 `crm-backup`；未做并发压测、定时备份与异地容灾，保留在报告 §10 未测清单并写明影响。
- 若手测发现 UI 缺陷：按 `docs/STATUS.md` 记录复现步骤、提交号与影响，先修再更新本清单；不得用「下次再说」跳过。
