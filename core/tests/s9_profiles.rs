//! S9.A4 桌面 profile / 多用户：正例 + 反例。
//!
//! 真实进程锁用例 `s9_a4_second_instance` 通过 `std::env::current_exe()` 重入本测试二进制，
//! 子进程走 `s9_a4_lock_child` 分支；不使用桩，验证内核 flock 与退出码 3。

use crm_core::profile::{
    self, device_token_account, device_token_sha256, profile_key_account, refresh_token_account,
    BootGate, DeviceRegistration, FirstLoginRequest, IdentitySnapshot, LoginGrant, MemoryVault,
    ProfileApi, ProfileDraft, ProfileLock, ProfileManager, ProfileStore, SecretVault, SessionMode,
    TokenPair,
};
use crm_core::store::{Db, MIGRATIONS};
use crm_core::testkit;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

fn now() -> &'static str {
    "2026-12-13T10:00:00Z"
}

fn draft(user: &str, login: &str, pwd: &str, sync_since: i64) -> ProfileDraft {
    let mut d = ProfileDraft::new(
        user,
        login,
        format!("{login} 显示名"),
        "rep",
        "self",
        "http://127.0.0.1:8787",
        pwd,
    );
    d.sync_since = sync_since;
    d
}

fn make_profile(
    store: &ProfileStore,
    vault: &dyn SecretVault,
    draft: &ProfileDraft,
) -> crm_core::profile::ProfileRecord {
    let rec = store.create(draft, vault, now()).expect("create profile");
    let key = store.load_key(&rec, vault).expect("load profile key");
    let mut db = Db::open(&store.profile_db(&rec.profile_id), &key).expect("open profile db");
    db.migrate().expect("migrate profile db");
    rec
}

fn file_hash(path: &Path) -> String {
    let bytes = fs::read(path).expect("read for hash");
    crm_core::foundation::sha256_hex(&bytes)
}

fn perms(path: &Path) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).expect("metadata").permissions().mode() & 0o777
    }
    #[cfg(not(unix))]
    {
        0
    }
}

// ---------------------------------------------------------------------------
// 正例：两用户两 profile，目录/密钥/token/游标/端口全部不同
// ---------------------------------------------------------------------------

#[test]
fn s9_a4_profile_isolation() {
    let dir = TempDir::new().unwrap();
    let store = ProfileStore::new(dir.path().join("crm-car"));
    let vault = Arc::new(MemoryVault::new());
    let a = make_profile(
        &store,
        &*vault,
        &draft("user-a", "alice", "AlicePass123", 10),
    );
    let b = make_profile(&store, &*vault, &draft("user-b", "bob", "BobPass12345", 20));

    assert_ne!(a.profile_id, b.profile_id);
    assert_ne!(a.user_id, b.user_id);
    assert_ne!(
        store.profile_dir(&a.profile_id),
        store.profile_dir(&b.profile_id)
    );
    assert_ne!(a.port, b.port, "两 profile 端口必须不同");
    assert_ne!(a.sync_since, b.sync_since);
    assert_eq!(a.sync_since, 10);
    assert_eq!(b.sync_since, 20);

    let key_a = vault
        .get(&profile_key_account(&a.profile_id))
        .unwrap()
        .unwrap();
    let key_b = vault
        .get(&profile_key_account(&b.profile_id))
        .unwrap()
        .unwrap();
    assert_ne!(key_a, key_b, "两 profile 主密钥必须不同");
    let token_a = vault
        .get(&device_token_account(&a.profile_id))
        .unwrap()
        .unwrap();
    let token_b = vault
        .get(&device_token_account(&b.profile_id))
        .unwrap()
        .unwrap();
    assert_ne!(token_a, token_b, "两 profile device token 必须不同");
    assert_eq!(token_a.len(), 64);

    // 目录 0700 / profile.json 0600
    assert_eq!(perms(&store.profile_dir(&a.profile_id)), 0o700);
    assert_eq!(perms(&store.profile_json(&a.profile_id)), 0o600);

    // 一人一 profile：同一 user_id 重复创建复用目录
    let again = store
        .create(
            &draft("user-a", "alice", "AlicePass123", 10),
            &*vault,
            now(),
        )
        .unwrap();
    assert_eq!(again.profile_id, a.profile_id);
    assert_eq!(store.list().unwrap().len(), 2);
}

