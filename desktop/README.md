# desktop · ArchLinux 桌面（Tauri 2）

## 组成

- `src-tauri/`：Rust 壳。命令层只做参数校验 + 调用 `crm-core`（本地 SQLCipher 库、指标、同步 HTTP）。
- 前端复用 `web/` 构建产物：`tauri.conf.json` 的 `frontendDist` 指向 `../../web/dist`。

## 构建

```bash
cd web && pnpm install && pnpm build
cd ../desktop/src-tauri && cargo check      # 静态检查
cargo run                                   # 需要图形会话（WebKitGTK）
```

## 命令

| 命令 | 作用 |
|---|---|
| `init_local_db(path, key_hex, password)` | 打开/迁移本地 SQLCipher 库，初始化 admin |
| `local_list_accounts` / `local_create_account` | 本地读写（走统一写入链） |
| `local_metrics(start,end)` | 本地 M-01…M-12 |
| `local_sync_status` | `last_sync_at / pending / conflict` |
| `sync_pull(server,token,since)` / `sync_push(server,token,changes)` | 与服务端同步协议 v1 互通 |

## 密钥

生产由 `libsecret` / Secret Service 托管主密钥；本仓桌面壳通过 host 注入 `key_hex` 启动（测试环境无 Secret Service 会话时的降级路径）。换机用恢复码重新绑定，见报告 §8。

## 未测

无图形会话的环境只能跑 `cargo check`；窗口交互（托盘、文件对话框）需在 Arch 桌面手测，报告中列入未测清单。
