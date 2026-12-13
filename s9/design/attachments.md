# S9.0B 附件二进制同步设计

> 单元：S9.0B；基线 tag `s9.0a`；纯设计，不改业务代码。
> 权威：`s9/STATE.md:19`、`s9/EXECUTION-CONTRACT.md:22-24`、`requirements/需求想法细节.txt:559-571,255,335`、`specs/施工手册.md:88,180-184`、`s9/design/identity.md:165-176`。
> 术语：附件=E15 内容元数据 + `attachment_ref` 实体引用；blob=内容；CEK=每 blob 数据密钥；KEK=服务端包裹密钥；方案 C=server 解密流式。

## 1. 范围与已确认决策

范围内：全部附件；元数据同步；blob 按需下载、断点续传；SHA-256；内容寻址去重；离线队列；单文件 200MB；GC/墓碑；方案 C；下载审计；备份一致性。范围外：0C 的 S3/SFTP/保留/演练执行；附件预览/OCR/杀毒。

已确认（不改裁定）：附件全部同步；按需下载、断点续传、离线排队；内部附件方案 C（server 解密流式、admin-only、admin 离线不可看，`STATE.md:19`）。

### 1.1 关键决策 D1–D10

| # | 决策 | 依据 / 影响 |
|---|---|---|
| D1 | 本部署=单租户；`tenant_id` 取服务端配置 `instance_id`（默认 `default`），客户端不可传 | 现库无 tenant 表；为未来隔离与「不跨租户去重」留列 |
| D2 | **保留 E15 `content_hash` 唯一**（需求 `需求想法细节.txt:568`）；E15 作内容元数据，新增 `attachment_ref` 承载实体/文件名引用；`blob` 表做内容去重 | 现实现把引用语义压进 E15，第二个实体/文件名丢失（`custom.rs:802-819`）；不改需求约束，用引用表解决 |
| D3 | 分块 4 MiB，200MB→50 块；单会话峰值 ≤8 MiB，8 并发约 64 MiB | 30 人/8G 平衡；弱网重传粒度可接受 |
| D4 | 分块 AEAD 即最终存储格式（header+chunks），不拼明文、不落明文临时文件 | 方案 C 的流式与内存有界基础 |
| D5 | 去重域 `(tenant_id, visibility)`；`visibility∈{normal,internal}`，两域不互认；E15 一行内容可对应多 ref | 防跨域复用 CEK/密文；引用表保留每个实体的文件名/可见性 |
| D6 | E15/ref 元数据 server 权威：complete 创建；客户端不 push；`GET /sync/attachments` 只下行 | 避免离线元数据指向不存在的 blob |
| D7 | 内部附件读/写授权为角色白名单，默认 `["admin"]`；rep/viewer 永不通过 | 契约要求 admin-only；需求 `需求想法细节.txt:222` 与 0A `identity.md:173` 写 admin/director/manager——**口径冲突，B2 前需确认**；默认按契约。A5 的 `/auth/me` 字段必须按同一白名单计算（现 `rules.rs:114-123` 为 admin/director/manager） |
| D8 | 下载审计复用 `action=export`（不重建只追加表 CHECK），ip/bytes 入 `field_changes` | `audit_log.action` 无 download（`0001_init.sql:459`） |
| D9 | GC 宽限 = `max(7d, 备份保留)`；`blob.epoch > last_backup_epoch` 不清理；epoch 为每 blob 单调序号 | 防 15min RPO 窗口内备份引用已消失 |
| D10 | 配额：单文件 200MB、单用户 20GB、租户 200GB（均可配） | 需求总量 200GB（`需求想法细节.txt:311,618`） |

## 2. 现状与差距

| # | 现状（已实现） | 差距（B2/B3 必须补） |
|---|---|---|
| 1 | E15 有 `content_hash/storage_key/storage_kind/is_internal/ref_count`（`0001_init.sql:364-386`） | 需求要求 `content_hash` 唯一，但现实现没有引用表：同 hash 第二次上传只加 `ref_count`、不建引用，第二个文件名/实体丢引用（`custom.rs:802-819`）；测试锁定该语义（`s7_extensions.rs:877-917`） |
| 2 | AES-256-GCM，随机 12B nonce，AAD=content_hash（`crypto.rs:315-362`） | 直接用主密钥，无 CEK/KEK/key_id；AAD 不绑 blob/分块/偏移；单一整块密文 |
| 3 | 上传 multipart 全量读入 `Vec`（`server/src/http.rs:1381-1387`），下载返回 `Vec`（`:1429-1439`） | 200MB 内存峰值；无流式 |
| 4 | 仅 `POST /blob`、`GET /blob/:id`（`http.rs:132-134`） | 无 init/分块/续传/complete/会话 TTL/取消；无 Range/206/416 |
| 5 | 下载仅按角色拦内部附件（`custom.rs:856-857`），列表仅按字段权限过滤（`:891`） | 不校验父实体 scope（owner/team），`scope=self/team` 用户可越权；无父实体存在性/模块 R 校验 |
| 6 | 上传/下载均无 E19 审计 | 无 actor/attachment/ip/bytes/denied 记录；无下载令牌 |
| 7 | `table_for` 不含 attachment，pull 直接跳过（`core/src/sync.rs:14-24,832-836`） | 附件元数据不跨端同步；桌面本地上传与 Web 不一致 |
| 8 | GC 物理删除 E15 行（`custom.rs:904-935`）；无删除端点 | 无 ref/blob 墓碑/宽限/备份 hold；硬删破坏只追加审计链 |
| 9 | 备份只有 DB `VACUUM INTO` 与表计数清单（`backup.rs:18-42,67-113`） | 无 blob manifest/epoch；恢复无法校验附件内容 |
| 10 | Web `FormData` 上传、`fetch` 成 Blob 下载（`web/src/api.ts:315-331`） | 不能续传/限速/离线队列；内部附件无 no-store 约束 |