// ---------------------------------------------------------------------------
// 正例：启动闸门判定（Unlock 优先 active / LegacyMigrate / FirstLogin）
// ---------------------------------------------------------------------------

#[test]
fn s9_a4_boot_gate() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("crm-car");
    let store = ProfileStore::new(&root);
    let vault = Arc::new(MemoryVault::new());
    let mgr = ProfileManager::new(store, vault.clone());

    // 无 profile、无旧库 → FirstLogin
    assert_eq!(
        mgr.prepare_boot(Some(Path::new("/nonexistent/crm.db")), None)
            .unwrap(),
        BootGate::FirstLogin
    );

    // 旧单用户库存在 → LegacyMigrate（带密钥时读出 admin 登录名）
    let fx = testkit::fixture();
    assert_eq!(
        mgr.prepare_boot(Some(&fx.path()), None).unwrap(),
        BootGate::LegacyMigrate {
            admin_login: String::new()
        }
    );
    assert_eq!(
        mgr.prepare_boot(Some(&fx.path()), Some(&testkit::test_key()))
            .unwrap(),
        BootGate::LegacyMigrate {
            admin_login: "admin".into()
        }
    );

    // 有 profile → Unlock，优先 active
    let a = make_profile(
        &mgr.store,
        &*vault,
        &draft("user-gate-a", "gatea", "GatePass123", 0),
    );
    let b = make_profile(
        &mgr.store,
        &*vault,
        &draft("user-gate-b", "gateb", "GatePass456", 0),
    );
    assert_eq!(
        mgr.prepare_boot(Some(&fx.path()), None).unwrap(),
        BootGate::Unlock {
            profile_id: b.profile_id.clone()
        }
    );
    mgr.store.set_active(&a.profile_id).unwrap();
    assert_eq!(
        mgr.prepare_boot(None, None).unwrap(),
        BootGate::Unlock {
            profile_id: a.profile_id.clone()
        }
    );
}

// ---------------------------------------------------------------------------
// 反例：同 profile 第二进程退出码 3 E_PROFILE_LOCKED，库未被写
// ---------------------------------------------------------------------------

#[test]
fn s9_a4_second_instance() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("crm-car");
    let store = ProfileStore::new(&root);
    let vault = Arc::new(MemoryVault::new());
    let rec = make_profile(
        &store,
        &*vault,
        &draft("user-lock", "lock", "LockPass123", 0),
    );
    let db_path = store.profile_db(&rec.profile_id);
    let before = file_hash(&db_path);

    // 父进程持有 flock（模拟已运行的实例）。
    let _lock = ProfileLock::acquire(&root).expect("parent acquires lock");
    let sentinel = root.join("sentinel-child-wrote");

    let exe = std::env::current_exe().expect("current_exe");
    let status = std::process::Command::new(exe)
        .args(["--exact", "s9_a4_lock_child", "--nocapture"])
        .env("CRM_A4_LOCK_ROOT", &root)
        .env("CRM_A4_LOCK_SENTINEL", &sentinel)
        .status()
        .expect("spawn child test process");

    assert_eq!(
        status.code(),
        Some(3),
        "第二进程必须以退出码 3 (E_PROFILE_LOCKED) 退出"
    );
    assert!(!sentinel.exists(), "拿不到锁时子进程不得写库/写哨兵文件");
    assert_eq!(file_hash(&db_path), before, "库文件不得被第二进程修改");
}

