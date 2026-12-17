# 发行产物布局与部署拓扑（设计参考）

> 本文件是建议基线，R1/R2/R3 可按现场细化并回写本文件；细化时不得删掉「完整可交付」的必需要素（见 `EXECUTION-CONTRACT.md` §3）。

## 1 发行目录布局（git 忽略的 `dist/`）

```text
dist/crm-car-v<version>/
  README.md                         # 包内导航：版本、安装顺序、校验、支持范围
  RELEASE-NOTES.md                  # 本版功能/变更/升级注意/已知限制
  MANIFEST.md                       # 逐文件用途、版本、构建环境
  SHA256SUMS                        # 覆盖所有发行文件（不含自身）
  BUILD-INFO                        # git HEAD/tag、工具版本、平台、构建时间
  arch/x86_64/
    crm-car-bin-<version>-<pkgrel>-x86_64.pkg.tar.zst
  windows/x86_64/
    CRM-Car_<version>_x64-setup.exe
  android/
    CRM-Car_<version>_universal.apk
  server/x86_64/
    crm-server                      # 同步/Web API 服务
    crm-backup                      # 备份/恢复/增量 CLI
    crm-dr                          # 容灾/DR CLI
  server/migrations/*.sql           # 0001…0006 up/down（供参考/核对；二进制已内嵌迁移）
  server/systemd/
    crm-server.service
    crm-server.env.example
    crm-backup.service
    crm-backup.timer
  server/proxy/
    nginx.conf                      # 同源：静态 web-dist + /api → crm-server
    caddy.Caddyfile
  web/dist/                         # 可选：浏览器独立托管
  source/
    crm-car-<version>-src.tar.gz    # git archive（不含 target/node_modules）
  docs/
    INSTALL.md
    UPGRADE.md
    ROLLBACK.md
    DEPLOY.md
    KNOWN-LIMITATIONS.md
    THIRD-PARTY-NOTICES.md
    SBOM.json
    PLATFORM-CLIENTS.md
  licenses/
    LICENSE                         # MIT
```

## 2 部署拓扑

```text
                ┌──────────────────────────────┐
  浏览器 ──TLS──▶│ 反向代理（nginx/caddy，同源） │
                │  /        → web/dist 静态       │
                │  /api、/auth、/sync、/admin …   │
                └──────────────┬───────────────┘
                               │ 127.0.0.1:8787
                        ┌──────▼──────┐
                        │  crm-server  │── SQLCipher 库（CRM_DB）
                        │  systemd     │── 附件/DR 配置（按需）
                        └──────┬──────┘
                               │ 备份
                  crm-backup（systemd timer，15min 增量/每日全量）
                  crm-dr（S3/SFTP 加密快照，按凭据配置）

  桌面 crm-desktop（Tauri+内嵌本地服务/SQLCipher，pacman 安装）──同步──▶ crm-server
  Windows 在线客户端（Tauri+NSIS）──HTTPS/内网 HTTP──▶ crm-server
  Android 在线客户端（Tauri universal APK）──HTTPS/内网 HTTP──▶ crm-server
```

## 3 配置与密钥（以代码为准，R3 复核）

- `CRM_DB`：SQLCipher 库路径；`CRM_BIND`：监听地址，默认 `127.0.0.1:8787`。
- 主密钥来源优先级：`CRM_KEY_HEX`（开发/测试）→ `CRM_KEY_FILE`（0600/0400）→ systemd 凭据 `$CREDENTIALS_DIRECTORY/crm_key`。
- `CRM_ADMIN_PASSWORD`：首次空库初始化管理员密码；未设置时代码回退开发默认值，**生产文档必须要求显式设置并首登改密**。
- 健康检查：`GET /health`。
- 附件目录：`CRM_BLOB_DIR`（如适用；R3 以代码为准）。
- CORS：当前仅允许 `http://localhost:5173` / `https://localhost:5173`；生产 Web 走同源反向代理，避免依赖 dev CORS。

## 4 版本与标签

- 当前版本 `0.2.0`；八处版本一致（根 Cargo、desktop/windows/android 的 Cargo 与 tauri 配置、
  web/package.json）。