## 3. 方案

### 3.1 数据模型（迁移 0005，B2 落地）

```sql
-- 0005_attachments_blob.sql（B2；新增表/列，保留 E15 content_hash 唯一）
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
CREATE TABLE blob_kek (id TEXT PRIMARY KEY, wrap_nonce BLOB NOT NULL,
  wrapped_by_master BLOB NOT NULL, state TEXT NOT NULL DEFAULT 'active'
    CHECK (state IN ('active','retiring','retired')), created_at TEXT NOT NULL, retired_at TEXT);
CREATE TABLE blob_meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
INSERT INTO blob_meta VALUES ('epoch',0),('last_backup_epoch',0),
  ('tenant_quota_bytes',214748364800),('user_quota_bytes',21474836480);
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
CREATE TABLE blob_chunk (upload_id TEXT NOT NULL, idx INTEGER NOT NULL, offset INTEGER NOT NULL,
  len INTEGER NOT NULL, sha256 TEXT NOT NULL, cipher_sha256 TEXT NOT NULL, received_at TEXT NOT NULL,
  PRIMARY KEY (upload_id, idx));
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
ALTER TABLE attachment ADD COLUMN tenant_id TEXT NOT NULL DEFAULT 'default'; -- B2
ALTER TABLE attachment ADD COLUMN blob_id TEXT REFERENCES blob(id);            -- B2
ALTER TABLE attachment ADD COLUMN upload_state TEXT NOT NULL DEFAULT 'complete'
  CHECK (upload_state IN ('pending','complete','rejected'));                   -- B2
CREATE INDEX ix_attachment_blob ON attachment(blob_id);                        -- 保留 ux_attachment_hash
```

客户端队列（B3，`0006_attachment_client.sql`；只在本机、不同步/不进导出，K1 只管业务表）：

```sql
CREATE TABLE attachment_transfer (
  id TEXT PRIMARY KEY, entity_type TEXT NOT NULL, entity_id TEXT NOT NULL,
  file_name TEXT NOT NULL, mime TEXT NOT NULL, is_internal INTEGER NOT NULL DEFAULT 0,
  content_hash TEXT NOT NULL, size_bytes INTEGER NOT NULL, local_path TEXT NOT NULL,
  upload_id TEXT, result_attachment_id TEXT,
  state TEXT NOT NULL DEFAULT 'pending'
    CHECK (state IN ('pending','uploading','paused','failed','done','rejected','blocked_online')),
  bytes_done INTEGER NOT NULL DEFAULT 0, attempts INTEGER NOT NULL DEFAULT 0,
  next_attempt_at TEXT, last_error TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
```

- E15=内容元数据（一行一 hash）；`attachment_ref`=实体引用（对外 `id` 即 ref id；迁移期首条 ref id 沿用 E15 id，旧链接兼容）。`attachment.entity_type/entity_id/file_name/is_internal/storage_key/blob_id` 自 B2 起为“首个引用”兼容镜像；授权只看 ref，不看镜像。
- `attachment.ref_count`=该内容全部 live ref 数；`blob.ref_count`=该 blob 的 live ref 数；`attachment.blob_id`=首个 ref 的 blob。两者同事务维护并测试断言。
- 同一内容 normal/internal 各建 blob（不同 CEK/`storage_key` 后缀），但共用一行 E15；两个 ref 分别指向各 blob。
- `blob_upload.blob_id` 语义（F8）：init 时 NULL；分块 header/AAD 用 `upload_id` 作预备 id；complete 成功时绑定（新 blob 的 `blob.id=upload_id`，dedup 绑既有 blob id）；失败/过期保持 NULL 并清理 part，不产生 blob 行。
- 旧 `encryption='aes-256-gcm-v0'` 行沿用主密钥/AAD 解密；新上传一律 v1，不做批量重加密（§6）。

### 3.2 blob 存储布局与分块格式

```text
<blob_root>/blob/<ab>/<cd>/<hash>            # normal：header + N 段密文（immutable）
<blob_root>/blob/<ab>/<cd>/<hash>.internal   # internal：独立 CEK/密文
<blob_root>/sessions/<upload_id>/<idx>.part  # 接收中的分块密文（CEK 加密，非明文）
<blob_root>/quarantine/<hash>.<ts>           # 损坏/密钥失败隔离，只读保留
```

v1 header（不加密，除 magic 外全字段参与 AAD）：`magic(8B "CRMBLOB1") | version u8 | visibility u8 | chunk_size u32 | chunk_count u32 | total_size u64 | blob_id(16B，ULID 128-bit；上传期=upload_id) | key_id(16B, CEK 标识) | nonce_prefix(8B) | content_hash(32B raw)`。
每段：`ciphertext || tag(16B)`；`nonce = nonce_prefix(8B) || chunk_idx u32 BE`；`AAD = header_core || blob_id || chunk_idx || chunk_offset u64`。nonce 在同一 CEK 下由块序号唯一；0 字节文件按 `chunk_count=1`、空明文块处理（仍带 GCM tag）。
`storage_key = blob/<ab>/<cd>/<hash>`（normal）或加 `.internal`（internal），K1 逻辑键；`ux_blob_storage` 仅约束 live 行，purge 后同 key 可新建。
`key_id` 标识 CEK（永久不变，轮换不重写 blob）；KEK 标识在 `blob.kek_id`，轮换只重包 CEK。AAD 绑定 `blob_id` 而非 `attachment_id`（去重一对多），防跨 blob/跨块拼接。
校验通过后只按序拼接 header+密文 part、`fsync` 后原子 rename；崩溃留下的孤儿由 GC 兜底。**server 不写明文临时文件**：单块明文 ≤4MiB、密文 ≤4MiB+16B、网络/响应缓冲 ≤8MiB，单下载峰值 ≤16MiB；如实现需临时文件，只能 memfd/加密临时并立即擦除（B2 选内存流式）。