/// 子进程分支：只在 `CRM_A4_LOCK_ROOT` 下运行；拿不到锁立即 exit(3)。
#[test]
fn s9_a4_lock_child() {
    let Ok(root) = std::env::var("CRM_A4_LOCK_ROOT") else {
        return; // 正常跑测试时跳过
    };
    // 与桌面 start_local_server 同款入口：ProfileManager::acquire_process_lock。
    let mut manager = ProfileManager::new(
        ProfileStore::new(Path::new(&root)),
        Arc::new(MemoryVault::new()),
    );
    match manager.acquire_process_lock() {
        Err(err) => {
            assert_eq!(profile::exit_code(&err), 3);
            assert_eq!(
                err.details.as_ref().unwrap()["reason"].as_str().unwrap(),
                "E_PROFILE_LOCKED"
            );
            std::process::exit(3);
        }
        Ok(()) => {
            // 若内核 flock 被绕过，则证明“会写”的路径确实会写，父进程用哨兵发现。
            let sentinel = std::env::var("CRM_A4_LOCK_SENTINEL").unwrap();
            fs::write(&sentinel, b"lock-bypassed").unwrap();
            drop(manager);
            std::process::exit(0);
        }
    }
}

// ---------------------------------------------------------------------------
// 反例：未退出当前 profile 时切账号被拒；退出释放锁后才可切
// ---------------------------------------------------------------------------

#[test]
fn s9_a4_switch_requires_exit() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("crm-car");
    let store = ProfileStore::new(&root);
    let vault = Arc::new(MemoryVault::new());
    let a = make_profile(
        &store,
        &*vault,
        &draft("user-sw-a", "swa", "SwitchPass1", 0),
    );
    let b = make_profile(
        &store,
        &*vault,
        &draft("user-sw-b", "swb", "SwitchPass2", 0),
    );

    let mut mgr = ProfileManager::new(store, vault.clone());
    let mode = mgr
        .unlock_local(&a.profile_id, "SwitchPass1", false, None, now())
        .expect("unlock A");
    assert_eq!(mode, SessionMode::ReadOnly);
    assert_eq!(
        mgr.store.active().unwrap().as_deref(),
        Some(a.profile_id.as_str())
    );

    let err = mgr
        .switch_to(&b.profile_id)
        .expect_err("must refuse switch");
    assert_eq!(
        err.details.as_ref().unwrap()["reason"].as_str().unwrap(),
        "E_SWITCH_REQUIRES_EXIT"
    );
    assert_eq!(mgr.active().unwrap().record.profile_id, a.profile_id);

    // 退出：清 active-profile、释放 flock
    mgr.logout().expect("logout");
    assert!(mgr.active().is_none());
    assert!(!mgr.lock_held());
    assert_eq!(mgr.store.active().unwrap(), None);

    // 新会话（模拟重启/重新登录）可拿锁并切换
    let mut mgr2 = ProfileManager::new(ProfileStore::new(&root), vault);
    mgr2.acquire_process_lock()
        .expect("lock released after exit");
    mgr2.switch_to(&b.profile_id).expect("switch after exit");
}

// ---------------------------------------------------------------------------
// 正例：断网本地解锁只读，不请求 server
// ---------------------------------------------------------------------------

#[test]
fn s9_a4_unlock_pwd_local() {
    let dir = TempDir::new().unwrap();
    let store = ProfileStore::new(dir.path().join("crm-car"));
    let vault = Arc::new(MemoryVault::new());
    let rec = make_profile(
        &store,
        &*vault,
        &draft("user-off", "offline", "OfflinePass1", 0),
    );
    let fake = FakeApi::new("user-off");

    let mut mgr = ProfileManager::new(store, vault);

    // 密码错误拒绝（必须在建立会话之前）
    let err = mgr
        .unlock_local(&rec.profile_id, "wrong-password", false, Some(&fake), now())
        .expect_err("wrong password");
    assert_eq!(
        err.details.as_ref().unwrap()["reason"].as_str().unwrap(),
        "E_UNLOCK_FAILED"
    );
    assert_eq!(fake.calls(), 0, "密码错误时也不得请求 server");

    let mode = mgr
        .unlock_local(&rec.profile_id, "OfflinePass1", false, Some(&fake), now())
        .expect("offline unlock");
    assert_eq!(mode, SessionMode::ReadOnly);
    assert_eq!(
        fake.calls(),
        0,
        "断网解锁不得请求 server（login/refresh/identity 均为 0）"
    );

    let active = mgr.active().unwrap();
    let db = active.db().unwrap();
    // 只读连接可查询，写入必须失败
    let count: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM user", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
    assert!(
        db.conn()
            .execute_batch("CREATE TABLE offline_write(x)")
            .is_err(),
        "离线解锁必须只读"
    );
}

