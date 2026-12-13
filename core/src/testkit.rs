//! 测试/脚本共用夹具：临时 SQLCipher 库 + 5 角色 + 3 团队。

use crate::crypto::MasterKey;
use crate::foundation::{Id, Locale, Result};
use crate::models::*;
use crate::store::{actor_from_user, Db};
use std::path::PathBuf;
use tempfile::TempDir;

pub const TEST_KEY_HEX: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
pub const DEFAULT_NOW: &str = "2026-06-01T00:00:00Z";

pub struct Fixture {
    pub _dir: TempDir,
    pub db: Db,
    pub now: String,
    pub team_root: Id,
    pub team_a: Id,
    pub team_b: Id,
    pub role_admin: Id,
    pub role_director: Id,
    pub role_manager: Id,
    pub role_rep: Id,
    pub role_viewer: Id,
    pub admin: Actor,
    pub director: Actor,
    pub manager: Actor,
    pub rep: Actor,
    pub rep_b: Actor,
    pub viewer: Actor,
}

pub struct FixtureActors {
    pub now: String,
    pub team_root: Id,
    pub team_a: Id,
    pub team_b: Id,
    pub admin: Actor,
    pub director: Actor,
    pub manager: Actor,
    pub rep: Actor,
    pub rep_b: Actor,
    pub viewer: Actor,
}

impl Fixture {
    pub fn into_parts(self) -> (Db, TempDir, FixtureActors) {
        let Fixture {
            _dir,
            db,
            now,
            team_root,
            team_a,
            team_b,
            role_admin: _,
            role_director: _,
            role_manager: _,
            role_rep: _,
            role_viewer: _,
            admin,
            director,
            manager,
            rep,
            rep_b,
            viewer,
        } = self;
        let actors = FixtureActors {
            now,
            team_root,
            team_a,
            team_b,
            admin,
            director,
            manager,
            rep,
            rep_b,
            viewer,
        };
        (db, _dir, actors)
    }

    pub fn actor(&self, role: RoleCode) -> Actor {
        match role {
            RoleCode::Admin => self.admin.clone(),
            RoleCode::Director => self.director.clone(),
            RoleCode::Manager => self.manager.clone(),
            RoleCode::Rep => self.rep.clone(),
            RoleCode::Viewer => self.viewer.clone(),
        }
    }

    pub fn path(&self) -> PathBuf {
        self.db.path().expect("file db").to_path_buf()
    }
}

pub fn test_key() -> MasterKey {
    MasterKey::from_hex(TEST_KEY_HEX).expect("valid test key")
}

pub fn fixture() -> Fixture {
    fixture_at(DEFAULT_NOW)
}

pub fn fixture_at(now: &str) -> Fixture {
    let dir = TempDir::new().expect("tempdir");
    let path = dir.path().join("crm-test.db");
    let key = test_key();
    let mut db = Db::open(&path, &key).expect("open db");
    db.migrate().expect("migrate");
    let mut fx = Fixture {
        _dir: dir,
        db,
        now: now.to_string(),
        team_root: Id::new(),
        team_a: Id::new(),
        team_b: Id::new(),
        role_admin: Id::new(),
        role_director: Id::new(),
        role_manager: Id::new(),
        role_rep: Id::new(),
        role_viewer: Id::new(),
        admin: dummy_actor("admin"),
        director: dummy_actor("director"),
        manager: dummy_actor("manager"),
        rep: dummy_actor("rep"),
        rep_b: dummy_actor("rep_b"),
        viewer: dummy_actor("viewer"),
    };
    seed(&mut fx).expect("seed");
    fx
}

fn dummy_actor(name: &str) -> Actor {
    Actor {
        user_id: Id::new(),
        display_name: name.into(),
        role: RoleCode::Rep,
        scope: Scope::SelfOnly,
        team_id: Id::new(),
        team_path: "/".into(),
        device_id: format!("dev-{name}"),
        locale: Locale::ZhCn,
    }
}

