-- CRM-Car 迁移 0005 · S9.B2 附件 blob / 引用表
--
-- 号段说明：文件名 0005 号段沿用 0B 预留；注册在 0006 之后（MIGRATIONS 第 6 项），
-- 本迁移末尾 PRAGMA user_version = 6。原因：既有库 user_version=5（0006 已作为第 5 项应用），
-- 若把 0005 插到 0006 之前会被 `version <= current` 跳过且 0006 会重跑；作为第 6 项是唯一安全升级路径。
--
-- 语义依据 s9/design/attachments.md §3.1（DDL 原样）与 §6（回填）：
--   E15 attachment 降为内容元数据（保留 ux_attachment_hash 不变），新增 blob 内容表、
--   attachment_ref 实体引用表（迁移期首条 ref id 沿用 E15 id），并回填 v0 blob。

-- 1) 内容 blob（内容寻址去重域 (tenant_id, visibility)）
CREATE TABLE blob (
  id TEXT PRIMARY KEY, tenant_id TEXT NOT NULL DEFAULT 'default',
  visibility TEXT NOT NULL CHECK (visibility IN ('normal','internal')),
  content_hash TEXT NOT NULL, size_bytes INTEGER NOT NULL
    CHECK (size_bytes >= 0 AND size_bytes <= 209715200),
  chunk_size INTEGER NOT NULL DEFAULT 4194304, chunk_count INTEGER NOT NULL,
  storage_key TEXT NOT NULL, storage_kind TEXT NOT NULL DEFAULT 'local_blob',
  encryption TEXT NOT NULL DEFAULT 'aes-256-gcm-chunked-v1'
    CHECK (encryption IN ('aes-256-gcm-v0','aes-256-gcm-chunked-v1')),
  key_id TEXT NOT NULL, cek_wrap BLOB, cek_nonce BLOB, kek_id TEXT,
  state TEXT NOT NULL DEFAULT 'pending'
    CHECK (state IN ('pending','complete','quarantined','deleting','purged','corrupt')),
  ref_count INTEGER NOT NULL DEFAULT 0, epoch INTEGER NOT NULL,
  created_at TEXT NOT NULL, completed_at TEXT, last_verified_at TEXT, purged_at TEXT,
  CHECK ((encryption='aes-256-gcm-v0' AND cek_wrap IS NULL AND cek_nonce IS NULL AND kek_id IS NULL)
      OR (encryption='aes-256-gcm-chunked-v1' AND cek_wrap IS NOT NULL
          AND cek_nonce IS NOT NULL AND kek_id IS NOT NULL))
);
CREATE UNIQUE INDEX ux_blob_hash ON blob(tenant_id, visibility, content_hash)
  WHERE purged_at IS NULL;
CREATE UNIQUE INDEX ux_blob_storage ON blob(storage_key) WHERE purged_at IS NULL;

-- 2) KEK 轮换表
CREATE TABLE blob_kek (id TEXT PRIMARY KEY, wrap_nonce BLOB NOT NULL,
  wrapped_by_master BLOB NOT NULL, state TEXT NOT NULL DEFAULT 'active'
    CHECK (state IN ('active','retiring','retired')), created_at TEXT NOT NULL, retired_at TEXT);

-- 3) blob 元数据（epoch / 备份水位 / 配额）
CREATE TABLE blob_meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
INSERT INTO blob_meta VALUES ('epoch',0),('last_backup_epoch',0),
  ('tenant_quota_bytes',214748364800),('user_quota_bytes',21474836480);

-- 4) 上传会话
CREATE TABLE blob_upload (
  id TEXT PRIMARY KEY, blob_id TEXT, tenant_id TEXT NOT NULL, actor_id TEXT NOT NULL,
  visibility TEXT NOT NULL CHECK (visibility IN ('normal','internal')),
  content_hash TEXT NOT NULL, size_bytes INTEGER NOT NULL
    CHECK (size_bytes BETWEEN 0 AND 209715200),
  chunk_size INTEGER NOT NULL, chunk_count INTEGER NOT NULL,
  received_chunks INTEGER NOT NULL DEFAULT 0, received_bytes INTEGER NOT NULL DEFAULT 0,
  key_id TEXT NOT NULL, cek_wrap BLOB NOT NULL, cek_nonce BLOB NOT NULL, kek_id TEXT NOT NULL,
  entity_type TEXT NOT NULL, entity_id TEXT NOT NULL, file_name TEXT NOT NULL, mime TEXT NOT NULL,
  is_internal INTEGER NOT NULL DEFAULT 0,
  state TEXT NOT NULL DEFAULT 'pending'
    CHECK (state IN ('pending','uploading','verifying','complete','hash_mismatch','aborted','expired')),
  expires_at TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
  completed_at TEXT, last_error TEXT
);
CREATE INDEX ix_blob_upload_resume ON blob_upload(actor_id, content_hash, state);
CREATE UNIQUE INDEX ux_blob_upload_active ON blob_upload(
  actor_id, entity_type, entity_id, file_name, mime, size_bytes, visibility, content_hash)
  WHERE state IN ('pending','uploading','verifying','hash_mismatch');