// ---------------------------------------------------------------------------
// 反例：无 profile + 断网首登拒绝；正例：联网首登建 profile/密钥/token/identity
// ---------------------------------------------------------------------------

#[test]
fn s9_a4_first_login_online() {
    let dir = TempDir::new().unwrap();
    let store = ProfileStore::new(dir.path().join("crm-car"));
    let vault = Arc::new(MemoryVault::new());
    let mut mgr = ProfileManager::new(store, vault.clone());
    let req = FirstLoginRequest {
        login: "carol".into(),
        server_password: "ServerPass123".into(),
        server_url: "http://127.0.0.1:8787".into(),
        unlock_password: "LocalUnlock123".into(),
    };

    // 断网首登：拒绝且不调用任何 server 端点
    let fake = FakeApi::new("user-carol");
    let err = mgr
        .first_login_online(false, &fake, &req, now())
        .expect_err("offline first login");
    assert_eq!(
        err.details.as_ref().unwrap()["reason"].as_str().unwrap(),
        "E_FIRST_LOGIN_OFFLINE"
    );
    assert_eq!(fake.calls(), 0, "断网首登不得请求 server");
    assert!(mgr.store.list().unwrap().is_empty());

    // 联网首登：login → create profile/key → 注册设备 → 拉 identity
    let rec = mgr
        .first_login_online(true, &fake, &req, now())
        .expect("online first login");
    assert_eq!(fake.login_calls.load(Ordering::SeqCst), 1);
    assert_eq!(fake.register_calls.load(Ordering::SeqCst), 1);
    assert_eq!(fake.identity_calls.load(Ordering::SeqCst), 1);
    assert_eq!(rec.identity_epoch, 7);
    assert_eq!(rec.role_code, "admin");
    assert_eq!(
        mgr.store.active().unwrap().as_deref(),
        Some(rec.profile_id.as_str())
    );
    assert_eq!(mgr.active().unwrap().mode, SessionMode::ReadWrite);

    // server 只存 device token 的 SHA-256，不存明文
    let raw = vault
        .get(&device_token_account(&rec.profile_id))
        .unwrap()
        .unwrap();
    let stored = fake.server_token_sha.lock().unwrap().clone().unwrap();
    assert_eq!(stored, device_token_sha256(&raw));
    assert_ne!(stored, raw);
    let profile_json = fs::read_to_string(mgr.store.profile_json(&rec.profile_id)).unwrap();
    assert!(
        !profile_json.contains(&raw),
        "profile.json 不得含 token 明文"
    );
    let key_hex = vault
        .get(&profile_key_account(&rec.profile_id))
        .unwrap()
        .unwrap();
    assert!(
        !profile_json.contains(&key_hex),
        "profile.json 不得含密钥明文"
    );

    // refresh token 已入 vault；退出后 device/refresh 均保留（不因退出丢 token）
    assert_eq!(
        vault
            .get(&refresh_token_account(&rec.profile_id))
            .unwrap()
            .unwrap(),
        "refresh-in-memory"
    );
    mgr.logout_with_api(&fake).expect("logout");
    assert_eq!(fake.logout_calls.load(Ordering::SeqCst), 1);
    assert!(mgr.active().is_none());
    assert!(mgr
        .vault()
        .get(&device_token_account(&rec.profile_id))
        .unwrap()
        .is_some());
    assert!(mgr
        .vault()
        .get(&refresh_token_account(&rec.profile_id))
        .unwrap()
        .is_some());
}

