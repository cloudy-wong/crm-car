//! S9.A3 身份同步验收（core 侧）：下行投影、独立 identity_apply、FK 暂存、
//! 桌面 push 拒绝、权限 epoch 递增、since/seq 幂等、team 树移动。

use crm_core::foundation::Id;
use crm_core::models::*;
use crm_core::store::{self, admin, Db};
use crm_core::sync::{self, IdentityChange, IdentityPage};
use crm_core::testkit::{fixture, test_key, FixtureActors};
use serde_json::{json, Value};

fn setup() -> (Db, tempfile::TempDir, FixtureActors) {
    fixture().into_parts()
}

fn role_id(db: &Db, code: &str) -> String {
    db.conn()
        .query_row(
            "SELECT id FROM role WHERE code=?1 AND deleted_at IS NULL",
            [code],
            |r| r.get(0),
        )
        .unwrap()
}

fn team_of(db: &Db, id: &str) -> Value {
    let raw: String = db
        .conn()
        .query_row(
            "SELECT id || '|' || path FROM team WHERE id=?1",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    let (tid, path) = raw.split_once('|').unwrap();
    json!({ "id": tid, "path": path })
}

fn epoch(db: &Db, key: &str) -> i64 {
    store::cache_epoch(db.conn(), key).unwrap()
}

fn make_team(
    db: &mut Db,
    actors: &FixtureActors,
    now: &str,
    name: &str,
    parent: Option<&str>,
) -> String {
    let input: admin::CreateTeamInput = serde_json::from_value(json!({
        "name": name,
        "parent_id": parent,
    }))
    .unwrap();
    let out = admin::create_team(db, &actors.admin, now, input).unwrap();
    out["team"]["id"].as_str().unwrap().to_string()
}

fn make_user(
    db: &mut Db,
    actors: &FixtureActors,
    now: &str,
    login: &str,
    role: &str,
    team: &str,
) -> String {
    let input: admin::CreateUserInput = serde_json::from_value(json!({
        "login": login,
        "display_name": format!("显示名-{login}"),
        "email": format!("{login}@example.com"),
        "role_id": role,
        "team_id": team,
    }))
    .unwrap();
    let (user, _temp) = admin::create_user(db, &actors.admin, now, input).unwrap();
    user["id"].as_str().unwrap().to_string()
}

fn identity_rec(entity: &str, id: &str, fields: Value, seq: i64) -> IdentityChange {
    IdentityChange {
        seq,
        entity: entity.to_string(),
        entity_id: id.to_string(),
        op: "upsert".into(),
        row_version: 1,
        fields,
        deleted_at: None,
        at: "2026-12-13T00:00:00Z".into(),
    }
}

fn team_rec(id: &str, parent: Option<&str>, path: &str, seq: i64) -> IdentityChange {
    identity_rec(
        "team",
        id,
        json!({
            "id": id,
            "name": format!("S9-{id}"),
            "parent_id": parent,
            "path": path,
            "leader_id": null,
            "active": 1,
            "created_at": "2026-12-13T00:00:00Z",
            "updated_at": "2026-12-13T00:00:00Z",
            "deleted_at": null,
            "row_version": 1,
            "origin_device_id": "srv",
        }),
        seq,
    )
}

fn role_rec(id: &str, seq: i64) -> IdentityChange {
    identity_rec(
        "role",
        id,
        json!({
            "id": id,
            "code": "rep",
            "name": "rep",
            "scope": "self",
            "is_system": 1,
            "created_at": "2026-12-13T00:00:00Z",
            "updated_at": "2026-12-13T00:00:00Z",
        }),
        seq,
    )
}

fn user_rec(id: &str, role: &str, team: &str, login: &str, seq: i64) -> IdentityChange {
    identity_rec(
        "user",
        id,
        json!({
            "id": id,
            "login": login,
            "display_name": login,
            "email": format!("{login}@example.com"),
            "role_id": role,
            "team_id": team,
            "manager_id": null,
            "status": "active",
            "locale": "zh-CN",
            "must_change_pwd": 1,
            "created_at": "2026-12-13T00:00:00Z",
            "updated_at": "2026-12-13T00:00:00Z",
            "deleted_at": null,
            "row_version": 1,
            "origin_device_id": "srv",
        }),
        seq,
    )
}

fn latest_change(db: &Db, entity: &str, id: &str) -> (String, i64, Option<String>, Value) {
    let (op, rv, del, payload): (String, i64, Option<String>, Option<String>) = db
        .conn()
        .query_row(
            "SELECT op, entity_row_version, entity_deleted_at, payload FROM change_log
             WHERE entity=?1 AND entity_id=?2 ORDER BY seq DESC LIMIT 1",
            [entity, id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    (
        op,
        rv,
        del,
        serde_json::from_str(&payload.unwrap_or_default()).unwrap_or(Value::Null),
    )
}

#[test]
fn s9_a3_identity_downlink() {
    let (mut db, dir, actors) = setup();
    let now = actors.now.clone();
    // 客户端镜像 = 建号前的 server 库副本（VACUUM INTO，同 ULID 基线）。
    let client_path = dir.path().join("client.db");
    db.conn()
        .execute("VACUUM INTO ?1", [client_path.to_str().unwrap()])
        .unwrap();
    let mut client = Db::open(&client_path, &test_key()).unwrap();

    let rep = role_id(&db, "rep");
    let team = make_team(&mut db, &actors, &now, "S9 华东", None);
    let user = make_user(&mut db, &actors, &now, "s9a3-down", &rep, &team);
    // 角色无管理写路径，测试直接补一条白名单角色变更行（只追加）。
    let role_row = sync::identity_snapshot(db.conn(), "role", &rep).unwrap();
    store::append_change(
        db.conn(),
        "role",
        &rep,
        ChangeOp::Upsert,
        1,
        &role_row,
        None,
        "s9-a3-test",
        &now,
    )
    .unwrap();

    // 1) 管理建号同事务进 change_log（entity/entity_id/op/row_version/deleted_at）。
    let (entity, op, rv, del): (String, String, i64, Option<String>) = db
        .conn()
        .query_row(
            "SELECT entity, op, entity_row_version, entity_deleted_at FROM change_log
             WHERE entity='user' AND entity_id=?1 ORDER BY seq DESC LIMIT 1",
            [&user],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(entity, "user");
    assert_eq!(op, "upsert");
    assert!(rv >= 1);
    assert!(del.is_none());

    // 2) 拉取：三类都有，seq 为当前最大 seq，epoch 同值。
    let page = sync::identity_pull(db.conn(), 0).unwrap();
    assert!(page.seq > 0);
    assert!(!page.roles.is_empty() && !page.teams.is_empty() && !page.users.is_empty());
    assert_eq!(page.epoch, page.identity_epoch);

    // 3) 投影白名单：绝不出现口令/令牌/锁定字段。
    let forbidden = [
        "password_hash",
        "failed_attempts",
        "locked_until",
        "access_hash",
        "refresh_hash",
        "token_hash",
        "pwd_changed_at",
    ];
    let u = page
        .users
        .iter()
        .find(|c| c.entity_id == user)
        .expect("user change present");
    for key in forbidden {
        assert!(u.fields.get(key).is_none(), "用户投影不得包含 {key}");
    }
    assert_eq!(u.fields["login"].as_str(), Some("s9a3-down"));
    assert_eq!(u.fields["status"].as_str(), Some("active"));
    for key in [
        "id",
        "login",
        "display_name",
        "email",
        "role_id",
        "team_id",
        "row_version",
    ] {
        assert!(u.fields.get(key).is_some(), "用户投影缺字段 {key}");
    }
    for role in &page.roles {
        assert!(role.fields.get("permissions_json").is_none());
        assert!(role.fields.get("password_hash").is_none());
    }

    // 4) 应用到本地镜像：顺序 role → team → user，本地可见。
    let report = sync::identity_apply(&mut client, &now, &page).unwrap();
    let pos = |needle: &str| {
        report
            .order
            .iter()
            .position(|k| k.starts_with(needle))
            .unwrap_or_else(|| panic!("order 缺少 {needle}: {:?}", report.order))
    };
    assert!(pos("role:") < pos("team:"));
    assert!(pos("team:") < pos("user:"));
    assert!(report.applied >= 2, "team+user 应写入本地：{:?}", report);
    let local_login: String = client
        .conn()
        .query_row("SELECT login FROM user WHERE id=?1", [&user], |r| r.get(0))
        .unwrap();
    assert_eq!(local_login, "s9a3-down");
    assert_eq!(team_of(&client, &team)["id"].as_str(), Some(team.as_str()));

    // 5) 相同 since 重复拉取幂等：不重复应用、change_log 不新增。
    let before_changes: i64 = client
        .conn()
        .query_row("SELECT count(*) FROM change_log", [], |r| r.get(0))
        .unwrap();
    let again = sync::identity_pull(db.conn(), page.seq).unwrap();
    assert_eq!(again.seq, page.seq);
    assert!(again.roles.is_empty() && again.teams.is_empty() && again.users.is_empty());
    let report2 = sync::identity_apply(&mut client, &now, &page).unwrap();
    assert_eq!(report2.applied, 0, "同版本记录不得重复应用");
    let after_changes: i64 = client
        .conn()
        .query_row("SELECT count(*) FROM change_log", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        before_changes, after_changes,
        "identity_apply 不得写 change_log"
    );
}

#[test]
fn s9_a3_identity_push_reject() {
    let (mut db, _dir, actors) = setup();
    let now = actors.now.clone();
    let before_users: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM user", [], |r| r.get(0))
        .unwrap();
    for entity in ["user", "team", "role"] {
        let change = PushChange {
            change_id: Id::new(),
            entity: entity.to_string(),
            entity_id: Id::new(),
            op: ChangeOp::Upsert,
            base_row_version: None,
            fields: serde_json::Map::new(),
            base_fields: serde_json::Map::new(),
            deleted_at: None,
        };
        let first = sync::push(&mut db, &actors.rep, &now, std::slice::from_ref(&change)).unwrap();
        assert_eq!(first[0].status, PushStatus::Rejected, "{entity} 必须拒绝");
        assert_eq!(
            first[0].reason.as_deref(),
            Some(sync::IDENTITY_SERVER_AUTHORITY)
        );
        // 重复 change_id 仍幂等返回同一拒绝结果。
        let again = sync::push(&mut db, &actors.rep, &now, std::slice::from_ref(&change)).unwrap();
        assert_eq!(again[0].status, PushStatus::Rejected);
        assert_eq!(again[0].change_id, change.change_id);
    }
    let after_users: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM user", [], |r| r.get(0))
        .unwrap();
    assert_eq!(before_users, after_users, "身份 push 不得落业务表");
    let conflicts: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM conflict", [], |r| r.get(0))
        .unwrap();
    assert_eq!(conflicts, 0, "身份 push 不得建 conflict");
}

#[test]
fn s9_a3_team_fk_order() {
    let (server_db, dir, _actors) = setup();
    let path = dir.path().join("fk.db");
    server_db
        .conn()
        .execute("VACUUM INTO ?1", [path.to_str().unwrap()])
        .unwrap();
    let mut client = Db::open(&path, &test_key()).unwrap();
    let now = "2026-12-13T00:00:00Z";
    let rep = client
        .conn()
        .query_row(
            "SELECT id FROM role WHERE code='rep' AND deleted_at IS NULL",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .unwrap_or_else(|| Id::new().to_string());
    let need_role = client
        .conn()
        .query_row("SELECT 1 FROM role WHERE id=?1", [&rep], |_| Ok(()))
        .is_err();
    let parent = Id::new().to_string();
    let child = Id::new().to_string();
    let user = Id::new().to_string();

    let mut page1 = IdentityPage::default();
    if need_role {
        page1.roles.push(role_rec(&rep, 1));
    }
    page1
        .teams
        .push(team_rec(&child, Some(&parent), "/s9/parent/child/", 2));
    page1.users.push(user_rec(&user, &rep, &child, "s9fk", 3));
    let report = sync::identity_apply(&mut client, now, &page1).unwrap();
    assert!(
        report.staged >= 2,
        "缺父团队/缺团队用户应暂存：{:?}",
        report
    );
    assert!(report.warnings.is_empty(), "首轮不足 3 次不写 warning");
    let staged: i64 = client
        .conn()
        .query_row(
            "SELECT count(*) FROM sync_state WHERE key LIKE 'identity:stage:%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(staged, 2, "暂存 team+user 两条");

    // 父到达后下一轮成功，无 FK 错误。
    let mut page2 = page1.clone();
    page2.teams.push(team_rec(&parent, None, "/s9/parent/", 4));
    let report2 = sync::identity_apply(&mut client, now, &page2).unwrap();
    assert_eq!(report2.staged, 0, "{:?}", report2);
    assert!(report2.applied >= 3);
    assert!(
        report2
            .order
            .iter()
            .position(|k| k == &format!("team:{parent}"))
            < report2
                .order
                .iter()
                .position(|k| k == &format!("team:{child}"))
    );
    let local_team: String = client
        .conn()
        .query_row("SELECT team_id FROM user WHERE id=?1", [&user], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(local_team, child);
    let left: i64 = client
        .conn()
        .query_row(
            "SELECT count(*) FROM sync_state WHERE key LIKE 'identity:stage:%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn s9_a3_identity_stage_three_failures() {
    let (server_db, dir, _actors) = setup();
    let path = dir.path().join("fail.db");
    server_db
        .conn()
        .execute("VACUUM INTO ?1", [path.to_str().unwrap()])
        .unwrap();
    let mut client = Db::open(&path, &test_key()).unwrap();
    let now = "2026-12-13T00:00:00Z";
    let parent = Id::new().to_string();
    let child = Id::new().to_string();
    let mut page = IdentityPage::default();
    page.teams
        .push(team_rec(&child, Some(&parent), "/x/child/", 1));

    for round in 1..=3 {
        let report = sync::identity_apply(&mut client, now, &page).unwrap();
        assert_eq!(report.staged, 1, "第 {round} 轮仍应暂存");
        if round == 3 {
            assert!(!report.warnings.is_empty(), "3 次失败必须返回 warning");
        }
    }
    let err: String = client
        .conn()
        .query_row(
            "SELECT value FROM sync_state WHERE key='identity:error'",
            [],
            |r| r.get(0),
        )
        .expect("3 次失败必须写 identity:error");
    assert!(err.contains(&child));
    let stage: String = client
        .conn()
        .query_row(
            "SELECT value FROM sync_state WHERE key=?1",
            [format!("identity:stage:team:{child}")],
            |r| r.get(0),
        )
        .expect("暂存数据不得丢失");
    assert!(stage.contains(&child));
}

#[test]
fn s9_a3_epoch_bump() {
    let (mut db, _dir, actors) = setup();
    let now = actors.now.clone();
    let rep_role = role_id(&db, "rep");
    let manager_role = role_id(&db, "manager");
    let team_a = make_team(&mut db, &actors, &now, "S9-A", None);
    let team_b = make_team(&mut db, &actors, &now, "S9-B", None);
    let user = make_user(&mut db, &actors, &now, "s9a3-epoch", &rep_role, &team_a);
    let key = format!("identity:user:{user}");
    let (mut u, mut g) = (epoch(&db, &key), epoch(&db, "identity:global"));

    let apply_input =
        |value: Value| -> admin::UpdateUserInput { serde_json::from_value(value).unwrap() };
    let uid = Id::from_str_checked(&user).unwrap();
    admin::update_user(
        &mut db,
        &actors.admin,
        &now,
        &uid,
        apply_input(json!({"role_id": manager_role})),
    )
    .unwrap();
    let (nu, ng) = (epoch(&db, &key), epoch(&db, "identity:global"));
    assert!(nu > u && ng > g, "改角色后 epoch 递增");
    (u, g) = (nu, ng);

    admin::update_user(
        &mut db,
        &actors.admin,
        &now,
        &uid,
        apply_input(json!({"team_id": team_b})),
    )
    .unwrap();
    let (nu, ng) = (epoch(&db, &key), epoch(&db, "identity:global"));
    assert!(nu > u && ng > g, "改团队后 epoch 递增");
    (u, g) = (nu, ng);

    admin::update_user(
        &mut db,
        &actors.admin,
        &now,
        &uid,
        apply_input(json!({"manager_id": actors.admin.user_id.as_str()})),
    )
    .unwrap();
    let (nu, ng) = (epoch(&db, &key), epoch(&db, "identity:global"));
    assert!(nu > u && ng > g, "改 manager 后 epoch 递增");
    (u, g) = (nu, ng);

    admin::set_user_status(&mut db, &actors.admin, &now, &uid, "disabled").unwrap();
    let (nu, ng) = (epoch(&db, &key), epoch(&db, "identity:global"));
    assert!(nu > u && ng > g, "改状态后 epoch 递增");

    // team 树移动：子树内用户 epoch 递增、子树 path 更新可见。
    let parent = make_team(&mut db, &actors, &now, "S9-P", None);
    let child = make_team(&mut db, &actors, &now, "S9-C", Some(&parent));
    let user2 = make_user(&mut db, &actors, &now, "s9a3-move", &rep_role, &child);
    let key2 = format!("identity:user:{user2}");
    let (u2, g2) = (epoch(&db, &key2), epoch(&db, "identity:global"));
    let before_path = team_of(&db, &child)["path"].as_str().unwrap().to_string();
    let input: admin::UpdateTeamInput = serde_json::from_value(json!({"parent_id": null})).unwrap();
    admin::update_team(
        &mut db,
        &actors.admin,
        &now,
        &Id::from_str_checked(&child).unwrap(),
        input,
    )
    .unwrap();
    assert!(
        epoch(&db, "identity:global") > g2,
        "team 移动应递增 identity:global"
    );
    assert!(
        epoch(&db, &key2) > u2,
        "team 移动应递增子树用户 identity:user"
    );
    let after_path = team_of(&db, &child)["path"].as_str().unwrap().to_string();
    assert_ne!(before_path, after_path, "team path 应变化");
    let page = sync::identity_pull(db.conn(), 0).unwrap();
    let moved = page
        .teams
        .iter()
        .filter(|c| c.entity_id == child)
        .max_by_key(|c| c.seq)
        .expect("移动后的 team 应出现在下行");
    assert_eq!(moved.fields["path"].as_str(), Some(after_path.as_str()));
}

#[test]
fn s9_a3_subtree_move_downlink() {
    let (mut db, dir, actors) = setup();
    let now = actors.now.clone();
    let client_path = dir.path().join("move.db");
    db.conn()
        .execute("VACUUM INTO ?1", [client_path.to_str().unwrap()])
        .unwrap();
    let mut client = Db::open(&client_path, &test_key()).unwrap();
    let rep = role_id(&db, "rep");
    let parent = make_team(&mut db, &actors, &now, "S9-MP", None);
    let child = make_team(&mut db, &actors, &now, "S9-MC", Some(&parent));
    let _user = make_user(&mut db, &actors, &now, "s9a3-mv", &rep, &child);
    let since: i64 = db
        .conn()
        .query_row("SELECT COALESCE(MAX(seq),0) FROM change_log", [], |r| {
            r.get(0)
        })
        .unwrap();
    let before_path = team_of(&db, &child)["path"].as_str().unwrap().to_string();
    let epoch_before = epoch(&db, "identity:global");
    let input: admin::UpdateTeamInput = serde_json::from_value(json!({"name": "S9-MP2"})).unwrap();
    admin::update_team(
        &mut db,
        &actors.admin,
        &now,
        &Id::from_str_checked(&parent).unwrap(),
        input,
    )
    .unwrap();
    let after_path = team_of(&db, &child)["path"].as_str().unwrap().to_string();
    assert_ne!(before_path, after_path, "父改名后子团队 path 必须变化");
    assert!(
        epoch(&db, "identity:global") > epoch_before,
        "子树移动递增 identity:global"
    );

    let page = sync::identity_pull(db.conn(), since).unwrap();
    let child_change = page
        .teams
        .iter()
        .filter(|c| c.entity_id == child)
        .max_by_key(|c| c.seq)
        .expect("F1：子团队 path 变更必须进入 change_log 下行");
    assert_eq!(
        child_change.fields["path"].as_str(),
        Some(after_path.as_str())
    );

    let report = sync::identity_apply(&mut client, &now, &page).unwrap();
    assert!(report.applied >= 1, "{:?}", report);
    assert_eq!(
        team_of(&client, &child)["path"].as_str(),
        Some(after_path.as_str()),
        "本地镜像 child path 必须更新"
    );
}

#[test]
fn s9_a3_admin_writes_change_log() {
    let (mut db, _dir, actors) = setup();
    let now = actors.now.clone();
    let rep = role_id(&db, "rep");
    let team = make_team(&mut db, &actors, &now, "S9-LOG", None);
    let empty_team = make_team(&mut db, &actors, &now, "S9-LOG2", None);
    let user = make_user(&mut db, &actors, &now, "s9a3-log", &rep, &team);
    let uid = Id::from_str_checked(&user).unwrap();

    // reset_password：同一事务追加 change_log（must_change_pwd=1）。
    admin::reset_password(&mut db, &actors.admin, &now, &uid).unwrap();
    let (op, rv, del, payload) = latest_change(&db, "user", &user);
    assert_eq!(op, "upsert");
    assert!(rv >= 2);
    assert!(del.is_none());
    assert_eq!(payload["must_change_pwd"].as_i64(), Some(1));

    // unlock：再追加一条 upsert。
    admin::unlock_user(&mut db, &actors.admin, &now, &uid).unwrap();
    let (op, rv2, _, _) = latest_change(&db, "user", &user);
    assert_eq!(op, "upsert");
    assert!(rv2 > rv);

    // team 停用（A1 无 DELETE 端点，边界见 SUMMARY）：active=0 进 change_log。
    let input: admin::UpdateTeamInput = serde_json::from_value(json!({"active": false})).unwrap();
    admin::update_team(
        &mut db,
        &actors.admin,
        &now,
        &Id::from_str_checked(&empty_team).unwrap(),
        input,
    )
    .unwrap();
    let (op, _, del, payload) = latest_change(&db, "team", &empty_team);
    assert_eq!(op, "upsert");
    assert!(del.is_none());
    assert_eq!(payload["active"].as_i64(), Some(0));

    // user 删除：墓碑行，entity_deleted_at 非空。
    admin::delete_user(&mut db, &actors.admin, &now, &uid).unwrap();
    let (op, rv3, del, payload) = latest_change(&db, "user", &user);
    assert_eq!(op, "delete");
    assert_eq!(del.as_deref(), Some(now.as_str()));
    assert!(rv3 > rv2);
    assert_eq!(payload["deleted_at"].as_str(), Some(now.as_str()));
}
