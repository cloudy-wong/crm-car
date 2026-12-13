use crm_core::models::*;
use crm_core::store::{self, BatchAction, BatchOutcome};
use crm_core::testkit::*;

fn many(fx: &mut Fixture, n: usize) -> Vec<crm_core::Id> {
    let admin = fx.admin.clone();
    (0..n)
        .map(|i| {
            insert_account(
                fx,
                &admin,
                &format!("批量客户{i:04}"),
                AccountStatus::Active,
            )
            .unwrap()
            .id
        })
        .collect()
}

#[test]
fn test_r011_batch_200_sync() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let rep_b = fx.rep_b.clone();
    let ids = many(&mut fx, 200);
    let out: BatchOutcome = store::run_batch(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &ids,
        BatchAction::ChangeOwner {
            target_user: rep_b.user_id.clone(),
        },
    )
    .unwrap();
    assert!(out.sync, "N≤200 同步执行");
    assert_eq!(out.processed, 200);
    assert_eq!(out.failed, 0);
    assert_eq!(out.results.len(), 200);
    let owned: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM account WHERE owner_id=?1",
            [rep_b.user_id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(owned, 200);
}

#[test]
fn test_r011_batch_201_background() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let rep_b = fx.rep_b.clone();
    let ids = many(&mut fx, 201);
    let out = store::run_batch(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &ids,
        BatchAction::ChangeOwner {
            target_user: rep_b.user_id.clone(),
        },
    )
    .unwrap();
    assert!(!out.sync, "N>200 转后台作业");
    let job_id = out.job_id.expect("应创建后台作业");
    let job = store::get_background_job(
        fx.db.conn(),
        &crm_core::Id::from_str_checked(&job_id).unwrap(),
    )
    .unwrap();
    assert_eq!(job["status"], "done");
    assert_eq!(job["processed"], 201);
    assert_eq!(job["failed"], 0);
}

#[test]
fn test_r011_batch_scope_rejected() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let rep_b = fx.rep_b.clone();
    let foreign = insert_account(&mut fx, &rep_b, "越权客户", AccountStatus::Active).unwrap();
    let own = insert_account(&mut fx, &rep, "本人客户", AccountStatus::Active).unwrap();
    let err = store::run_batch(
        &mut fx.db,
        &rep,
        &fx.now.clone(),
        &[own.id.clone(), foreign.id.clone()],
        BatchAction::SoftDelete,
    )
    .unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);
    let details = err.details.expect("应列出越权 id");
    let ids = details["forbidden_ids"].as_array().unwrap();
    assert!(ids.iter().any(|v| v.as_str() == Some(foreign.id.as_str())));
    let own_alive: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM account WHERE id=?1 AND deleted_at IS NULL",
            [own.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(own_alive, 1, "整批拒绝，不执行任何一条");
}

#[test]
fn test_r011_batch_soft_delete_skipped() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let referenced = insert_account(&mut fx, &admin, "被引用客户", AccountStatus::Active).unwrap();
    add_open_opportunity(&mut fx, &admin, &referenced.id, OppStage::S2).unwrap();
    let free = insert_account(&mut fx, &admin, "可删客户", AccountStatus::Active).unwrap();
    let out = store::run_batch(
        &mut fx.db,
        &admin,
        &fx.now.clone(),
        &[referenced.id.clone(), free.id.clone()],
        BatchAction::SoftDelete,
    )
    .unwrap();
    assert_eq!(out.failed, 1);
    assert!(out
        .results
        .iter()
        .any(|r| !r.ok && r.message.contains("引用")));
    let referenced_deleted: Option<String> = fx
        .db
        .conn()
        .query_row(
            "SELECT deleted_at FROM account WHERE id=?1",
            [referenced.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(referenced_deleted.is_none());
    let free_deleted: Option<String> = fx
        .db
        .conn()
        .query_row(
            "SELECT deleted_at FROM account WHERE id=?1",
            [free.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(free_deleted.is_some());
}