// ---------------------------------------------------------------------------
// 正例：迁移旧单用户库（integrity ok / 计数一致）
// ---------------------------------------------------------------------------

#[test]
fn s9_a4_migrate_legacy() {
    let fx = testkit::fixture();
    let legacy_path = fx.path();
    let legacy_key = testkit::test_key();
    let dir = TempDir::new().unwrap();
    let store = ProfileStore::new(dir.path().join("crm-car"));
    let vault = Arc::new(MemoryVault::new());

    let legacy_users: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM user", [], |r| r.get(0))
        .unwrap();
    let legacy_accounts: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get(0))
        .unwrap();
    let legacy_contacts: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM contact", [], |r| r.get(0))
        .unwrap();

    let report = profile::migrate_legacy(
        &store,
        &*vault,
        &legacy_path,
        &legacy_key,
        "MigratePass1",
        "http://127.0.0.1:8787",
        now(),
    )
    .expect("migrate legacy");

    assert_eq!(report.record.user_id, fx.admin.user_id.as_str());
    assert_eq!(report.record.login, "admin");
    assert_eq!(report.record.role_code, "admin");
    assert_eq!(report.row_counts.get("user").copied(), Some(legacy_users));
    assert_eq!(
        report.row_counts.get("account").copied(),
        Some(legacy_accounts)
    );
    assert_eq!(
        report.row_counts.get("contact").copied(),
        Some(legacy_contacts)
    );
    let new_path = store.profile_db(&report.record.profile_id);
    let migrated = Db::open(&new_path, &legacy_key).expect("open migrated db");
    assert_eq!(migrated.user_version().unwrap(), 6);
    let integrity: String = migrated
        .conn()
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let new_accounts: i64 = migrated
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get(0))
        .unwrap();
    assert_eq!(new_accounts, legacy_accounts);
    let admin_count: i64 = migrated
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM user u JOIN role r ON r.id=u.role_id WHERE r.code='admin'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(admin_count, 1);
    drop(migrated);

    // 旧密钥关联到新 profile；active-profile 指向 admin profile
    assert_eq!(
        vault
            .get(&profile_key_account(&report.record.profile_id))
            .unwrap()
            .unwrap(),
        legacy_key.to_hex()
    );
    assert_eq!(
        store.active().unwrap().as_deref(),
        Some(report.record.profile_id.as_str())
    );
    assert_eq!(perms(&store.profile_json(&report.record.profile_id)), 0o600);
    assert!(
        !store.migration_log_path().exists(),
        "成功迁移不应写回退日志"
    );
}

// ---------------------------------------------------------------------------
// 回归：旧单用户库停在历史 user_version（如 2）时，复制后应先补齐迁移再校验，
// 不能把“旧版本库”误判为迁移失败（桌面 LegacyMigrate 真实报错）。
// ---------------------------------------------------------------------------

