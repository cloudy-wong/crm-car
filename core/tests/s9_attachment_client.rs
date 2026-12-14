//! S9.B3 附件客户端验收（ATT-40/41/42/51 客户端行）。

use crm_core::attachment_client::{AttachmentClient, AttachmentClientConfig, DownloadState};
use crm_core::crypto::MasterKey;
use crm_core::files::{self, validate_storage_key};
use crm_core::foundation::{parse_iso, sha256_hex, AppError, FixedClock};
use crm_core::models::{Actor, NewAccount};
use crm_core::ports::{AttachmentTransport, BlobReply, DiskFiles, Files, MemoryTransport};
use crm_core::store::CreateAccountOutcome;
use crm_core::testkit::{fixture, test_key, Fixture};
use crm_core::{store, Id};
use std::path::Path;

fn insert_attachment(fx: &Fixture, plain: &[u8], internal: bool) -> (String, String, String) {
    let hash = sha256_hex(plain);
    let storage_key = files::blob_storage_key(&hash, internal);
    let id = Id::new();
    fx.db
        .conn()
        .execute(
            "INSERT INTO attachment (id, entity_type, entity_id, file_name, mime, size_bytes,
                content_hash, storage_key, storage_kind, is_internal, ref_count,
                created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
             VALUES (?1,'account',?2,'a.bin','application/octet-stream',?3,?4,?5,'remote_blob',?6,1,
                ?7,'system',?7,'system',1,'system')",
            rusqlite::params![
                id.as_str(),
                Id::new().as_str(),
                plain.len() as i64,
                hash,
                storage_key,
                internal as i64,
                fx.now
            ],
        )
        .expect("insert attachment");
    (id.as_str().to_string(), hash, storage_key)
}

fn fake_clock(fx: &Fixture) -> FixedClock {
    FixedClock::new(parse_iso(&fx.now).expect("fixed now"))
}

fn state(client: &AttachmentClient<'_>, id: &str) -> DownloadState {
    client.state(id).expect("state").expect("state exists")
}

fn dir_contains(dir: &Path, needle: &[u8]) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if dir_contains(&path, needle) {
                return true;
            }
        } else if let Ok(bytes) = std::fs::read(&path) {
            if bytes.windows(needle.len()).any(|w| w == needle) {
                return true;
            }
        }
    }
    false
}

fn good(body: &[u8]) -> BlobReply {
    BlobReply {
        status: 200,
        body: body.to_vec(),
        content_range_start: None,
        complete: true,
        retry_after: None,
    }
}

#[test]
fn s9_att3_download_resume_after_interrupt() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient {
        db: &fx.db,
        files: &files,
        key: &key,
        actor: &actor,
        clock: &clock,
        cfg: AttachmentClientConfig::default(),
    };
    let plain = b"0123456789abcdefghijklmnopqrstuv".to_vec(); // 32B
    let (id, hash, _) = insert_attachment(&fx, &plain, false);
    assert_eq!(client.enqueue(&id).unwrap().state, "pending");

    let transport = MemoryTransport::new();
    transport.push(Ok(BlobReply {
        status: 200,
        body: plain[..12].to_vec(),
        content_range_start: None,
        complete: false,
        retry_after: None,
    }));
    let report = client.process(&transport).unwrap();
    assert_eq!(report.processed, 1);
    let st = state(&client, &id);
    assert_eq!(st.state, "pending", "中断后保持 pending");
    assert_eq!(st.bytes_done, 12);

    transport.push(Ok(BlobReply {
        status: 206,
        body: plain[12..].to_vec(),
        content_range_start: Some(12),
        complete: true,
        retry_after: None,
    }));
    client.process(&transport).unwrap();
    let st = state(&client, &id);
    assert_eq!(st.state, "ready");
    assert_eq!(st.bytes_done, plain.len() as u64);
    let cached = client.read_cached(&id).unwrap();
    assert_eq!(cached, plain);
    assert_eq!(sha256_hex(&cached), hash);
    assert_eq!(
        transport.calls(),
        vec![(id.clone(), None), (id.clone(), Some(12))]
    );
}

