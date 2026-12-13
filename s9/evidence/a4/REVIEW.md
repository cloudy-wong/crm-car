# S9.A4 独立验收记录（桌面 profile / 多用户）

> 验收方式：每轮由主会话起 fresh verifier 子代理（只读 diff + 独立复跑门禁），主会话复跑 full-gate。
> 分支：`s9/a4-profiles`；首版 `eddf16d`，修复版 `edd61dd`；基线 `s9.a3`。

## 第 1 轮：FAIL（2 严重 / 2 一般 / 1 建议）

- [严重] 进程锁未存活：`Boot` 是 Tauri `setup` 局部变量，`_process_lock` 随 setup 返回即 Drop，第一实例运行中第二实例不会 exit 3。核心用例只测 `ProfileLock`，未覆盖壳生命周期。
- [严重] 桌面解锁未接线：desktop 无 `ProfileManager`/`unlock_local` 调用，直接打开 active/first profile 库，不校验 `unlock_hash`；无解锁/首登/切换/退出；无 `ProfileApi` HTTP 实现。
- [一般] `ProfileApi` 与 server 契约不符：`/sync/devices` 的 token 由 server 生成并返回，`/auth/refresh` 需 refresh_token 且轮换；core 把 device token 当 refresh/bearer，丢弃 access/refresh。
- [一般] `logout` 删除持久 device token，设计只需清内存 token。
- [建议] `migrate_legacy` 未接启动/无脚本；迁移测试只断言 user 计数；端口冲突重试无测试。

## 修复（`edd61dd`，第 1 次也是唯一一次退回）

| 项 | 修复 | 位置 |
|---|---|---|
| 锁生命周期 | `Boot` 入 `app.manage`；托盘 quit → shutdown → `logout_with_api` | `desktop/src-tauri/src/lib.rs:1460`、`:1422-1443` |
| 解锁/首登接线 | `prepare_boot()` 三态（Unlock/FirstLogin/LegacyMigrate）；启动顺序 flock→prepare_boot→闸门→开库；ReadOnly 设 `query_only`；无头用 `CRM_PROFILE_UNLOCK`/`CRM_FIRST_LOGIN_*` | `core/src/profile.rs:880`、`lib.rs:1143-1244` |
| ProfileApi 契约 | `register_device` 返回 server token；refresh 轮换并只存 refresh token；`HttpProfileApi` 五端点（ureq） | `profile.rs:767`、`lib.rs:916` |
| logout | 保留 device/refresh token，只清内存/关库/清 active/释放锁 | `profile.rs:1071-1091` |
| 迁移 | `prepare_boot` 的 LegacyMigrate 接启动；迁移断言 user/account/contact；`scripts/s9_profile.sh` | `profile.rs`、`s9_profiles.rs:135` |

## 第 2 轮：PASS

独立复跑（verifier2，日志 `verify2-*.log`）：

| 命令 | 结果 |
|---|---|
| `cargo test -p crm-core --test s9_profiles` | 9 passed / 0 failed（含真子进程 `s9_a4_second_instance`） |
| `cargo test --manifest-path desktop/src-tauri/Cargo.toml` | 8 passed / 0 failed（含 5 条真实 HTTP 契约） |
| `bash s9/scripts/full-gate.sh a4`（原命令复跑） | cargo 233 / web 30 / static ok / verify hard=[] → PASS |

结论要点：`flock` 失败 exit 3 且不碰库（`lib.rs:1153-1156`）；`unlock_local` 先验 `unlock_hash` 再开库（`profile.rs:928-940`）；`ProfileApi` 五端点与 server 契约一致；白名单 9 文件合规，无 `requirements/`、`specs/`、`web/` 改动。

## 非阻断 findings（记录，不阻断 A4）

1. [一般] 桌面 online 仅看 `server_url` 非空；refresh 失败被吞仍 `ReadWrite`，真断网机器不触发 `query_only` 只读（`lib.rs:1179`、`profile.rs:942-953`）。建议 A5/A6 接在线态探测。
2. [一般] device token 未闭环：注册结果只存 vault，sync 仍读 env/DB remote_token（`lib.rs:644-676`）；迁移 profile 的 device_id 用 `dev-` 非 ULID 且未注册（`profile.rs:1269`）。建议 A5 切换同步 actor/token 时一并处理。
3. [一般] 新 profile 不生成/展示恢复码；文件回退成功仍记 `key_source=secret-service`，回退落 `secrets/` 而非 `profiles/<ulid>/master.key`（`keyboot.rs:85-91`、`profile.rs:457-464`）。
4. [建议] 5 条 HTTP 契约测试起真实 127.0.0.1 服务，但 handler 是自写 axum 复刻而非 `crm_server::router`；`unlock_local` 的 online refresh 分支无测试。
5. [建议] 第二实例用 core 子进程覆盖锁原语，未 spawn 桌面二进制；`lib.rs` exit 3 仅代码走查（SUMMARY 风险 #2 已承认）。

## 结论

**PASS**。两条严重项闭合，A4 可合并、打 tag `s9.a4`；上述非阻断项写入 `STATE.md` 已知小尾巴，交 A5/A6/S9.12。