fn seed(fx: &mut Fixture) -> Result<()> {
    let now = fx.now.clone();
    // teams
    for (id, name, parent, path) in [
        (&fx.team_root, "总部", None, "/root/"),
        (
            &fx.team_a,
            "华北",
            Some(fx.team_root.as_str().to_string()),
            "/root/a/",
        ),
        (
            &fx.team_b,
            "华东",
            Some(fx.team_root.as_str().to_string()),
            "/root/b/",
        ),
    ] {
        fx.db.conn().execute(
            "INSERT INTO team (id, name, parent_id, path, active, created_at, created_by, updated_at, updated_by, row_version, origin_device_id) VALUES (?1,?2,?3,?4,1,?5,'system',?5,'system',1,'system')",
            rusqlite::params![id.as_str(), name, parent, path, now],
        )?;
    }
    // roles
    for (id, code, name, scope, perms) in [
        (
            &fx.role_admin,
            "admin",
            "系统管理员",
            "all",
            r#"{"M1":["C","R","U","D","X","B"]}"#,
        ),
        (
            &fx.role_director,
            "director",
            "销售总监",
            "all",
            r#"{"M1":["C","R","U","D","X","B"]}"#,
        ),
        (
            &fx.role_manager,
            "manager",
            "销售经理",
            "team_tree",
            r#"{"M1":["C","R","U","D","X","B"]}"#,
        ),
        (
            &fx.role_rep,
            "rep",
            "销售代表",
            "self",
            r#"{"M1":["C","R","U","X"]}"#,
        ),
        (&fx.role_viewer, "viewer", "只读", "all", r#"{"M1":["R"]}"#),
    ] {
        fx.db.conn().execute(
            "INSERT INTO role (id, code, name, scope, permissions_json, is_system, created_at, created_by, updated_at, updated_by, row_version, origin_device_id) VALUES (?1,?2,?3,?4,?5,1,?6,'system',?6,'system',1,'system')",
            rusqlite::params![id.as_str(), code, name, scope, perms, now],
        )?;
    }
    // users
    let specs: [(Id, Id, Id, &str); 6] = [
        (
            fx.admin.user_id.clone(),
            fx.role_admin.clone(),
            fx.team_root.clone(),
            "admin",
        ),
        (
            fx.director.user_id.clone(),
            fx.role_director.clone(),
            fx.team_root.clone(),
            "director",
        ),
        (
            fx.manager.user_id.clone(),
            fx.role_manager.clone(),
            fx.team_a.clone(),
            "manager",
        ),
        (
            fx.rep.user_id.clone(),
            fx.role_rep.clone(),
            fx.team_a.clone(),
            "rep",
        ),
        (
            fx.rep_b.user_id.clone(),
            fx.role_rep.clone(),
            fx.team_b.clone(),
            "rep_b",
        ),
        (
            fx.viewer.user_id.clone(),
            fx.role_viewer.clone(),
            fx.team_root.clone(),
            "viewer",
        ),
    ];
    for (user_id, role, team, login) in specs {
        fx.db.conn().execute(
            "INSERT INTO user (id, login, display_name, email, password_hash, password_algo, must_change_pwd, pwd_changed_at, role_id, team_id, status, locale, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
             VALUES (?1,?2,?3,?4,'test-hash','argon2id',0,?5,?6,?7,'active','zh-CN',?5,'system',?5,'system',1,'system')",
            rusqlite::params![user_id.as_str(), login, login, format!("{login}@example.com"), now, role.as_str(), team.as_str()],
        )?;
        let user = crate::store::load_user(fx.db.conn(), &user_id)?;
        let actor = actor_from_user(&user, &format!("dev-{login}"));
        match login {
            "admin" => fx.admin = actor,
            "director" => fx.director = actor,
            "manager" => fx.manager = actor,
            "rep" => fx.rep = actor,
            "rep_b" => fx.rep_b = actor,
            "viewer" => fx.viewer = actor,
            _ => {}
        }
    }
    Ok(())
}

pub fn set_password(fx: &mut Fixture, user: &Id, hash: &str) -> Result<()> {
    fx.db.conn().execute(
        "UPDATE user SET password_hash=?2 WHERE id=?1",
        rusqlite::params![user.as_str(), hash],
    )?;
    Ok(())
}

/// 直接在事务内插一条客户（绕过 dedupe，供状态机/指标夹具使用）。
pub fn insert_account(
    fx: &mut Fixture,
    owner: &Actor,
    name: &str,
    status: AccountStatus,
) -> Result<Account> {
    let id = Id::new();
    let now = fx.now.clone();
    fx.db.conn().execute(
        "INSERT INTO account (id, name, norm_name, industry, status, owner_id, team_id, source, level, depth, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
         VALUES (?1,?2,?3,'其他',?4,?5,?6,'自建','C',1,?7,?8,?7,?8,1,?9)",
        rusqlite::params![id.as_str(), name, crate::rules::normalize_name(name), status.as_str(), owner.user_id.as_str(), owner.team_id.as_str(), now, owner.user_id.as_str(), owner.device_id],
    )?;
    fx.db.conn().execute(
        "INSERT INTO audit_log (id, at, actor_id, actor_device, action, entity_type, entity_id, field_changes, result) VALUES (?1,?2,?3,?4,'create','account',?5,?6,'success')",
        rusqlite::params![Id::new().as_str(), now, owner.user_id.as_str(), owner.device_id, id.as_str(), serde_json::to_string(&serde_json::json!([{"field":"status","before":null,"after":status.as_str()}]))?],
    )?;
    crate::store::get_account(fx.db.conn(), &id)
}

/// 写一条 status 变更审计（M-11 夹具）。
pub fn audit_status_change(
    fx: &mut Fixture,
    account_id: &Id,
    from: AccountStatus,
    to: AccountStatus,
    at: &str,
    action: &str,
    reason: &str,
) -> Result<()> {
    fx.db.conn().execute(
        "INSERT INTO audit_log (id, at, actor_id, actor_device, action, entity_type, entity_id, field_changes, result, reason) VALUES (?1,?2,?3,?4,?5,'account',?6,?7,'success',?8)",
        rusqlite::params![
            Id::new().as_str(), at, fx.admin.user_id.as_str(), fx.admin.device_id, action, account_id.as_str(),
            serde_json::to_string(&serde_json::json!([{"field":"status","before":from.as_str(),"after":to.as_str()}])).unwrap_or_default(), reason
        ],
    )?;
    fx.db.conn().execute(
        "UPDATE account SET status=?2, updated_at=?3 WHERE id=?1",
        rusqlite::params![account_id.as_str(), to.as_str(), at],
    )?;
    Ok(())
}

pub fn add_contact(fx: &mut Fixture, account: &Id, name: &str, primary: bool) -> Result<Id> {
    let id = Id::new();
    let now = fx.now.clone();
    fx.db.conn().execute(
        "INSERT INTO contact (id, account_id, name, mobile, is_primary, decision_role, status, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
         VALUES (?1,?2,?3,?4,?5,'未知','active',?6,?7,?6,?7,1,?8)",
        rusqlite::params![id.as_str(), account.as_str(), name, format!("139{}", &id.as_str()[18..]), primary as i64, now, fx.admin.user_id.as_str(), fx.admin.device_id],
    )?;
    Ok(id)
}

pub fn add_contract(
    fx: &mut Fixture,
    actor: &Actor,
    account: &Id,
    status: ContractStatus,
) -> Result<Id> {
    let id = Id::new();
    let now = fx.now.clone();
    let today = &now[0..10];
    fx.db.conn().execute(
        "INSERT INTO contract (id, contract_no, title, account_id, amount_cents, currency, sign_date, start_date, end_date, status, payment_terms, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
         VALUES (?1,?2,'测试合同',?3,100000,'CNY',?4,?4,?4,?5,'一次性',?6,?7,?6,?7,1,?8)",
        rusqlite::params![id.as_str(), format!("HT-{}", &id.as_str()[18..]), account.as_str(), today, status.as_str(), now, actor.user_id.as_str(), actor.device_id],
    )?;
    Ok(id)
}

pub fn add_open_opportunity(
    fx: &mut Fixture,
    actor: &Actor,
    account: &Id,
    stage: OppStage,
) -> Result<Id> {
    let id = Id::new();
    let now = fx.now.clone();
    fx.db.conn().execute(
        "INSERT INTO opportunity (id, code, name, account_id, stage, amount_cents, currency, probability, expected_close_date, owner_id, team_id, source, stage_entered_at, stage_weight, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
         VALUES (?1,?2,'测试商机',?3,?4,10000,'CNY',50,'2026-07-01',?5,?6,'自建',?7,75,?7,?8,?7,?8,1,?9)",
        rusqlite::params![id.as_str(), format!("OPP-{}", &id.as_str()[18..]), account.as_str(), stage.as_str(), actor.user_id.as_str(), actor.team_id.as_str(), now, actor.user_id.as_str(), actor.device_id],
    )?;
    Ok(id)
}
