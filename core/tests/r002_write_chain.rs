use crm_core::models::*;
use crm_core::store;
use crm_core::store::CreateAccountOutcome;
use crm_core::testkit::*;

#[test]
fn test_r002_write_chain_audit() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let now = fx.now.clone();
    let before = store::cache_epoch(fx.db.conn(), "account").unwrap();
    let out = store::create_account(
        &mut fx.db,
        &rep,
        &now,
        NewAccount {
            name: "写入链客户".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let CreateAccountOutcome::Created(account) = out else {
        panic!("应创建成功")
    };
    assert_eq!(account.owner_id, rep.user_id);
    let after = store::cache_epoch(fx.db.conn(), "account").unwrap();
    assert!(after > before, "M11 缓存 epoch 应递增");

    let (action, actor, result): (String, String, String) = fx
        .db
        .conn()
        .query_row(
            "SELECT action, actor_id, result FROM audit_log WHERE entity_type='account' AND entity_id=?1 ORDER BY at DESC LIMIT 1",
            [account.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(action, "create");
    assert_eq!(actor, rep.user_id.as_str());
    assert_eq!(result, "success");

    let changes: String = fx
        .db
        .conn()
        .query_row(
            "SELECT field_changes FROM audit_log WHERE entity_id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(changes.contains("status"));
}

#[test]
fn test_r002_cross_module_update_rejected() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let out = std::process::Command::new("python3")
        .arg(repo.join("scripts/static_check.py"))
        .arg("--repo")
        .arg(&repo)
        .output()
        .expect("run static_check.py");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "静态检查失败：{stdout}");
    assert!(
        stdout.contains("\"R-002 写入只经统一链路\""),
        "缺少写入链检查项：{stdout}"
    );
}

#[test]
fn test_r002_denied_write_audited() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let now = fx.now.clone();
    let account = insert_account(&mut fx, &rep, "越权目标客户", AccountStatus::Active).unwrap();
    let viewer = fx.viewer.clone();
    let before_name: String = fx
        .db
        .conn()
        .query_row(
            "SELECT name FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    let err = store::update_account(
        &mut fx.db,
        &viewer,
        &now,
        &account.id,
        AccountPatch {
            name: Some("被越权改名".into()),
            ..Default::default()
        },
        None,
    )
    .unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);
    let name: String = fx
        .db
        .conn()
        .query_row(
            "SELECT name FROM account WHERE id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(name, before_name);

    let denied: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM audit_log WHERE entity_id=?1 AND result='denied' AND action='update'", [account.id.as_str()], |r| r.get(0))
        .unwrap();
    assert!(denied >= 1, "无权限写入必须写 audit(result=denied)");
}