#[test]
fn s9_att3_hash_mismatch_redownload() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
    let plain = b"S9-B3-hash-mismatch-payload-123456".to_vec();
    let (id, hash, storage_key) = insert_attachment(&fx, &plain, false);
    client.enqueue(&id).unwrap();

    let transport = MemoryTransport::new();
    let mut bad = plain.clone();
    bad[0] ^= 0xff;
    transport.push(Ok(good(&bad))); // 与 plain 同长度、不同内容
    client.process(&transport).unwrap();
    let st = state(&client, &id);
    assert_ne!(st.state, "ready");
    assert_eq!(st.last_error.as_deref(), Some("E_HASH_MISMATCH"));
    assert_eq!(st.hash_attempts, 1);
    assert!(!files.exists(&storage_key), "hash 不符绝不写最终 blob");

    transport.push(Ok(good(&plain)));
    client.process(&transport).unwrap();
    let st = state(&client, &id);
    assert_eq!(st.state, "ready");
    assert_eq!(client.read_cached(&id).unwrap(), plain);
    assert_eq!(sha256_hex(&client.read_cached(&id).unwrap()), hash);
    assert_eq!(transport.calls().len(), 2);
}

#[test]
fn s9_att3_offline_queue_then_resume() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
    let plain = b"offline-queue-resume".to_vec();
    let (id, _, _) = insert_attachment(&fx, &plain, false);
    client.enqueue(&id).unwrap();

    let transport = MemoryTransport::new();
    transport.set_online(false);
    let first = client.process(&transport).unwrap();
    let st = state(&client, &id);
    assert_eq!(st.state, "pending");
    assert_eq!(st.last_error.as_deref(), Some("E_OFFLINE"));
    assert_eq!(st.attempts, 1);
    assert!(st.next_retry_at.is_some());
    let retry_at = st.next_retry_at.clone().unwrap();
    assert_eq!(first.bytes_downloaded, 0);
    assert!(transport.calls().is_empty(), "离线不调用网络");

    // 推进时钟越过 next_retry_at，恢复在线并给出完整内容。
    let wait = parse_iso(&retry_at).unwrap() - parse_iso(&fx.now).unwrap();
    clock.advance_secs(wait.num_seconds().max(1));
    transport.set_online(true);
    transport.push(Ok(good(&plain)));
    client.process(&transport).unwrap();
    let st = state(&client, &id);
    assert_eq!(st.state, "ready");
    assert_eq!(st.last_error, None);
    assert_eq!(client.read_cached(&id).unwrap(), plain);
}

#[test]
fn s9_att3_internal_admin_offline_blocked() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
    let plain = b"INTERNAL-ONLY-SECRET-7f3a91".to_vec();
    let (id, _, storage_key) = insert_attachment(&fx, &plain, true);
    client.enqueue(&id).unwrap();

    let transport = MemoryTransport::new();
    transport.set_online(false);
    client.process(&transport).unwrap();
    let st = state(&client, &id);
    assert_eq!(st.state, "blocked_online");
    assert_eq!(st.last_error.as_deref(), Some("E_NEED_ONLINE"));

    let err = client.read_cached(&id).unwrap_err();
    assert!(err.message.contains("E_INTERNAL_ATTACHMENT"));
    assert!(!files.exists(&storage_key));
    assert!(
        !dir_contains(fx._dir.path(), &plain),
        "临时目录不得出现内部附件明文"
    );
}