### 3.3 API / 协议

| 方法/路径 | 语义 | 成功 | 主要错误（既有 ErrorCode） |
|---|---|---|---|
| `POST /blobs/init` | body `{content_hash,size_bytes,file_name,mime,entity_type,entity_id,is_internal}`；校验 scope/策略/配额，建会话并生成 CEK | 201 `{upload_id,chunk_size,chunk_count,expires_at,received:[]}` | 401/403/409/422 |
| `GET /blobs/uploads/:id` | 续传状态：已收分块、缺失分块、过期时间 | 200 | 401/403/404 |
| `PUT /blobs/uploads/:id/chunks/:idx` | 头 `X-Chunk-SHA256`（明文块 hash）、`Content-Range`；校验长度/偏移/块 hash 后加密写 part | 204 | 401/403/409/422 |
| `POST /blobs/uploads/:id/complete` | 校验全量 SHA-256/长度、upsert E15、插入 ref、加 blob 引用 | 201 `{attachment:{id:ref_id,content_id,...},blob,deduplicated}`；重放 200 | 401/403/409/422/500 |
| `DELETE /blobs/uploads/:id` | 取消会话并删 part | 204 | 401/404 |
| `GET /attachments?entity_type=&entity_id=` | 列表（ref join E15/blob，返回 ref id + content_hash/storage_key；内部/越 scope 过滤） | 200 | 401/403 |
| `DELETE /attachments/:id` | 墓碑 ref；最后一条则墓碑 E15；原子减 `blob.ref_count` | 204 | 401/403/404/409 |
| `POST /attachments/:id/download-token` | 60s 能力令牌（绑定 actor/ref/`permissions_epoch`） | 201 `{token,expires_at,url}` | 401/403/404 |
| `GET /blobs/download/:token` | 无 Bearer 的短时下载；支持单 Range | 200/206（`ETag=content_hash`、`Accept-Ranges:bytes`） | 401/403/404/409/422 |
| `GET /attachments/:id/content` | Bearer 下载（桌面/Web 均可） | 200/206 | 401/403/404/409/422 |
| `GET /sync/attachments?since=&epoch=` | 元数据只下行（ref join E15/blob）；按父实体 scope 与内部策略裁剪 | 200 `{changes,next_since,has_more,epoch}` | 401/403 |

- 旧 `POST /blob`、`GET /blob/:id` 保留到 B3，走**同一 ref 授权与审计**；B3 后返回 410。
- `init` 幂等键=`(actor, entity_type, entity_id, file_name, mime, size_bytes, visibility, content_hash)`：完全一致才复用活跃会话；仅 hash 相同但实体/文件名不同则新建会话（F4），不得把附件挂到旧实体。
- `complete` 重放：会话已 complete 时返回首次 ref；同内容同实体同文件名的并发 complete 由 `ux_attachment_ref` 收敛为一条 ref。
- 下载令牌为 `base64url(payload).HMAC-SHA256(server_blob_secret)`（secret 由主密钥 HKDF 派生），payload 含 `aid(ref),actor,epoch,exp,jti`；不落库、不进日志；`Cache-Control: no-store`、`Referrer-Policy: no-referrer`。**60s 内可重放**（能力令牌，非一次性），风险见 §8；每次使用写审计。
- 存在性防探测：`init` 不返回「该 hash 是否已存在」；仅完成全部块后以 `deduplicated` 告知，且只在同 `(tenant,visibility)` 内；跨域不查询、不区分错误码。
- Range：只接受单区间；从覆盖 `start` 的分块起解密、块内裁切，避免为 206 解密全文件；非法/越界按既有映射返回 422 `E_RANGE`。

**协议错误映射（B2 只用既有 `ErrorCode`，不新增顶层码）**：

| HTTP（既有 `http_status`） | `error` | `details.reason` | 触发 |
|---|---|---|---|
| 401 | `UNAUTHORIZED` | `E_TOKEN_EXPIRED/E_SESSION_REVOKED` | Bearer/下载令牌失效 |
| 403 | `DENIED` | `E_INTERNAL_ATTACHMENT/E_SCOPE/E_MODULE/E_RATE_LIMITED` | 内部附件非授权、scope 外、无模块 R、超频 |
| 404 | `NOT_FOUND` | `E_NO_ATTACHMENT/E_NO_SESSION` | 不存在或会话过期 |
| 409 | `CONFLICT` | `E_CHUNK_CONFLICT/E_SESSION_STATE/E_TOMBSTONED/E_BLOB_CORRUPT/E_QUOTA_EXCEEDED/E_DISK_FULL` | 同块不同 hash、状态非法、墓碑后 complete、损坏、配额/磁盘满 |
| 422 | `VALIDATION` | `E_HASH_MISMATCH/E_HASH_FORMAT/E_SIZE/E_ENTITY/E_CHUNK_INDEX/E_FILE_TOO_LARGE/E_RANGE` | 全量 hash 不符、hash 格式、size、父实体、块序号/Content-Range 畸形、>200MB、Range 越界 |
| 500 | `INTERNAL` | `E_KEY_UNAVAILABLE/E_AUDIT_UNAVAILABLE` | 密钥缺失、下载前审计失败（fail-closed） |

