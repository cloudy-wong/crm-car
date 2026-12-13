# S9.A4 证据摘要（桌面 profile / 多用户）

> 单元：S9.A4；分支 `s9/a4-profiles`；修复基线提交 `eddf16d`。
> 结论：**PASS（第二轮修复，verifier 严重项已闭合）**。REVIEW.md 由主会话/验收子代理写。

## 0. 本轮修复（对应 verifier 严重/一般项）

| # | 问题 | 修复位置 |
|---|---|---|
| 1 | `Boot` 是 setup 局部变量，flock 随 setup 返回即释放 | `desktop/src-tauri/src/lib.rs:809,1460`：`Boot` 放入 `app.manage(boot)`，`manager: Mutex<Option<ProfileManager>>` 持有进程锁直到进程退出；托盘 quit 走 `shutdown()` (`lib.rs:1430`) 先 best-effort `logout_with_api` 再 `app.exit` |
| 2 | 桌面启动绕过本地 unlock_hash 直接开库 | `core/src/profile.rs:880` 新增 `prepare_boot(legacy_db, legacy_key)` → `BootGate::{Unlock, FirstLogin, LegacyMigrate}`（active 优先）；`lib.rs:1143` `start_local_server` 先 flock（失败 exit 3，不碰库）→ prepare_boot → 按闸门收集输入；Unlock 走 `unlock_local`，FirstLogin 走 `first_login_online`，LegacyMigrate 走 `migrate_legacy` 后解锁；无头/脚本用 `CRM_PROFILE_UNLOCK`、`CRM_FIRST_LOGIN_{SERVER,LOGIN,PASSWORD,UNLOCK}`，不打印密码/token |
| 3 | ProfileApi 与 server 契约错位 | `profile.rs:767` 重定契约：`register_device(device_id, access)` 返回 server token、`fetch_identity(user_id, access)`、`refresh(refresh)` 返回轮换 `TokenPair`、`logout(access)`；`unlock_local` 只用 vault 中 `refresh:<ulid>` 静默刷新（`profile.rs:915`）；first_login 保存 access(内存)/refresh(vault)/server device token(vault)，device_id 改为 ULID（`profile.rs:972`）。`lib.rs:916` 新增 ureq `HttpProfileApi`：POST /auth/login、/sync/devices、/auth/refresh、/auth/logout、GET /sync/identity?since=0 |
| 4 | logout 删除 device token | `profile.rs:1073`：只清内存 access/关库/清 active/释放锁；vault 的 `device:<ulid>` 与 `refresh:<ulid>` 保留 |
| 5 | 迁移证据与计数 | `core/tests/s9_profiles.rs:135` 新增 `s9_a4_boot_gate`（三分支）；迁移用例显式断言 user/account/contact（`:479`）；第二实例子进程改走 `ProfileManager::acquire_process_lock`（与桌面同入口）；`scripts/s9_profile.sh` 可复现四类证据 |

## 1. 交付内容

| 文件 | 行 | 内容 |
|---|---|---|
| `core/src/profile.rs` | 1–1312 | profile 目录/JSON、0700/0600、SecretVault、独立密钥/token、端口、flock、prepare_boot/unlock/first_login/logout、旧库迁移回滚 |
| `core/src/crypto.rs` | 215–330 | `ProfileSecretProvider`：`service=crm-car, account=profile:<ulid>` |
| `desktop/src-tauri/src/keyboot.rs` | 58–143 | `SecretToolVault`/`FallbackVault`、`resolve_profile_key` |
| `desktop/src-tauri/src/lib.rs` | 809–1737 | Boot managed state、GTK 启动闸门、`HttpProfileApi`、start_local_server 接线、shutdown、契约测试 |
| `core/tests/s9_profiles.rs` | 1–717 | 9 个测试（8 验收 + 1 真进程锁子分支） |
| `scripts/s9_profile.sh` | 新 | 可复现：gate 判定/迁移成功/回滚/第二实例 exit 3/HTTP 契约 |

## 2. 验收用例

`cargo test -p crm-core --test s9_profiles`：**9 passed / 0 failed**。
`cargo test --manifest-path desktop/src-tauri/Cargo.toml`：**8 passed / 0 failed**（含新增 `tests::test_http_profile_api_contract`：axum 临时端口按 server 真实契约断言登录→注册设备→identity→refresh→logout 5 条请求/响应，断言 Bearer 与请求体字段）。