#[test]
fn s9_att3_internal_non_admin_masked() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    for actor in [fx.rep.clone(), fx.viewer.clone()] {
        let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
        let plain = format!("internal-for-{}", actor.display_name).into_bytes();
        let (id, _, storage_key) = insert_attachment(&fx, &plain, true);
        let queued = client.enqueue(&id).unwrap();
        assert_eq!(queued.state, "blocked");
        assert_eq!(queued.last_error.as_deref(), Some("E_INTERNAL_ATTACHMENT"));

        let transport = MemoryTransport::new();
        client.process(&transport).unwrap();
        assert!(transport.calls().is_empty(), "非 admin 不访问内网内容");
        assert!(!files.exists(&storage_key));
        let err = client.read_internal_online(&id, &transport).unwrap_err();
        assert!(err.message.contains("E_INTERNAL_ATTACHMENT"));
        assert_eq!(state(&client, &id).state, "blocked");
    }
}

#[test]
fn s9_att3_no_block_local_crud() {
    let mut fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let id = {
        let actor = fx.admin.clone();
        let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
        let plain = b"pending-does-not-block-crud".to_vec();
        let (id, _, _) = insert_attachment(&fx, &plain, false);
        client.enqueue(&id).unwrap();
        let transport = MemoryTransport::new();
        transport.set_online(false);
        client.process(&transport).unwrap();
        assert_eq!(state(&client, &id).state, "pending");
        id
    };

    // 下载失败排队期间，本地 CRUD 仍必须成功。
    let created = store::create_account(
        &mut fx.db,
        &fx.admin.clone(),
        &fx.now,
        NewAccount {
            name: "下载排队期间新客户".into(),
            ..Default::default()
        },
    )
    .expect("本地 CRUD 不被附件下载阻塞");
    match created {
        CreateAccountOutcome::Created(account) => {
            assert_eq!(account.name, "下载排队期间新客户")
        }
        CreateAccountOutcome::Duplicates(_) => panic!("唯一名称不应触发去重"),
    }

    let actor = fx.admin.clone();
    let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
    assert_eq!(state(&client, &id).state, "pending");
}

#[test]
fn s9_att3_storage_key_no_abs_path() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
    let plain = b"storage-key-is-logical".to_vec();
    let (id, hash, _) = insert_attachment(&fx, &plain, false);
    client.enqueue(&id).unwrap();
    let transport = MemoryTransport::new();
    transport.push(Ok(good(&plain)));
    client.process(&transport).unwrap();
    assert_eq!(state(&client, &id).state, "ready");

    let storage_key: String = fx
        .db
        .conn()
        .query_row(
            "SELECT storage_key FROM attachment WHERE id=?1",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    let tempdir = fx._dir.path().to_string_lossy().to_string();
    assert!(validate_storage_key(&storage_key).is_ok());
    assert!(!storage_key.starts_with('/'));
    assert!(!storage_key.contains("/mnt/"));
    assert!(!storage_key.contains(&tempdir));

    let partial_key = files::partial_storage_key(&hash);
    assert!(validate_storage_key(&partial_key).is_ok());
    assert!(!partial_key.starts_with('/'));
    assert!(!files.exists(&partial_key), "完成后 partial 已清理");

    let mut stmt = fx
        .db
        .conn()
        .prepare("SELECT key, value FROM sync_state")
        .unwrap();
    let rows: Vec<(String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(!rows.is_empty());
    for (key, value) in rows {
        for text in [key, value] {
            assert!(!text.starts_with('/'), "sync_state 不得有绝对路径：{text}");
            assert!(!text.contains("/mnt/"), "sync_state 不得有 /mnt/：{text}");
            assert!(
                !text.contains(&tempdir),
                "sync_state 不得有 tempdir 绝对路径：{text}"
            );
        }
    }
}

#[test]
fn s9_att3_gc_keeps_referenced_blob() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
    let plain = b"gc-referenced-blob".to_vec();
    let (id, _, storage_key) = insert_attachment(&fx, &plain, false);
    client.enqueue(&id).unwrap();
    let transport = MemoryTransport::new();
    transport.push(Ok(good(&plain)));
    client.process(&transport).unwrap();
    assert!(files.exists(&storage_key));

    let report = client.gc(&fx.now).unwrap();
    assert_eq!(report.removed, 0);
    assert_eq!(report.kept, 1);
    assert!(files.exists(&storage_key), "live 引用时绝不删除 blob");

    fx.db
        .conn()
        .execute(
            "UPDATE attachment SET deleted_at=?2 WHERE id=?1",
            rusqlite::params![id, fx.now],
        )
        .unwrap();
    let report = client.gc(&fx.now).unwrap();
    assert_eq!(report.removed, 1);
    assert_eq!(report.kept, 0);
    assert!(!files.exists(&storage_key), "墓碑后无引用可回收");
    assert_eq!(state(&client, &id).state, "evicted");
    assert_eq!(client.cached_bytes().unwrap(), 0);
}