标准 HTTP 413/416/429/503/507 不在现有 `ErrorCode::http_status()`（`core/src/foundation.rs:355-390`），也不在 0A 错误契约（`identity.md:92-96`）；B2 **不自造新顶层码**，统一映射到上表 422/403/409/500 + `details.reason`。是否扩展 `http_status` 属 0A 契约变更，列入 §8「待裁定」。

### 3.4 时序与状态机

上传（在线）：① 客户端算 SHA-256 → `init`；② server 校验 200MB/配额/scope/内部策略 → 建会话、生成 CEK 并用 KEK 包裹；③ 客户端按 4MiB 并发 2 上传，断线后 `GET` 取缺失块续传；④ `complete` 逐块解密算全量 hash，并校验累计明文长度=`size_bytes`、块集合完整；⑤ 按 `(tenant,visibility,hash)` 找/建 blob；⑥ 按内容 hash upsert E15 内容行，插入 `attachment_ref`，原子加 `blob.ref_count`/`attachment.ref_count`；⑦ 同事务写 change_log 与 E19 `create` 审计；⑧ 客户端按需下载，blob 不进全量预取。

内部附件：① `is_internal=1` 仅在线可 init（离线入队标 `blocked_online`）；② CEK 只存在 server；③ admin 下载：校验 ref 策略/父 scope/epoch → 同步写审计 → 逐块解密流式 200；④ 非授权：列表/sync 过滤、下载 403、令牌不签发；⑤ admin 离线：本地只有元数据（`storage_kind=remote_blob`），无 CEK/无明文缓存，UI 显示「需联网」。

```text
blob:    pending → complete → deleting → purged
                     ↘ quarantined / corrupt（移入 quarantine，purged_at 置位，允许同 hash 重传）
upload:  pending → uploading → verifying → complete
                     ↘ hash_mismatch →(重传)→ uploading | aborted/expired
client:  pending → uploading → done
         pending/uploading → failed →(退避)→ uploading
         → paused | rejected(server) | blocked_online
ref:     live → deleted(墓碑) → 最后一条 ref 时 E15 墓碑 → 宽限 → blob purged（审计保留）
```

删除语义：`DELETE /attachments/:id` 墓碑一条 ref 并减 `blob.ref_count`，同事务写 change_log + E19 `delete`；其他 ref 不受影响。最后一条 live ref 删除时墓碑 E15；blob 仅在 `ref_count=0`、最后一条 ref `deleted_at` 满宽限期、`epoch<=last_backup_epoch` 后 purge。purge 不删 E15/ref 墓碑与审计。purge 后重传同内容会新建 live blob（partial unique 允许同 storage_key）+ 新 ref，旧墓碑保留。离线删除同样入队（operation=delete），联网后调用 `DELETE`，被拒标 `rejected(server)` 并保留本地元数据/缓存，不静默消失。ref 的 `content_hash/blob_id/is_internal` 创建后不可改；改名需审计且不改 blob。

## 4. 权限与安全

### 4.1 服务端最终裁决（与 0A 一致）

- 每个 blob 请求：`auth` → 加载 `permissions_epoch`/`identity_epoch` → 由 ref 解析父实体 `owner_id/team_id` → `scope_allows` + 模块 R → 内部策略（读 `ref.is_internal`，不看 E15 镜像）。客户端不得自报 actor/owner/scope，本地缓存不作授权依据（`identity.md:167-169`）。`tenant_id/visibility` 由 token 与服务端策略推导，客户端不可指定；不同域错误码不区分存在性。`/auth/me.permissions.fields.internal_attachment`（`identity.md:165`）只用于 UI 预判。
- 内部附件授权：`is_internal=1` 的读与写都按 D7 白名单；非授权统一 403 `E_INTERNAL_ATTACHMENT`；列表/sync 不返回；令牌不签发；非授权角色传 `is_internal=1` 直接 403，不静默降级。rep/viewer 无论在何 scope 均拒绝（`需求想法细节.txt:222`、`施工手册.md:98`）。
- 普通附件受父实体 scope：rep=self、manager=team_tree、director/admin=all、viewer 只读；列表端点先校验父实体可见性再过滤；跨 scope 返回 403。**`GET /sync/attachments` 同样按父实体 `scope_allows` 逐行裁剪**，不能只靠内部过滤（F5）。
- Web 与桌面都只走同一 server 规则；桌面本地缓存只存已裁剪的普通附件密文（profile 密钥），内部附件**永不落本地可解密缓存**。

### 4.2 下载审计（E19 只追加）

| 场景 | 记录 |
|---|---|
| 成功 | `action=export`、`entity_type=attachment`、`entity_id=ref_id`、actor/device、`result=success`、`field_changes={content_id,storage_key,content_hash,bytes,ip,token_jti,range}` |
| 拒绝 | 同上 `result=denied`，`reason=E_INTERNAL_ATTACHMENT/E_SCOPE/E_TOKEN_EXPIRED/E_RATE_LIMITED`，仍记 ip 与目标 id |
| 中断/错误 | 追加 `result=error`，`field_changes.bytes_sent`、原因 |

- **审计失败取舍**：授权通过后先同步写 `success` 再开始流式；写失败返回 500 `E_AUDIT_UNAVAILABLE` 且**不返回任何字节**（fail-closed）。传输中断补记异步重试 3 次，失败告警并保留缺口（已发送字节不可撤回）。拒绝请求先返回 403，再将 denied 审计放入重试队列，不让审计故障放大为拒绝服务。
- ip 取直连 peer；仅 `TRUST_PROXY=1` 时信任 `X-Forwarded-For` 首跳，防伪造。
- 审计表禁 UPDATE/DELETE（`0002_triggers.sql:17-27`），下载记录只追加。上传 complete 的 E19 `create`、E15/ref/blob/change_log 同事务；审计失败整单回滚。删除同理。

