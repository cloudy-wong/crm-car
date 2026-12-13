# S9.A4 证据摘要（桌面 profile / 多用户）

> 单元：S9.A4；分支 `s9/a4-profiles`；基线 tag `s9.a3`。
> 结论：**PASS（有 1 项桌面接线缺口，见 §5）**。REVIEW.md 由主会话/验收子代理写。

## 1. 交付内容

| 文件 | 行 | 内容 |
|---|---|---|
| `core/src/profile.rs`（新） | 1–1239 | profile 目录/JSON、0700/0600、SecretVault、独立密钥/token、端口分配、flock 进程锁、登录/解锁/切换/退出、旧库迁移与回滚 |
| `core/src/lib.rs` | 25 | 导出 `profile` 模块 |
| `core/src/crypto.rs` | 215–330 | `ProfileSecretProvider`：Secret Service `service=crm-car, account=profile:<ulid>` |
| `desktop/src-tauri/src/keyboot.rs` | 58–143 | `SecretToolVault`/`FallbackVault`（Secret Service→0600 文件）、`resolve_profile_key` 分级密钥 |
| `desktop/src-tauri/src/lib.rs` | 811, 816–880 | `Boot._process_lock`；启动先 `flock(runtime/active.lock)`，失败 `E_PROFILE_LOCKED` + 退出码 3；按 active-profile 选库/端口（仅 `127.0.0.1`）/profile 密钥 |
| `core/tests/s9_profiles.rs`（新） | 1–603 | 8 个测试（7 验收 + 1 真进程锁子分支） |

## 2. 验收用例（`cargo test -p crm-core --test s9_profiles`）

结果：**8 passed / 0 failed**（含 1 个真实子进程锁分支）。

| 用例 | 类型 | 断言 |
|---|---|---|
| `s9_a4_profile_isolation` | 正 | 两用户两目录/两密钥/两 token/两游标/端口不同；目录 0700、profile.json 0600；同 user_id 复用 |
| `s9_a4_second_instance` | 反 | `current_exe()` 真子进程重入；父进程持 flock 时子进程退出码 **3**、details.reason `E_PROFILE_LOCKED`、库文件 SHA-256 不变、哨兵文件不存在 |
| `s9_a4_lock_child` | 子分支 | 仅 `CRM_A4_LOCK_ROOT` 下运行；拿不到锁 `assert exit_code==3` 后 `exit(3)` |
| `s9_a4_switch_requires_exit` | 反 | 未退出时 `switch_to` 返回 `E_SWITCH_REQUIRES_EXIT`；退出后 active-profile 清空、flock 释放、新会话可拿锁并切换 |
| `s9_a4_unlock_pwd_local` | 正 | 断网 `unlock_local` 只读（`PRAGMA query_only`，写失败）、可查询；fake API 调用总数 **0**；错误密码 `E_UNLOCK_FAILED` 且不请求 server |
| `s9_a4_first_login_online` | 正+反 | 无 profile 断网首登 `E_FIRST_LOGIN_OFFLINE` 且 server 调用 0；联网首登 login/register/identity 各 1 次；identity_epoch=7；server 只存 `sha256(token)`；profile.json 不含 token/密钥明文 |
| `s9_a4_migrate_legacy` | 正 | `VACUUM INTO` + admin 唯一；`integrity_check=ok`、`user_version=4`、22 表计数与旧库一致；旧主密钥关联到 profile；active-profile 指向 admin |
| `s9_a4_migrate_rollback` | 反 | `user_version=3` 触发校验失败 → 新 profile 目录删除、`migration.log` 含 rollback、原库与原密钥 SHA-256 不变 |

## 3. 门禁（实测）

| 命令 | 结果 |
|---|---|
| `cargo test --workspace` | **232 passed / 0 failed**（基线 224 + A4 8） |
| `cargo test --manifest-path desktop/src-tauri/Cargo.toml` | **7 passed / 0 failed** |
| `pnpm --dir web test` | **30 passed / 0 failed** |
| `pnpm --dir web exec tsc --noEmit` | exit 0 |
| `cargo fmt --all --check` / desktop fmt | exit 0 |
| `python3 scripts/static_check.py --repo .` | `ok=true` |
| `python3 kit/scripts/verify.py --selftest` | `{"ok": true, "selftest": "good accepted / bad rejected"}` |
| `python3 kit/scripts/verify.py --report ...` | `ok=true`，hard 0 |
| `bash s9/scripts/full-gate.sh a4` | **S9 GATE PASS · a4** |

日志：`s9/evidence/a4/{cargo_test,web_test,web_tsc,fmt,fmt_desktop,desktop_test,static,verify_selftest,verify_report}.log`；基线日志 `baseline-*.log`。

## 4. 关键实现口径

- 目录：`<data>/profiles/<ulid>/{profile.json,crm.db,master.key?,secrets/}` 0700；文件 0600（原子写 tmp+rename）。
- 一人一 profile：`find_by_user` 命中即复用；不同 user_id 独立目录。
- 进程锁：FFI `flock(fd, LOCK_EX|LOCK_NB)`（无新 crate），失败 `ErrorCode::Locked` + details `E_PROFILE_LOCKED`；`profile::exit_code()`=3；Drop 释放。
- 端口：自实现 CRC-32/IEEE；`18000+%1000`，跳过其它 profile 已占端口并 `bind 127.0.0.1` 探测，最多 20 次。
- 解锁：Argon2id(m=64MB,t=3,p=4) + 16B 随机盐；只校验 `unlock_hash`，离线连接设 `query_only=ON`。
- 首登：`ProfileApi` 端口（login/register_device/fetch_identity/refresh/logout）；断网在调用 API 前拒绝。
- 迁移：迁移后校验 integrity/user_version/admin 唯一/全表计数一致；失败删目录、保留旧库与密钥、追加 `migration.log`。

## 5. 风险 / 未覆盖 / 需主会话决策

1. **桌面解锁 UI/HTTP 未接线**：`ProfileManager` 的解锁/首登编排与 fake API 已测，但桌面壳尚无登录/解锁窗口，也未实现 `ProfileApi` 的 ureq HTTP 版本；`lib.rs` 目前只接线 flock、profile 选择、端口、分级密钥。若 A4 要求 GUI 可操作，需主会话决定是否追加（涉及 `web/`，超出本单元白名单）。
2. Secret Service 未在无 keyring 的 CI 中实测：测试用 `MemoryVault`；`ProfileSecretProvider`/`SecretToolVault` 仅编译与沿用 `keyboot` 既有 `secret-tool` 口径。`CRM_DISABLE_SECRET_SERVICE=1` 可强制 0600 回退。
3. 迁移只验证全表计数一致，未做逐行业务字段比对；旧库若存在 WAL 未 checkpoint，`VACUUM INTO` 已包含已提交事务。
4. `flush`/fsync 为 `sync_all().ok()`（profile.json 原子 rename）；掉电窗口未压测。
5. 端口探测在测试机 18000–19000 段可用；生产多 profile 并发首登的端口竞争仅单进程内串行（跨进程靠 bind 失败 +1）。