#[test]
fn s9_att3_server_403_permanent_no_retry() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
    let plain = b"denied-by-server".to_vec();
    let (id, _, _) = insert_attachment(&fx, &plain, false);
    client.enqueue(&id).unwrap();
    let transport = MemoryTransport::new();
    transport.push(Ok(BlobReply {
        status: 403,
        body: br#"{"error":"DENIED","details":{"reason":"E_INTERNAL_ATTACHMENT"}}"#.to_vec(),
        content_range_start: None,
        complete: true,
        retry_after: None,
    }));
    client.process(&transport).unwrap();
    let st = state(&client, &id);
    assert_eq!(st.state, "failed");
    assert_eq!(st.last_error.as_deref(), Some("E_INTERNAL_ATTACHMENT"));
    assert_eq!(st.next_retry_at, None);

    // 永久失败不再自动重试。
    client.process(&transport).unwrap();
    assert_eq!(transport.calls().len(), 1);
}

#[test]
fn s9_att3_read_cached_tamper_selfheal_failed() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
    let plain = b"tamper-me-please".to_vec();
    let (id, _, storage_key) = insert_attachment(&fx, &plain, false);
    client.enqueue(&id).unwrap();
    let transport = MemoryTransport::new();
    transport.push(Ok(good(&plain)));
    client.process(&transport).unwrap();
    assert!(files.exists(&storage_key));

    let mut tampered = files.read_blob(&storage_key).unwrap();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    files.put_blob_at(&storage_key, &tampered).unwrap();
    let err = client.read_cached(&id).unwrap_err();
    assert!(err.message.contains("E_BLOB_CORRUPT"));
    assert!(!files.exists(&storage_key), "损坏缓存被丢弃");
    let st = state(&client, &id);
    assert_eq!(st.state, "failed");
    assert_eq!(st.last_error.as_deref(), Some("E_BLOB_CORRUPT"));
}

#[test]
fn s9_att3_export_states_json_contains_state() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
    let (id, _, _) = insert_attachment(&fx, b"export-state".to_vec().as_slice(), false);
    client.enqueue(&id).unwrap();
    let json = client.export_states_json().unwrap();
    assert!(json.contains(&id));
    assert!(json.contains("\"state\":\"pending\""));
    client.set_prefetch(true).unwrap();
    assert!(client.prefetch_enabled().unwrap());
    client.set_prefetch(false).unwrap();
    assert!(!client.prefetch_enabled().unwrap());
}

#[test]
fn s9_att3_rate_limited_retries_with_backoff() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
    let plain = b"rate-limited-then-ok".to_vec();
    let (id, _, _) = insert_attachment(&fx, &plain, false);
    client.enqueue(&id).unwrap();

    let transport = MemoryTransport::new();
    transport.push(Ok(BlobReply {
        status: 403,
        body: br#"{"error":"DENIED","details":{"reason":"E_RATE_LIMITED"}}"#.to_vec(),
        content_range_start: None,
        complete: true,
        retry_after: Some(1),
    }));
    client.process(&transport).unwrap();
    let st = state(&client, &id);
    assert_eq!(st.state, "pending", "403 E_RATE_LIMITED 按暂时失败退避");
    assert_eq!(st.last_error.as_deref(), Some("E_RATE_LIMITED"));
    assert!(st.next_retry_at.is_some());

    // 退避期内不重发；推进时钟后恢复。
    clock.advance_secs(61);
    transport.push(Ok(good(&plain)));
    client.process(&transport).unwrap();
    assert_eq!(state(&client, &id).state, "ready");
    assert_eq!(client.read_cached(&id).unwrap(), plain);
    assert_eq!(transport.calls().len(), 2);
}

