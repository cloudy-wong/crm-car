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
```

## 3 配置与密钥（以代码为准，R3 复核）

- `CRM_DB`：SQLCipher 库路径；`CRM_BIND`：监听地址，默认 `127.0.0.1:8787`。
- 主密钥来源优先级：`CRM_KEY_HEX`（开发/测试）→ `CRM_KEY_FILE`（0600/0400）→ systemd 凭据 `$CREDENTIALS_DIRECTORY/crm_key`。
- `CRM_ADMIN_PASSWORD`：首次空库初始化管理员密码；未设置时代码回退开发默认值，**生产文档必须要求显式设置并首登改密**。
- 健康检查：`GET /health`。
- 附件目录：`CRM_BLOB_DIR`（如适用；R3 以代码为准）。
- CORS：当前仅允许 `http://localhost:5173` / `https://localhost:5173`；生产 Web 走同源反向代理，避免依赖 dev CORS。

## 4 版本与标签

- 当前版本 `0.1.0`；R1 决定是否升级，四处版本一致。
- 单元提交 `REL.<unit>: ...`；可选单元 tag `rel.r<unit>`；最终 annotated tag `v<version>` 只在 R6 创建（或 R6 确认 R5 门禁后在含发行文档的提交上创建）。
- 不改写既有 `s9*` tag；不 force-push。

## 5 仍未定的决策（R0 复核时确认，写入 STATE）

- 版本保持 `0.1.0` 还是升级（倾向保持首个发行 `0.1.0`，除非用户另有要求）。
- `crm-seed`/`crm-perf` 是否进入发行包（倾向：不进入生产必需集，可在 `source/` 或可选目录）。
- 是否新增 `.github/workflows`（建议但不阻塞发行；若加，只做测试/构建校验，不引入凭据）。
- 是否执行 `git push`/GitHub Release（取决于凭据与用户授权）。
