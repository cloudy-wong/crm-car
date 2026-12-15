# CRM-Car v0.1.0

首个可交付发行版：Arch Linux x86_64 桌面端（Tauri 2 + SQLCipher）、自托管同步服务 `crm-server`、同源 Web 客户端，以及 `crm-backup`/`crm-dr` 备份与容灾 CLI。

- 版本：`0.1.0`（四处版本一致）
- 源码基线：`81aadb9`（`REL.R6-prep`）；发行 tag `v0.1.0` → `781d9fc`
- 完整发行包：`crm-car-v0.1.0.tar.gz`（解压后根目录含 `MANIFEST.md`、`SHA256SUMS`；内含 pacman 包、服务端二进制、迁移、systemd/反代、Web 构建、源码归档、发行文档与许可证）
- 发布说明与未测边界见仓库 [README](https://github.com/cloudy-wong/crm-car/blob/master/README.md)、[INSTALL](https://github.com/cloudy-wong/crm-car/blob/master/docs/release/INSTALL.md) 与 [KNOWN-LIMITATIONS](https://github.com/cloudy-wong/crm-car/blob/master/docs/release/KNOWN-LIMITATIONS.md)

## 下载资产

| 文件 | 用途 |
|---|---|
| `crm-car-v0.1.0.tar.gz` | 完整发行包（推荐） |
| `crm-car-bin-0.1.0-1-x86_64.pkg.tar.zst` | Arch Linux 桌面安装包（`crm-car-bin`，含 `crm-desktop` 与 web-dist） |
| `crm-car-0.1.0-src.tar.gz` | 源码归档（`git archive`，不含 `target`/`node_modules`/`dist`） |
| `crm-car-v0.1.0-assets.sha256` | 以上资产的 SHA256 清单 |

## 校验

```bash
sha256sum -c crm-car-v0.1.0-assets.sha256

tar -xzf crm-car-v0.1.0.tar.gz
cd crm-car-v0.1.0
sha256sum -c SHA256SUMS
```

完整包内 `SHA256SUMS` 覆盖除自身外全部文件（48 项）；任一行 `FAILED` 即不要安装。也可以用包内 `MANIFEST.md` 查看逐文件用途。

## 安装入口

```bash
sudo pacman -U arch/x86_64/crm-car-bin-0.1.0-1-x86_64.pkg.tar.zst
```

服务端、systemd、同源反代、首次管理员与升级/回滚步骤见包内 `docs/INSTALL.md`、`docs/DEPLOY.md`、`docs/UPGRADE.md`、`docs/ROLLBACK.md`。

## 已知限制

17 条未测/部分/不做边界保持原状态，未改写为 PASS，详见 `docs/KNOWN-LIMITATIONS.md`；包括真实主机 systemd、真实 nginx/Caddy 语法与 TLS、真实 S3/MinIO/SFTP 后端、真实系统根 `/` 安装、真实桌面 GTK 全量交互等。未测不等于通过，部署前请阅读该文件。