- 单元提交 `REL.<unit>: ...`；可选单元 tag `rel.r<unit>`；最终 annotated tag `v<version>` 只在 R6 创建（或 R6 确认 R5 门禁后在含发行文档的提交上创建）。
- 不改写既有 `s9*` tag；不 force-push。

## 5 仍未定的决策（R0 复核时确认，写入 STATE）

- `0.2.0` 已由平台客户端阶段升级；版本断言脚本同步扩展为八处版本。
- `crm-seed`/`crm-perf` 是否进入发行包（倾向：不进入生产必需集，可在 `source/` 或可选目录）。
- 是否新增 `.github/workflows`（建议但不阻塞发行；若加，只做测试/构建校验，不引入凭据）。
- 是否执行 `git push`/GitHub Release（取决于凭据与用户授权）。

## 6 R2 构建实现事实（2026-12-15）

- 入口：仓库根执行 `bash scripts/release.sh`；产物先暂存到 git 忽略的 `dist/r2/`（R6 再组装 `dist/crm-car-v<version>/`），成功退出码 0，任一检查/构建/校验失败非 0 且输出原因。
- `dist/r2/` 暂存布局：`arch/x86_64/crm-car-bin-<version>-<pkgrel>-x86_64.pkg.tar.zst`、`server/x86_64/{crm-server,crm-backup,crm-dr}`、`server/x86_64/optional/{crm-seed,crm-perf}`（可选开发工具，非生产必需集）、`server/migrations/*.sql`、`web/dist/`、`source/crm-car-<version>-src.tar.gz`、`licenses/LICENSE`、`BUILD-INFO`、`MANIFEST.md`、`SHA256SUMS`。
- Tauri CLI 固定 `@tauri-apps/cli@2.13.1`，通过 `npx --yes --prefer-offline` 解析（不要求 `tauri` 在 PATH），npm 缓存固定在 `target/npm-cache`；CLI 不可用或版本不符即失败。pnpm 通过 `COREPACK_HOME=target/corepack` + `corepack prepare pnpm@12.15.0 --activate` 固定，全部 install/build 使用该版本且 `pnpm --version` 与固定值不一致即失败；构建日志、`BUILD-INFO`、`MANIFEST.md` 记录实际版本。corepack 失败（需网络或本地缓存）非 0 并给出原因。pnpm store 与 XDG/TMP 均在 `target/` 下，避免只读 HOME。
- 每次运行真实重建：清空 `web/dist` 后 `pnpm --dir web install --frozen-lockfile && pnpm --dir web build`；`cargo clean --release -p crm-core -p crm-server` 后 `cargo build --release --workspace --bins --locked`（要求产出 `crm-server/crm-backup/crm-dr/crm-seed/crm-perf`，缺任一失败）；`cargo clean --release -p crm-desktop` 并删除旧 bundle 后 `npx ... build --bundles pacman --ci`。
- PKGBUILD 所有权处理：tauri 生成后由脚本确定性把 `cp -a` 改为 `cp -a --no-preserve=ownership`，再执行 `makepkg -f --noconfirm`；缺 `makepkg` 在 preflight 失败（可用 `MAKEPKG_BIN` 指向其他路径或触发缺失反例）。
- 校验：产物 mtime 必须晚于 HEAD 提交时间；解包 pacman 包后用 `diff -r` 比对包内 `usr/lib/CRM-Car/web-dist` 与仓库 `web/dist`；包内 `usr/bin/crm-desktop` 与本次构建二进制比对（归一化 Tauri 的 `__TAURI_BUNDLE_TYPE_VAR_UNK`→`_PAC` 打包标记）；`SHA256SUMS` 覆盖除自身外全部文件并可 `sha256sum -c`。工作区前置检查默认要求干净工作树，非干净即非 0 失败并列出待提交/未忽略文件；仅受控测试/开发可显式设 `RELEASE_ALLOW_DIRTY=1` 覆盖，覆盖状态记入 `BUILD-INFO` 的 `worktree_allow_dirty_override`。