### 4.3 CEK / 方案 C / 密钥

- CEK：每 blob 32B 随机；`cek_wrap = AES-256-GCM(KEK, nonce, CEK, AAD="wrap|"+blob_id+"|"+tenant+"|"+visibility+"|"+content_hash)`；`cek_wrap/cek_nonce/kek_id` 只存 server DB。
- KEK：`blob_kek` 表随机 32B，用主密钥包裹（AAD=`kek|<id>`）。主密钥只从既有 key file/Secret Service 读取，不进日志/响应。
- 客户端（桌面/Web）**从不接收 CEK、wrapped CEK 或 KEK**；内部附件只能经 server 解密流式。故 admin 离线看不到内部附件的机制是「无密钥 + 无明文缓存 + 无本地 blob」，不是 UI 策略。
- KEK 轮换：新增 active KEK，后台按 `blob.id` 分页解包/重包 CEK 并更新 `blob.kek_id`（可断点续跑），完成后旧 KEK `retired`；**不重写 blob 文件**。新上传立即用新 KEK。
- 主密钥轮换：只重包 `blob_kek.wrapped_by_master`（0C 负责主密钥托管）。
- 丢失：KEK/主密钥缺失 → 解包失败，返回 500 `E_KEY_UNAVAILABLE`，将 blob 移入 quarantine、标 `quarantined`、告警、写 `result=error` 审计；若所有密钥副本均丢失则**不可恢复**，只能从 0C 灾备恢复。不做「猜测密钥/跳过认证」。quarantine 行置 `purged_at` 让同 hash 可重传；恢复由 admin 从隔离区/灾备回填，失败保留隔离。

### 4.4 离线边界与威胁

- 离线客户端只持元数据与普通附件缓存；内部附件行若同步到本地，`storage_kind=remote_blob` 且无本地 blob，下载必须联网。权限 epoch 变化后，下一次联网拉取重新裁剪并清掉不可见元数据；客户端记录 `attachment_sync_epoch`，与 `permissions_epoch` 不一致时以 `since=0` 全量重拉（只靠增量游标会永久漏掉后授权可见的行）。
- Web：内部下载响应 `no-store`，Service Worker 不缓存 `/blobs/*` 与 `/attachments/*/content`，登出清内存 Blob。
- 桌面内部附件：只经 memfd/管道流式交给查看器（路径仅 `/proc/self/fd/N`，无持久文件；崩溃即消失），不写 `$XDG_RUNTIME_DIR` 明文临时文件；查看器若坚持普通文件路径则拒绝内部预览，用户显式「另存为」属用户动作并审计（风险见 §8）。普通附件缓存用 profile 密钥加密，LRU 默认 2GB。
- 威胁边界：方案 C 防「丢失/离线设备」，**不防**同 uid 进程直接读 server key file；生产应让 server 以独立 OS 用户运行、blob 根 0700（§8）。

## 5. 失败 / 冲突 / 重试 / 幂等

- 幂等：`init` 按 §3.3 全元组复用会话；块 PUT 同 idx+同 hash → 204 no-op，同 idx+不同 hash → 409；`complete` 重放返回首次 ref；`Idempotency-Key` 覆盖 init/complete 24h。
- 重试：网络/5xx/403 `E_RATE_LIMITED` 指数退避 1s→60s（±20% jitter），最多 8 次；401 先 refresh 一次；403/404/409/422（除 `E_RATE_LIMITED`）不自动重试，转客户端 `rejected(server)` 并保留本地文件与原因为证。
- 并发/带宽：服务端每用户 2 上传 + 2 下载、全局 8；客户端令牌桶带宽默认 0（不限），可配 1–100Mbps；超频 403 `E_RATE_LIMITED`，不写半成品。
- 200MB 与超时：`init` 校验 `size_bytes≤209715200`；块请求 body 上限 4MiB+16B，超限 422 `E_CHUNK_INDEX/E_FILE_TOO_LARGE`；chunk 60s、空闲 120s、complete 10min；complete 后 `fsync` 文件与目录再返回。会话 TTL 24h（可配），过期后重新 init，不丢本地文件。
- 竞态：
  - 两个 `complete` 同 hash：单写事务 + `ux_blob_hash`；后到者读已有 blob/ref，只加引用，结果一条 blob、一条 ref（同实体同名）或两条 ref（不同实体）。
  - `complete` vs 墓碑：事务内校验 ref/父实体未删除、blob `state='complete'`；墓碑后 409 `E_TOMBSTONED`，不增加 refcount。
  - 删除 vs 在途上传：删除只对已存在 ref 生效；complete 重新校验策略与父实体可见性，失败中止并保留 part 到 TTL。
  - 下载 vs GC：GC 以 `ref_count=0` + 宽限 + `epoch<=last_backup_epoch` 为条件，事务内删文件与置 `purged`；已打开 fd 继续可读，客户端重试 404 后重拉元数据，不出现「元数据在、文件没了」静默态。
  - refcount 原子性：`UPDATE blob SET ref_count=ref_count+1 WHERE id=? AND state='complete'`，`changes=1` 才提交；减引用 `WHERE ref_count>0`，失败回滚。每日 scrub 以 `COUNT(attachment_ref WHERE blob_id=? AND deleted_at IS NULL)` 校正并审计差异。