-- 5) 已收分块（每会话每序号一行）
CREATE TABLE blob_chunk (upload_id TEXT NOT NULL, idx INTEGER NOT NULL, offset INTEGER NOT NULL,
  len INTEGER NOT NULL, sha256 TEXT NOT NULL, cipher_sha256 TEXT NOT NULL, received_at TEXT NOT NULL,
  PRIMARY KEY (upload_id, idx));

-- 6) 附件实体引用（对外 id 即 ref id；授权只看本表）
CREATE TABLE attachment_ref (
  id TEXT PRIMARY KEY, attachment_id TEXT NOT NULL REFERENCES attachment(id),
  blob_id TEXT NOT NULL REFERENCES blob(id),
  entity_type TEXT NOT NULL CHECK (entity_type IN ('account','contact','opportunity','contract','activity')),
  entity_id TEXT NOT NULL, file_name TEXT NOT NULL, mime TEXT NOT NULL DEFAULT 'application/octet-stream',
  is_internal INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL, created_by TEXT NOT NULL, updated_at TEXT NOT NULL,
  updated_by TEXT NOT NULL, row_version INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL, deleted_at TEXT
);
CREATE UNIQUE INDEX ux_attachment_ref ON attachment_ref(attachment_id, entity_type, entity_id, file_name, blob_id)
  WHERE deleted_at IS NULL;
CREATE INDEX ix_attachment_ref_entity ON attachment_ref(entity_type, entity_id) WHERE deleted_at IS NULL;

-- 7) E15 增加 blob 关联列；保留 ux_attachment_hash（内容唯一）与 ix_attachment_entity
ALTER TABLE attachment ADD COLUMN tenant_id TEXT NOT NULL DEFAULT 'default'; -- B2
ALTER TABLE attachment ADD COLUMN blob_id TEXT REFERENCES blob(id);            -- B2
ALTER TABLE attachment ADD COLUMN upload_state TEXT NOT NULL DEFAULT 'complete'
  CHECK (upload_state IN ('pending','complete','rejected'));                   -- B2
CREATE INDEX ix_attachment_blob ON attachment(blob_id);

-- 8) 回填（design §6 第 2 步）
-- 2a. 每 distinct content_hash 建一行 v0 blob（沿用主密钥/AAD 的旧格式）
INSERT INTO blob (id,tenant_id,visibility,content_hash,size_bytes,chunk_size,chunk_count,
 storage_key,storage_kind,encryption,key_id,cek_wrap,cek_nonce,kek_id,state,ref_count,epoch,
 created_at,completed_at)
SELECT 'v0-' || lower(content_hash), 'default',
       CASE WHEN MAX(is_internal)=1 THEN 'internal' ELSE 'normal' END,
       lower(content_hash), MAX(size_bytes), 4194304, 1, MIN(storage_key), MIN(storage_kind),
       'aes-256-gcm-v0','legacy',NULL,NULL,NULL,'complete',0,0,MIN(created_at),MIN(created_at)
FROM attachment GROUP BY lower(content_hash);

-- 2b. E15 → blob_id（含已删行，必须非空）；再回填计数/epoch
UPDATE attachment SET blob_id = 'v0-' || lower(content_hash) WHERE blob_id IS NULL;
UPDATE attachment SET ref_count = CASE WHEN deleted_at IS NULL THEN 1 ELSE 0 END;
UPDATE blob SET ref_count = (SELECT COUNT(*) FROM attachment a
  WHERE a.blob_id=blob.id AND a.deleted_at IS NULL);
UPDATE blob SET epoch = rowid;
UPDATE blob_meta SET value=(SELECT COALESCE(MAX(epoch),0) FROM blob) WHERE key='epoch';

-- 2c. 每 E15 一条 ref；公共列/墓碑原样复制，已删 E15 生成 deleted ref，不复活
INSERT INTO attachment_ref (id,attachment_id,blob_id,entity_type,entity_id,file_name,mime,
 is_internal,created_at,created_by,updated_at,updated_by,row_version,origin_device_id,deleted_at)
SELECT id,id,blob_id,entity_type,entity_id,file_name,mime,is_internal,
       created_at,created_by,updated_at,updated_by,row_version,origin_device_id,deleted_at
FROM attachment WHERE blob_id IS NOT NULL;

PRAGMA user_version = 6;