#[test]
fn s9_att3_downloading_state_recovers_after_crash() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
    let plain = b"crashed-while-downloading".to_vec();
    let (id, _, _) = insert_attachment(&fx, &plain, false);
    let mut st = client.enqueue(&id).unwrap();

    // 模拟下载中进程崩溃：持久化状态停留在 downloading。
    st.state = "downloading".into();
    fx.db
        .conn()
        .execute(
            "INSERT INTO sync_state (key, value, updated_at) VALUES (?1,?2,?3)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
            rusqlite::params![
                format!("att_state:{id}"),
                serde_json::to_string(&st).unwrap(),
                fx.now
            ],
        )
        .unwrap();

    let transport = MemoryTransport::new();
    transport.push(Ok(good(&plain)));
    client.process(&transport).unwrap();
    assert_eq!(
        state(&client, &id).state,
        "ready",
        "downloading 崩溃后可重试"
    );
    assert_eq!(client.read_cached(&id).unwrap(), plain);
}

#[test]
fn s9_att3_internal_online_memory_only() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient::new(&fx.db, &files, &key, &actor, &clock);
    let plain = b"internal-online-memory-only".to_vec();
    let (id, _, storage_key) = insert_attachment(&fx, &plain, true);

    let transport = MemoryTransport::new();
    transport.push(Ok(good(&plain)));
    let bytes = client.read_internal_online(&id, &transport).unwrap();
    assert_eq!(bytes, plain);
    assert!(!files.exists(&storage_key), "内部附件在线读也不落盘");
    assert!(client.state(&id).unwrap().is_none(), "不产生持久下载状态");

    // 非内部附件不得走该接口（F6）。
    let (normal_id, _, _) = insert_attachment(&fx, b"normal-not-internal", false);
    let err = client
        .read_internal_online(&normal_id, &transport)
        .unwrap_err();
    assert!(err.message.contains("E_INTERNAL_ATTACHMENT"));
}

#[test]
fn s9_att3_quota_exceeded_reported() {
    let fx = fixture();
    let dir = fx._dir.path().join("blobs");
    let files = DiskFiles::new(dir.as_path()).unwrap();
    let key = test_key();
    let clock = fake_clock(&fx);
    let actor = fx.admin.clone();
    let client = AttachmentClient {
        db: &fx.db,
        files: &files,
        key: &key,
        actor: &actor,
        clock: &clock,
        cfg: AttachmentClientConfig {
            cache_quota_bytes: 1,
            ..AttachmentClientConfig::default()
        },
    };
    let plain = b"quota-observable".to_vec();
    let (id, _, storage_key) = insert_attachment(&fx, &plain, false);
    client.enqueue(&id).unwrap();
    let transport = MemoryTransport::new();
    transport.push(Ok(good(&plain)));
    client.process(&transport).unwrap();

    let report = client.gc(&fx.now).unwrap();
    assert!(report.quota_exceeded, "引用中的 blob 超配额可观测");
    assert_eq!(report.removed, 0, "被引用 blob 绝不淘汰");
    assert_eq!(report.kept, 1);
    assert!(files.exists(&storage_key));
}

// 显式引用主密钥类型，避免测试夹具里的 `MasterKey` import 被误删。
#[allow(dead_code)]
fn _assert_key_type(key: &MasterKey) -> &MasterKey {
    key
}

#[allow(dead_code)]
fn _assert_actor(_actor: &Actor) {}

#[allow(dead_code)]
fn _assert_transport(_t: &dyn AttachmentTransport) {}

#[allow(dead_code)]
fn _assert_error(_e: AppError) {}