- 分块鉴权与重放：会话绑定 `actor_id`，非本人 403；块 PUT 必须携带会话/块序号，AAD 绑定 hash/idx/offset；同 idx 同 hash 重放不写盘，同 idx 不同 hash 409；`X-Chunk-Replace: 1` 可替换坏块（仅会话内，替换后重校验）。
- GC 兜底：启动+每日扫描 `<blob_root>/blob/` 未登记孤儿 → 移入 quarantine，7d 后删除；过期 `blob_upload` 会话与 part 一并清理，均写审计。
- 损坏：全量 hash 不符 → 422、不建行；已存 blob 解密失败/截断 → 409 `E_BLOB_CORRUPT`、隔离、告警、审计；隔离时 `purged_at` 置位释放同 hash，客户端可重传；恢复入口 `POST /admin/blobs/:id/reverify`（admin）校验隔离文件 hash/密钥，通过则移回并置 `complete`，失败保持 `quarantined` 并审计；不自动删除。
- 磁盘/配额：租户配额按唯一 blob 字节，用户配额按其活跃引用去重后的 blob 字节；`init` 预留 size（从活跃 `blob_upload` 事务内求和），complete 落账/取消释放；`statvfs` 保留 1GiB；不足返回 409 `E_QUOTA_EXCEEDED/E_DISK_FULL` 并保留会话；80/90/95% 告警。
- epoch 分配：所有写事务内 `BEGIN IMMEDIATE`，`SELECT value FROM blob_meta WHERE key='epoch'` 后 `UPDATE ... value+1`，新 blob 取 `+1`；快照开始记 `E_snap`，manifest 的 `blob_epoch=E_snap`；备份成功后 `last_backup_epoch=max(last_backup_epoch,E_snap)`；快照后完成的 blob 得 `epoch>E_snap`，下轮复制，绝不漏备（F2）。

## 6. 迁移与回滚

1. 迁移 `0005_attachments_blob.sql`：先原样执行 §3.1 的 DDL（建 `blob/blob_kek/blob_meta/blob_upload/blob_chunk/attachment_ref`，E15 加 `tenant_id/blob_id/upload_state`；**保留 `ux_attachment_hash`**，只新增 `ix_attachment_blob`）。
2. 完整回填 SQL（v0 → E15.blob_id → blob.ref_count → attachment_ref；在 0001 全新库 + 含已删 E15 样本上跑通，见 `fix-schema-full.log`）：
   v0 blob id 用 `v0-<hash>` 便于纯 SQL 回填；生产迁移可用 ULID 生成器，后续关系不变。

```sql
-- 2a. 每 distinct content_hash 建一行 v0 blob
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

PRAGMA user_version = 5;
```

3. 回填 change_log：为既有 ref 生成 `entity='attachment'`、`entity_id=ref.id` 的 upsert，投影同 §3.3；分批可重跑。
4. 回滚：drop `attachment_ref/blob_chunk/blob_upload/blob_kek/blob_meta/blob` 及索引；E15 新增列留在表内（旧代码忽略），`ux_attachment_hash` 从未删除，无需重建；无重复 hash 限制。回滚失败必须写原因，不静默。
5. 兼容：B2 同时读 v0/v1；旧 `/blob` 保留到 B3；B3 后 410。升级顺序 server(B2) → desktop/Web(B3)。
6. 备份兼容：`BackupManifest` 加 `blob_epoch/blob_count/blob_bytes/blob_manifest_hash`（serde 默认值）；每次 DB 快照（15min slot，`scheduled_slot_tick`）生成 `crm-<slot>.db.blobs.json`（快照中 `purged_at IS NULL` 的全部 blob，含墓碑引用期；含 storage_key/content_hash/size/key_id/epoch）；只复制 `epoch > last_backup_epoch` 的不可变 blob；全部复制成功并发布 manifest 后，再原子更新 `last_backup_epoch`；失败下轮重复制（幂等）。恢复按 manifest 全量校验，缺失/损坏计数进报告，attachments 标「待恢复」，**不删除、不静默丢**。RPO：15min 内提交的 blob 元数据在快照；字节在 manifest 复制完成前可能滞后，ack 仅在 `fsync` 后返回，差距在 0C 报告量化。

## 7. 验收矩阵

> 全部「待实现」。命令：B2 `cargo test -p crm-server --test s9_attachments <test>`；B3 `cargo test -p crm-core --test s9_attachment_client <test>`；B4 `bash scripts/s9_dr_drill.sh`；设计期证据 `s9/evidence/0b/`。损坏类正例=完整性校验/恢复可用，反例=截断/hash 不符/密钥错。

