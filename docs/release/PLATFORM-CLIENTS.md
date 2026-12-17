# Windows / Android 在线客户端

> 适用版本：`0.2.0`。Windows 与 Android 客户端复用 `web/dist` 的 React/TypeScript 界面和
> 自托管 `crm-server` 的 HTTP API，是**在线客户端**：不包含本地 SQLCipher 库、内嵌服务、
> 离线只读 profile 或 Windows DPAPI。Linux 桌面端（`desktop/`）仍是完整本地优先桌面端。
> 宿主代码分别位于 `windows/src-tauri/` 与 `android/src-tauri/`，共享前端源码与版本号。

## 1. 架构与边界

```text
Web 前端（web/dist，随客户端打包）
        │  fetch(http/https 自托管 crm-server)
        ▼
Tauri WebView（Windows x64 / Android arm64-v8a、x86_64）
        │
        ├─ 登录页填写服务器地址（localStorage 只存地址，不存 token）
        ├─ save_export_file 命令：导出文件落盘
        └─ 其余业务逻辑全部由 crm-server 裁决
```

- 客户端不保存 access/refresh token 到持久化存储；刷新页面或重启后需重新登录。
- 用户名、密码、权限、字段掩码、同步接口与 Web 端完全一致；没有额外的客户端旁路。
- Android 17（API 37）起访问局域网服务需要 `ACCESS_LOCAL_NETWORK` 运行时权限；
  Android 客户端在启动时声明并请求该权限，登录前需在系统弹窗中允许。
- Windows 客户端安装包依赖 WebView2 Runtime（安装器默认按 Tauri 策略处理）；
  不支持 Windows 7。

## 2. 服务端 CORS 与网络

`crm-server` 默认允许浏览器开发源与 Tauri WebView 源：

```text
https://localhost:5173    http://localhost:5173
tauri://localhost         http://tauri.localhost    https://tauri.localhost
```

自托管服务部署在其他域名或端口时，用逗号分隔的 `CRM_CORS_ORIGINS` 追加来源。
客户端连接生产服务建议使用可信 HTTPS 证书的反向代理；内网 `http://` 直连仅用于受控网络。
Android 客户端为支持内网自托管服务允许明文 HTTP，但这不放宽服务端认证与授权。

## 3. 构建

### 3.1 前置条件

- 通用：Node.js 20+、npm/npx、Tauri CLI `@tauri-apps/cli@2.13.1`（通过 npx 解析）。
- Windows：Rust 目标 `x86_64-pc-windows-msvc`、`cargo-xwin`、NSIS（`makensis`）。
- Android：Rust 目标 `aarch64-linux-android` 与 `x86_64-linux-android`、`ANDROID_HOME`、
  `NDK_HOME`（或 `ANDROID_NDK_HOME`）、Java 17+（`JAVA_HOME`）、Android build-tools
  （`zipalign`、`apksigner`）。
- 发布签名（Android）：`CRM_ANDROID_KEYSTORE`、`CRM_ANDROID_KEY_ALIAS`（默认 `crmcar`）、
  `CRM_ANDROID_KEYSTORE_PASS`，可选 `CRM_ANDROID_KEY_PASS`。
  签名私钥和密码不进入仓库；本地验证可用 `CRM_ANDROID_SKIP_SIGN=1` 跳过签名。

### 3.2 构建命令

```bash
# 先构建共享前端
pnpm --dir web install --frozen-lockfile
pnpm --dir web build

# 两个客户端；产物默认写入 git 忽略的 dist/r2/
bash scripts/release-clients.sh

# 只构建一个平台
bash scripts/release-clients.sh dist/r2 windows
bash scripts/release-clients.sh dist/r2 android
```

发布构建入口 `bash scripts/release.sh` 会在构建 Linux 桌面/服务端之后调用
`scripts/release-clients.sh`，并把两个客户端加入 `dist/r2/` 与最终发行包。
Android 签名变量缺失时发布脚本会明确失败；没有有效签名不会产出可安装的 APK。

产物与哈希：

| 产物 | 路径 |
|---|---|
| Windows 安装包 | `dist/r2/windows/x86_64/CRM-Car_0.2.0_x64-setup.exe` |
| Android APK | `dist/r2/android/CRM-Car_0.2.0_universal.apk` |

## 4. 安装与首次使用

1. 先按 [`INSTALL.md`](./INSTALL.md) 部署并启动 `crm-server`，确认浏览器或 `GET /health` 可访问。
2. **Windows**：运行 `CRM-Car_<version>_x64-setup.exe` 安装并启动 CRM-Car；在登录页填写
   服务器地址（如 `https://crm.example.com/api` 或 `http://192.168.1.10:8787`）、账号与密码。
3. **Android**：安装 `CRM-Car_<version>_universal.apk`（arm64-v8a 真机或 x86_64 模拟器）；
   首次启动允许“本地网络”权限；在登录页填写服务器地址、账号与密码。
4. 登录成功后服务器若要求首次改密，客户端会进入改密页；改密完成后进入业务界面。
5. 登出并重新登录可修改服务器地址。服务器地址只写入本机 localStorage，不写入 token。

## 5. 导出文件

- Windows：`save_export_file` 使用原生保存对话框，将 CSV/XLSX/PNG 写入用户选择的位置；
  设置 `CRM_EXPORT_DIR` 时可跳过对话框（自动化验收路径）。
- Android：优先写入公共下载目录的 `CRM-Car/` 子目录，失败时回退应用数据目录的
  `exports/`。Android 上系统可能限制应用直接写公共目录，回退路径仍会向界面返回保存位置。

## 6. 验证与未测边界

- 构建验证：Windows 安装包通过 NSIS 生成并校验 PE 头；Android APK 通过 `apksigner verify`
  的 v2/v3 签名校验。证据见 `deliverables/evidence/platform-clients/`。
- Android 运行验证：在 Android API 37 x86_64 模拟器安装 APK，检查登录页、服务器地址输入与
  登录/改密流程；真实 ARM 设备未测。
- 导出验证：Windows 保存对话框与 Android 导出目录逻辑已编译；Android 上导出按钮依赖已保存视图，
  该 UI 全链路文件落盘未单独实测。
- Windows 运行验证：在 Linux 上用 `cargo-xwin` 交叉编译并经 NSIS 打包；未在真实 Windows
  主机上运行（无 Windows 宿主/显示环境），也未执行 Windows 安装器的交互式安装。该限制在
  [`KNOWN-LIMITATIONS.md`](./KNOWN-LIMITATIONS.md) 中保留。
- 两个客户端均不提供本地离线数据库、Windows DPAPI、Android 后台同步、推送或自动更新。
  这些能力仍只在 Linux 桌面端（本地 SQLCipher/profile）或未来的独立阶段中实现。