| 用例 | 类型 | 断言 |
|---|---|---|
| `s9_a4_profile_isolation` | 正 | 两用户两目录/密钥/token/游标/端口不同；0700/0600；同 user_id 复用 |
| `s9_a4_boot_gate` | 正 | 无 profile→FirstLogin；有旧库→LegacyMigrate（带 key 时 `admin_login=admin`）；有 profile→Unlock 且 active 优先 |
| `s9_a4_second_instance` | 反 | `current_exe()` 真子进程重入；子进程走 `ProfileManager` 锁，退出码 3、reason `E_PROFILE_LOCKED`、库 SHA-256 不变、无哨兵 |
| `s9_a4_switch_requires_exit` | 反 | 未退出切换 `E_SWITCH_REQUIRES_EXIT`；退出后释放锁可切 |
| `s9_a4_unlock_pwd_local` | 正 | 断网只读（`PRAGMA query_only` 写失败）；错误密码 `E_UNLOCK_FAILED`；fake API 0 调用 |
| `s9_a4_first_login_online` | 正+反 | 断网 `E_FIRST_LOGIN_OFFLINE` 且 0 调用；联网 login/register/identity 各 1；device_id 为 ULID；刷新 token 入 vault；退出后 device+refresh 仍在 |
| `s9_a4_migrate_legacy` | 正 | `VACUUM INTO`、integrity ok、user_version=4、admin 唯一、user/account/contact 计数一致；旧密钥关联、active 指向新 profile |
| `s9_a4_migrate_rollback` | 反 | user_version=3 触发回滚：新目录删除、`migration.log` 有 rollback、原库/密钥 SHA-256 不变 |
| `test_http_profile_api_contract`（desktop） | 正 | 5 条真实 HTTP 契约；access 用作 Bearer，refresh 轮换，refresh token 单独传递 |

## 3. 门禁（实测）

| 命令 | 结果 |
|---|---|
| `cargo test --workspace` | **233 passed / 0 failed**（基线 232 + boot_gate 1） |
| `cargo test --manifest-path desktop/src-tauri/Cargo.toml` | **8 passed / 0 failed** |
| `pnpm --dir web test` / `tsc --noEmit` | 通过（见 `web_test.log` / `web_tsc.log`） |
| `cargo fmt --all --check` / desktop fmt | exit 0 |
| `python3 scripts/static_check.py --repo .` | `ok=true` |
| `python3 kit/scripts/verify.py --selftest` | ok |
| `python3 kit/scripts/verify.py --report ...` | hard 0 |
| `bash s9/scripts/full-gate.sh a4` | **S9 GATE PASS · a4** |
| `bash scripts/s9_profile.sh` | **S9.A4 PROFILE EVIDENCE OK**（`profile_repro.log`） |

日志：`s9/evidence/a4/{cargo_test,desktop_test,web_test,web_tsc,fmt,fmt_desktop,static,verify_selftest,verify_report,profile_repro}.log`。

## 4. 关键口径

- 启动顺序：`flock`（失败 exit 3，不碰库）→ `prepare_boot`（只读 profile.json/目录）→ 闸门输入 → unlock/first-login/migrate → 才打开并可能写库。
- 只读：离线解锁对连接执行 `PRAGMA query_only=ON`，本地服务可查询、写失败；`ensure_admin` 只在 ReadWrite 会话执行。
- token：server 只存 `sha256(token)`；access 仅内存；refresh 存 vault 的 `refresh:<ulid>` 并随 server 轮换覆盖；退出保留 device/refresh。
- 迁移失败：删除新 profile 目录、保留旧库/密钥、`migration.log` 追加 rollback；成功后才 `set_active`。

## 5. 风险 / 未覆盖

1. **桌面 UI 无自动化测试**：GTK 解锁/首登对话框依赖图形环境，CI 未覆盖；自动化只覆盖环境变量覆盖路径与 core/HTTP 契约。GTK 表单代码仅编译通过，未做真实点击测试。
2. **真实桌面二进制第二实例未直接 spawn**：GUI 启动需显示环境；改为 core 子进程走同一 `ProfileManager::acquire_process_lock` 路径验证 exit 3。
3. **first-run 恢复码页面不再出现在 profile 启动路径**（旧单用户流程由 LegacyMigrate 取代）；profile 密钥恢复仍靠 Secret Service/`master.key`，恢复码展示未回归测试。
4. Secret Service 在无 keyring CI 未实测；测试用 `MemoryVault`，`CRM_DISABLE_SECRET_SERVICE=1` 可强制 0600 回退。
5. 迁移只校验全表计数（含 user/account/contact），未做逐行业务字段比对；WAL 未 checkpoint 的旧库依赖 `VACUUM INTO` 的已提交视图。
6. 只读会话下本地 axum 路由仍接受写请求并由 SQLite 拒绝（预期行为），UI 未对写失败做专门提示。