| ID | 正/反 | 场景 | 预期（既有错误码） | 证据（命令+路径） | 状态 |
|---|---|---|---|---|---|
| ATT-01 | 正 | admin 上传 10MB 普通附件 | 201，E15+ref+blob 各 1，hash 一致 | `s9_attachments.rs::att_upload_ok` | 待实现 |
| ATT-02 | 反 | 上传 200MB+1B | 422 `E_FILE_TOO_LARGE`（标准 413 见 §8） | `::att_too_large` | 待实现 |
| ATT-03 | 反 | `content_hash` 非 64 hex / size 不符 | 422 `E_HASH_FORMAT/E_SIZE` | `::att_bad_init` | 待实现 |
| ATT-04 | 反 | 无/过期 Bearer 调 init | 401 `E_TOKEN_EXPIRED` | `::att_unauth` | 待实现 |
| ATT-05 | 反 | rep 对非本人客户 init 上传 | 403 `E_SCOPE`，不入队 | `::att_scope_denied` | 待实现 |
| ATT-06 | 正 | 分块上传 50 块，乱序到达 | 每块 204，complete 201 | `::att_chunks_out_of_order` | 待实现 |
| ATT-07 | 正 | 断线后 `GET upload` 续传 | 200 缺失块，补传后 201 | `::att_resume` | 待实现 |
| ATT-08 | 反 | 同 idx 重传不同内容 | 409 `E_CHUNK_CONFLICT`，原块不变 | `::att_chunk_conflict` | 待实现 |
| ATT-09 | 反 | 块序号越界 / Content-Range 不符 | 422 `E_CHUNK_INDEX`（无 400） | `::att_bad_chunk` | 待实现 |
| ATT-10 | 反 | 会话过期后 PUT/complete | 404/409 `E_NO_SESSION` | `::att_session_expired` | 待实现 |
| ATT-11 | 正 | 块与 complete 重放（同 Idempotency-Key） | 204 no-op；complete 200 同 ref | `::att_idempotent` | 待实现 |
| ATT-12 | 正 | 同内容第二次上传到另一实体/文件名 | 201 `deduplicated=true`：1 E15 + 2 ref、refcount=2 | `::att_dedup_new_ref` | 待实现 |
| ATT-13 | 正 | 两客户端并发 complete 同 hash/实体 | 1 blob、1 ref（同名）或 2 ref（不同名），计数正确 | `::att_concurrent_complete` | 待实现 |
| ATT-14 | 反 | complete 声明 hash 与实际字节不符 | 422 `E_HASH_MISMATCH`，无 blob/ref，可重传 | `::att_hash_mismatch` | 待实现 |
| ATT-15 | 反 | ref 已墓碑后 complete 同一实体 | 409 `E_TOMBSTONED`，refcount 不增 | `::att_complete_after_delete` | 待实现 |
| ATT-16 | 正 | admin 下载普通附件 | 200，字节/hash 一致，E19 success | `::att_download_ok` | 待实现 |
| ATT-17 | 正 | `Range: bytes=0-1023` | 206，`Content-Range`/`Content-Length` 正确 | `::att_range` | 待实现 |
| ATT-18 | 反 | `Range: bytes=999999999-` | 422 `E_RANGE`（标准 416 见 §8） | `::att_range_invalid` | 待实现 |
| ATT-19 | 反 | rep 下载 `is_internal=1` | 403 `E_INTERNAL_ATTACHMENT`，E19 denied（含 ip） | `::att_internal_rep` | 待实现 |
| ATT-20 | 正 | admin 下载内部附件（在线） | 200 流式，无明文临时文件，审计含 bytes | `::att_internal_admin` | 待实现 |
| ATT-21 | 反 | 下载不存在/已 purge 的 id | 404，不泄露存储键 | `::att_download_missing` | 待实现 |
| ATT-22 | 正 | rep 列表含 internal 行 | internal 不出现；普通行可见 | `::att_list_filter` | 待实现 |
| ATT-23 | 反 | 旧 `GET /blob/:id` 绕过新策略 | 403，与 `/attachments/:id/content` 同判 | `::att_legacy_gate` | 待实现 |
| ATT-24 | 反 | manager 下载 scope 外附件 | 403 `E_SCOPE` | `::att_scope_download` | 待实现 |
| ATT-25 | 正 | 非 admin 拉 `GET /sync/attachments` | 内部元数据过滤；普通行按父 scope 裁剪 | `::att_sync_filter` | 待实现 |
| ATT-26 | 正 | `DELETE` 后 7 天+无引用 | 204 墓碑；宽限后 blob `purged`，ref/审计仍在 | `::att_gc_tombstone` | 待实现 |
| ATT-27 | 反 | refcount>0 时到期 | 不 purge，文件仍在 | `::att_gc_refcount` | 待实现 |
| ATT-28 | 反 | 墓碑后仍有在途上传会话 | complete 409，不产生新 ref | `::att_inflight_after_tombstone` | 待实现 |
| ATT-29 | 正 | purge 同时有并发下载 | 下载继续成功或 404；元数据不留「文件丢失」态 | `::att_download_vs_purge` | 待实现 |
| ATT-30 | 反 | 用户/租户配额已满再上传 | 409 `E_QUOTA_EXCEEDED`（标准 507 见 §8），会话保留 | `::att_quota` | 待实现 |
| ATT-31 | 反 | 超频上传/下载 | 403 `E_RATE_LIMITED` + `Retry-After`（标准 429 见 §8） | `::att_rate_limit` | 待实现 |
| ATT-32 | 正 | 配额释放后重传 | 201，`storage_usage` 与 blob 总量一致 | `::att_quota_recover` | 待实现 |
| ATT-33 | 正 | 成功下载审计字段 | E19 含 actor/ref/content/ip/bytes/result | `::att_audit_success` | 待实现 |
| ATT-34 | 反 | 403 下载审计 | E19 `result=denied`，reason=策略码，含 ip | `::att_audit_denied` | 待实现 |
| ATT-35 | 反 | 审计写失败时下载 | 500 `E_AUDIT_UNAVAILABLE`，不返回字节 | `::att_audit_fail_closed` | 待实现 |
| ATT-36 | 正 | KEK 轮换后下载旧 blob | 200；`blob.kek_id` 更新，blob 字节未变 | `::att_kek_rotate` | 待实现 |
| ATT-37 | 反 | KEK/主密钥丢失 | 500 `E_KEY_UNAVAILABLE`，隔离+告警，不伪装成功 | `::att_key_lost` | 待实现 |
| ATT-38 | 正 | 备份恢复后全量校验 | PASS/清单 `blob_verified=N`，hash 全匹配 | `s9_dr_drill.sh` | 待实现 |
| ATT-39 | 反 | 恢复时 blob 截断/hash 不符 | 报告 degraded、隔离+告警+审计，E15/ref 保留 | `s9_dr_drill.sh --corrupt` | 待实现 |
| ATT-40 | 正 | 离线队列断网重试 | pending→uploading→failed→退避→done，字节不丢 | `s9_attachment_client.rs::att_client_retry` | 待实现 |
| ATT-41 | 反 | server 返回 403/422 | 客户端 `rejected(server)`，本地文件/原因保留 | `::att_client_rejected` | 待实现 |
| ATT-42 | 反 | 离线创建内部附件 | `blocked_online`，不入队，不生成可解密缓存 | `::att_internal_offline` | 待实现 |
| ATT-43 | 正 | scrub/恢复全量 hash 校验（下载按块 GCM，客户端复核） | 校验通过，`last_verified_at` 更新，无隔离 | `s9_attachments.rs::att_integrity_ok` | 待实现 |
| ATT-44 | 正 | rep 上传/下载本人 scope 内普通附件 | 201/200，审计 actor=rep，不越权 | `::att_rep_own` | 待实现 |
| ATT-45 | 反 | 同字节先 normal 后 internal | 1 E15、2 blob、2 ref（visibility 不互认去重） | `::att_visibility_no_dedup` | 待实现 |
| ATT-46 | 正 | 0005 v0 回填（三列 NULL） | sqlite 插入成功，v0 可下载 | `fix-schema.log` | 待实现 |
| ATT-47 | 正 | purge 后重传同 hash | 新 live blob + ref 成功，旧 purged 行保留 | `::att_purge_reupload` | 待实现 |
| ATT-48 | 正 | 快照后完成的新 blob | `epoch>E_snap`，下轮备份包含，GC 不清理 | `::att_epoch_window` | 待实现 |
| ATT-49 | 正 | 同 actor/hash、两实体并发 init | 两个会话，complete 各挂正确实体 | `::att_init_two_entities` | 待实现 |
| ATT-50 | 反 | rep 拉 scope 外普通附件元数据 | 不返回该行；epoch 变化可重拉 | `::att_sync_scope` | 待实现 |
| ATT-51 | 反 | 内部附件下载 kill -9 | 无明文残留（memfd/管道），重启无缓存 | `s9_attachment_client.rs::att_no_temp` | 待实现 |
| ATT-52 | 反 | 触发 >200MB/越界 Range/超频/审计失败/配额满 | 分别 422/422/403/500/409 + reason，无新顶层码 | `s9_attachments.rs::att_error_mapping` | 待实现 |
| ATT-53 | 正 | 0005 整段迁移（含已删 E15 样本） | v0→blob_id→ref 全通，已删 ref 不复活，`foreign_key_check` 空 | `s9/evidence/0b/fix-schema-full.log` | 待实现 |