#[test]
fn s9_a4_migrate_legacy_from_old_version() {
    let dir = TempDir::new().unwrap();
    let legacy_path = dir.path().join("legacy-v2.db");
    let key = testkit::test_key();
    let at = now();
    {
        let db = Db::open(&legacy_path, &key).expect("open legacy");
        db.conn().execute_batch(MIGRATIONS[0].1).unwrap();
        db.conn().execute_batch(MIGRATIONS[1].1).unwrap();
        assert_eq!(db.user_version().unwrap(), 2, "旧库应只到 0001/0002");
        db.conn()
            .execute(
                "INSERT INTO team (id, name, path, active, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
                 VALUES ('01ARZ3NDEKTSV4RRFFQ69G5FA0', '总部', '/root/', 1, ?1, 'system', ?1, 'system', 1, 'system')",
                rusqlite::params![at],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO role (id, code, name, scope, permissions_json, created_at, updated_at)
                 VALUES ('01ARZ3NDEKTSV4RRFFQ69G5FA1', 'admin', '系统管理员', 'all', '{}', ?1, ?1)",
                rusqlite::params![at],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO user (id, login, display_name, email, password_hash, pwd_changed_at, role_id, team_id, created_at, updated_at)
                 VALUES ('01ARZ3NDEKTSV4RRFFQ69G5FA2', 'admin', '管理员', 'admin@example.com', 'test-hash', ?1,
                         '01ARZ3NDEKTSV4RRFFQ69G5FA1', '01ARZ3NDEKTSV4RRFFQ69G5FA0', ?1, ?1)",
                rusqlite::params![at],
            )
            .unwrap();
    }
    // 关闭后用新连接再读一次，确认版本 2 已落盘。
    let legacy = Db::open(&legacy_path, &key).expect("reopen legacy");
    assert_eq!(legacy.user_version().unwrap(), 2);
    drop(legacy);

    let store = ProfileStore::new(dir.path().join("crm-car"));
    let vault = Arc::new(MemoryVault::new());
    let report = profile::migrate_legacy(
        &store,
        &*vault,
        &legacy_path,
        &key,
        "MigratePass1",
        "",
        at,
    )
    .expect("旧版本库应能迁移成功");
    assert_eq!(report.record.login, "admin");
    assert_eq!(report.record.role_code, "admin");

    let migrated = Db::open(&store.profile_db(&report.record.profile_id), &key).unwrap();
    assert_eq!(migrated.user_version().unwrap(), 6, "复制库应补齐到当前版本");
    let integrity: String = migrated
        .conn()
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");

    // 原库必须保持旧版本与原样，不被就地升级。
    let legacy = Db::open(&legacy_path, &key).unwrap();
    assert_eq!(legacy.user_version().unwrap(), 2, "原库不得被修改");
}

// ---------------------------------------------------------------------------
// 反例：迁移校验失败回滚，原库不变
// ---------------------------------------------------------------------------

#[test]
fn s9_a4_migrate_rollback() {
    let fx = testkit::fixture();
    let dir = TempDir::new().unwrap();
    let legacy_copy = dir.path().join("legacy-crm.db");
    let escaped = legacy_copy.to_string_lossy().replace('\'', "''");
    fx.db
        .conn()
        .execute_batch(&format!("VACUUM INTO '{escaped}';"))
        .expect("copy legacy db");

    // 制造校验失败：user_version=3（未完成迁移）
    {
        let key = testkit::test_key();
        let copy = Db::open(&legacy_copy, &key).expect("open copy");
        copy.conn()
            .execute_batch("PRAGMA user_version = 3;")
            .unwrap();
        assert_eq!(copy.user_version().unwrap(), 3);
    }
    let before = file_hash(&legacy_copy);
    let legacy_key_file = dir.path().join("legacy.master.key");
    fs::write(&legacy_key_file, testkit::test_key().to_hex()).unwrap();
    let key_before = file_hash(&legacy_key_file);

    let store = ProfileStore::new(dir.path().join("crm-car"));
    let vault = Arc::new(MemoryVault::new());
    let err = profile::migrate_legacy(
        &store,
        &*vault,
        &legacy_copy,
        &testkit::test_key(),
        "MigratePass1",
        "http://127.0.0.1:8787",
        now(),
    )
    .expect_err("validation must fail");

    assert_eq!(
        err.details.as_ref().unwrap()["reason"].as_str().unwrap(),
        "E_MIGRATE_ROLLED_BACK"
    );
    assert!(
        store.list().unwrap().is_empty(),
        "失败必须删除新 profile 目录"
    );
    let log = fs::read_to_string(store.migration_log_path()).expect("migration.log");
    assert!(
        log.contains("rollback"),
        "migration.log 必须记录回退：{log}"
    );
    assert_eq!(file_hash(&legacy_copy), before, "原库必须保持不变");
    assert_eq!(
        file_hash(&legacy_key_file),
        key_before,
        "旧密钥必须保持不变"
    );
}