证据列完整路径/命令：B2 `server/tests/s9_attachments.rs::<test>`（`cargo test -p crm-server --test s9_attachments <test>`）；B3 `core/tests/s9_attachment_client.rs::<test>`（`cargo test -p crm-core --test s9_attachment_client <test>`）；B4 `scripts/s9_dr_drill.sh`；ATT-46/53 `s9/evidence/0b/fix-schema-full.log`。表中 `::x` 即上述路径 + 测试名。

## 8. 风险、边界与不做项

- 不做：全量预取/完整镜像；跨租户去重；客户端解密内部附件；Windows/Android 客户端；HA/多活；对象存储直传（B4 只做服务端备份）；在线预览/OCR/杀毒；blob 增量 delta。
- **待裁定**：① D7 授权口径（admin-only vs admin/director/manager）；② D10 用户/租户配额默认值；③ 是否扩展 `ErrorCode::http_status()` 以原生产生 413/416/429/503/507——B2 暂按既有 422/403/409/500 + reason，扩展属 0A 契约变更；④ E15 `content_hash` 跨租户唯一（单租户成立，多租户需改为 `(tenant,hash)`）。
- 风险：① 单机 SQLite + 200GB 磁盘，30 并发 I/O/锁竞争（B1/B2 压测）；② 同 uid 可读 server key，方案 C 不防主机沦陷；③ 200MB 客户端续传复杂，B3 手测；④ blob RPO 复制窗口需 B4 实测；⑤ 旧 Web/桌面按 E15 id 下载，B2 改 ref id（迁移期首条 ref 沿用 E15 id）需回归；⑥ 下载令牌 60s 内可重放；⑦ 浏览器显式「另存为」脱离 no-store 保护，需二次确认并审计；⑧ memfd/`/proc/self/fd` 依赖 Linux 与查看器支持，未来 Web/Windows 查看器需另做内存流或加密临时文件方案（F7）。
- 边界：单文件严格 ≤200MB；总量 200GB 可配；GC 宽限默认 7d、备份保留更长时取更长；审计 action 复用 `export`，不新增枚举。

## 9. 分阶段实现建议

| 单元 | 入口 | 内容 | 验收 |
|---|---|---|---|
| B2a | 迁移 0005 + `core/src/blob*.rs` + `server/src/http.rs` | blob 表/ref 表/会话/分块/续传/SHA-256/流式下载/CEK 包裹/v0 兼容 | ATT-01~18、21、43、44、46、47、49 |
| B2b | B2a + `rules`/审计/blob GC + sync 端点 | 权限/内部策略/令牌/审计/GC/墓碑/元数据同步/配额/密钥轮换/epoch | ATT-19~20、22~37、45、48、50、52 |
| B3 | B2 完成 | 桌面/Web 按需下载、续传、离线队列、退避/限速、内部附件 memfd 屏蔽 | ATT-40~42、51 |
| B4 | 0C/B2 | blob manifest/epoch 备份、恢复校验、MinIO 演练、告警 | ATT-38/39、B4 演练报告 |

依赖与串行：B2 改 `core/src/store/`、`server/src/http.rs`、`migrations/`，须串行；B3 依赖 B2 API 冻结；B4 依赖 0C 密钥托管。B2 前确认 D7、D10 与 §8 待裁定；否则按默认实现并在 `STATE.md` 记录。