// ---------------------------------------------------------------------------
// 测试用 fake API：记录端点调用次数，绝不伪造 flock
// ---------------------------------------------------------------------------

struct FakeApi {
    user_id: String,
    login_calls: AtomicUsize,
    register_calls: AtomicUsize,
    identity_calls: AtomicUsize,
    refresh_calls: AtomicUsize,
    logout_calls: AtomicUsize,
    server_token_sha: Mutex<Option<String>>,
}

impl FakeApi {
    fn new(user_id: &str) -> Self {
        FakeApi {
            user_id: user_id.to_string(),
            login_calls: AtomicUsize::new(0),
            register_calls: AtomicUsize::new(0),
            identity_calls: AtomicUsize::new(0),
            refresh_calls: AtomicUsize::new(0),
            logout_calls: AtomicUsize::new(0),
            server_token_sha: Mutex::new(None),
        }
    }

    fn calls(&self) -> usize {
        self.login_calls.load(Ordering::SeqCst)
            + self.register_calls.load(Ordering::SeqCst)
            + self.identity_calls.load(Ordering::SeqCst)
            + self.refresh_calls.load(Ordering::SeqCst)
            + self.logout_calls.load(Ordering::SeqCst)
    }
}

impl ProfileApi for FakeApi {
    fn login(
        &self,
        login: &str,
        _password: &str,
        _device_id: &str,
    ) -> crm_core::foundation::Result<LoginGrant> {
        self.login_calls.fetch_add(1, Ordering::SeqCst);
        Ok(LoginGrant {
            user_id: self.user_id.clone(),
            login: login.to_string(),
            display_name: login.to_string(),
            role_code: "rep".into(),
            scope: "self".into(),
            server_url: "http://127.0.0.1:8787".into(),
            access_token: "access-in-memory".into(),
            refresh_token: "refresh-in-memory".into(),
        })
    }

    fn register_device(
        &self,
        device_id: &str,
        access_token: &str,
    ) -> crm_core::foundation::Result<DeviceRegistration> {
        self.register_calls.fetch_add(1, Ordering::SeqCst);
        assert!(!device_id.is_empty());
        assert_eq!(device_id.len(), 26, "device_id 必须是 ULID");
        assert!(!access_token.is_empty(), "注册设备必须用 access token");
        let token = "server-device-token-in-memory".to_string();
        *self.server_token_sha.lock().unwrap() = Some(device_token_sha256(&token));
        Ok(DeviceRegistration {
            device_id: device_id.to_string(),
            token,
        })
    }

    fn fetch_identity(
        &self,
        user_id: &str,
        access_token: &str,
    ) -> crm_core::foundation::Result<IdentitySnapshot> {
        self.identity_calls.fetch_add(1, Ordering::SeqCst);
        assert_eq!(user_id, self.user_id);
        assert!(!access_token.is_empty());
        Ok(IdentitySnapshot {
            identity_epoch: 7,
            role_code: "admin".into(),
            scope: "all".into(),
            display_name: "Carol".into(),
        })
    }

    fn refresh(&self, refresh_token: &str) -> crm_core::foundation::Result<TokenPair> {
        self.refresh_calls.fetch_add(1, Ordering::SeqCst);
        assert_eq!(refresh_token, "refresh-in-memory");
        Ok(TokenPair {
            access_token: "refreshed-access-in-memory".into(),
            refresh_token: "rotated-refresh-in-memory".into(),
        })
    }

    fn logout(&self, access_token: &str) -> crm_core::foundation::Result<()> {
        self.logout_calls.fetch_add(1, Ordering::SeqCst);
        assert!(!access_token.is_empty(), "logout 必须用 access token");
        Ok(())
    }
}
