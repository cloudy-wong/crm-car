# S9.0C 异地容灾 / 备份设计

> 单元：S9.0C；基线 tag `s8.4d`（`c4a69d9`）；纯设计，不改业务代码。
> 权威：`s9/STATE.md:20`、`s9/EXECUTION-CONTRACT.md:24`、`requirements/需求想法细节.txt:49,91,200,316,318,335,618`、`specs/施工手册.md:150`。
> 术语：DR=异地容灾；B=DR 密钥（age X25519）；M=SQLCipher 主密钥；archive=`.crmdr` 归档；sidecar=`crm-<slot>.db.blobs.json` 引用清单。

## 1. 范围与已确认决策

**目标（B 档）**：单实例单租户；异地只设**一个**目标站点；DB 加密快照 + 附件不可变字节异地存放；RPO 15min（DB 稳态）、RTO 2h（核心服务）；季度恢复演练。**不做** HA、自动切换、双活、多异地、客户端本地灾备、邮件告警。

**口径**：需求原文以每日全量+每小时增量达成 RPO ≤24h（增量开启后 ≤15min）、RTO ≤4h（`需求想法细节.txt:316`），S9 收紧为 15min/2h；原文 M12 将异地容灾列为不做（`:91`），以 S9 契约（`EXECUTION-CONTRACT.md:24`）为准，不改 `requirements/`。admin 拥有备份权限（`:49`、`:200`）；备份只存逻辑键+清单（`:335`）；附件总量 200GB（`:618`）。

| # | 已预置决策（照做；硬冲突见 §8） |
|---|---|
| D1 | 单实例单租户 B 档；异地仅一个目标；无 HA/切换/双活 |
| D2 | age X25519 接收者模型：服务器只持 recipient（公钥），identity 离线；B 与 M 独立、互不派生；M 以 recipient 加密为 `master-key.escrow` 入档；identity 丢失可用恢复码重建，identity 与恢复码同时丢失才不可恢复；支持多 recipient 轮换 |
| D3 | 复用 `VACUUM INTO`+`BackupManifest`+`verify_backup`；新增 `.crmdr` 外层归档；不重写备份内核、不落明文临时文件 |
| D4 | `DrBackend`：`put_if_absent/get/head/list/delete`；S3 兼容（MinIO）+ SFTP；主选/回退见 §3.3，B4 必须验证编译 |
| D5 | 15min slot + 每日 02:00（Asia/Shanghai）全量；slot 用 UTC 命名、daily 用业务日 D；双 systemd timer；flock；同 slot 幂等；只补当前 slot |
| D6 | GFS：15min×96、hourly×168、daily×30、monthly×12；blob 仅在“所有保留归档引用并集”之外且超 7d 宽限后删；清单/索引缺失一律不删；失败不删旧 |
| D7 | 干净主机+同版本二进制+离线 identity+归档；8 段 RTO 计时；核心先恢复、附件按需 |
| D8 | `data/dr-status.json` 原子写 + `GET /admin/dr/status` + journald + `OnFailure`；阈值 30/60min、连续 3 次、校验失败、空间 <20% |
| D9 | 沿用既有 `ErrorCode`，不新增顶层码、不出现 400；HTTP 401/403/404/409/422/500；`details.reason=E_DR_*`；CLI 0/2/3/4 |
| D10 | B4 默认不建表/迁移；状态/墓碑放文件；自动运行只写 journald/status/tombstone，不刷 E19 |
| D11 | 仅 admin 触发/查看；server OS 用户运行；公钥 0644、凭据 0600；SFTP known_hosts、S3 TLS；不写密钥到日志/证据 |
| D12 | 快照记 `E_snap`；manifest 带 `blob_epoch=E_snap` 与全部 live blob；**DB 归档先发布并标 `blob_pending`，blob 独立复制**；全部 blob 成功后才推进 `last_backup_epoch`；每归档落盘/上传 sidecar（`attachments.md:302`）；ATT-38/39（`attachments.md:347-348`） |
| D13 | 非目标：HA/双活、客户端本地灾备、附件全量预取、邮件、Postgres 默认迁移、改 requirements/specs |

## 2. 现状与差距

| 能力 | 现状（文件:行） | 差距 |
|---|---|---|
| 快照内核 | `backup.rs:86-102` `VACUUM INTO`+源/副本清单比对；`:105-114` 只读校验；`:118-151` 恢复演练 | 无外层归档、无 age、无 blob 清单、无版本/实例字段 |
| 清单 | `backup.rs:19-30` 仅 schema/表行数/change_log seq/audit seq | 缺 `blob_epoch/blob_count/blob_bytes/blob_manifest_hash`（`attachments.md:302`） |
| 调度/保留 | `backup.rs:184-248` daily+slot、UTC 命名、同 slot 幂等、`:250-274` 按目录份数 prune | 无 flock、无远端、无 GFS 分层、无“失败不删旧”/“清单缺失不删”保证 |
| 增量 | `backup.rs:710+` WAL 页级链（S8.4-D） | B4a/B4b 不上传 WAL 链（RPO=15min 用全量 50MB 已足够），B4c 可选；保留作本地回退 |
| CLI | `crm-backup.rs:26-172` 7 个子命令；`:20-23` 任何错误退出 2 | 无 `crm-dr`、无 0/2/3/4 区分、无 `--now`/`--json` |
| 密钥 | `crypto.rs:11-39` M 生成/hex/pragma；`:256-313` 恢复码封装 M | 无 age/X25519、无 recipient/identity/指纹/轮换；恢复码包的是 M，不是 B |
| systemd | `scripts/systemd/crm-backup.{service,timer}` 已有 15min 页级增量 | 无 DR slot/daily timer、无 `OnFailure`、无 path 触发 |
| 服务端 | `http.rs:69-141` 业务路由；`:1505-1510` admin 门禁样板；`:1345-1442` blob 全量内存 | 无 `/admin/dr/*`；无 sidecar/prune 引用集 |
| DB | `0001_init.sql:454-471` audit、`:534-548` change_log、`:577-602` device/session | `blob_meta`/`blob` 依赖 B2 的 0005（`attachments.md:45-116`），B4 前不存在 |
| 依赖 | `server/Cargo.toml` 无 age/object_store/ssh2 | B4 新增三个外部依赖，需编译门禁 |
| 规范 | `施工手册.md:150` 要求 VACUUM INTO+恢复后校验 | 已满足；DR 沿用该口径 |

缺口：①无独立于 M 的 DR 密钥；②无远端幂等后端；③无归档格式/密钥托管；④无 GFS 与可执行引用集；⑤无恢复计时/降级路径；⑥无状态/告警/错误契约。

## 3. 方案

### 3.1 总体流程（15min slot）

```text
timer(15min) → crm-dr backup --kind slot [--now RFC3339]
 1 flock(data/dr.lock, LOCK_EX|LOCK_NB) 失败→退出 3
 2 算 slot/archive_id；远端归档已存在→校验/补传 sidecar 后 skipped（本地 sidecar 仍在才补；否则 warn；不覆盖；sha 仅诊断）
 3 scheduled_slot_tick(db, staging_root, now, daily_keep=1, slots_keep=4, 15) → 本地快照
 4 打开快照：E_snap/last_backup_epoch、live blobs → sidecar crm-<kind>-<slot>.db.blobs.json（原子）
 5 manifest 扩展 blob 字段；master-key.escrow = age(M, recipients)
 6 tar(manifest, db.enc, sidecar, escrow) → age(recipients) → .crmdr
 7 put sidecar 小对象 archive/<YYYY>/<MM>/<DD>/crm-<kind>-<slot>.db.blobs.json
 8 put .crmdr（DB 归档先发布；status blob_pending=true、blob_backlog_bytes）
 9 blob 独立复制：epoch>last_backup_epoch，content-addressed put_if_absent（可跨轮继续）
 10 全部 blob 成功：经 store 事务写 blob_meta.last_backup_epoch=E_snap；prune（跳过 pending 归档）；清理 staging（slot 4/daily 1；失败不清理）
 11 status 原子写 + journald 一行；释放锁
```

发布顺序：sidecar→DB 归档→blob。DB 归档不被附件字节阻塞（RPO_db 见 §3.10）；归档先标 `blob_pending`，恢复走降级路径（§3.8）；`last_backup_epoch` 只在全部 blob 成功后推进，崩溃/失败下轮幂等重传（D12）。manifest/blobs.json 在 tar/内存生成；sidecar **另落盘 0640 并上传独立对象**；只含 hash/size/storage_key/key_id/epoch/visibility，不含业务明文/密钥/CEK。

### 3.2 `DrBackend` 抽象

```rust
pub trait DrBackend: Send + Sync {
    fn put_if_absent(&self, key: &str, body: &mut dyn Read, len: u64, sha256: &str)
        -> Result<PutOutcome>;            // Created | ExistsSame | Conflict
    fn get(&self, key: &str, out: &mut dyn Write) -> Result<ObjectMeta>;
    fn head(&self, key: &str) -> Result<Option<ObjectMeta>>;
    fn list(&self, prefix: &str) -> Result<Vec<ObjectMeta>>;
    fn delete(&self, key: &str) -> Result<()>;   // 仅 prune，调用方先写 tombstone
}
```

`ObjectMeta{key,bytes,sha256,modified}`；布局 `<instance_id>/{archive,blobs}/...`（sidecar 与 `.crmdr` 同目录），`<instance_id>` 取服务端配置，客户端不可传（同 `attachments.md:17`）。幂等：同 key 同 sha→`ExistsSame`；同 key 不同 sha→`Conflict`（`E_DR_IMMUTABLE`），绝不覆盖；delete 不存在返回成功。archive/blob 不可变；唯一可删的是过期归档、过期孤儿 sidecar 与无引用 blob。

### 3.3 后端选择（主选 + 回退 + B4 编译门禁）

新增依赖（default-on 加入 server）：`age 0.10`（X25519/流式）、`object_store 0.11`、`ssh2 0.9`；回退项见下表。

| 后端 | 主选 | 关键实现 | 回退 | B4 必须验证 |
|---|---|---|---|---|
| S3 兼容 | `object_store = "0.11"`，features `aws`+`rustls` | `put_opts(PutMode::Create)`；412→head 比 sha；流式 multipart；`with_allow_http(false)`、`ClientOptions::with_ca_certificate(dr-ca.pem)` | `aws-sdk-s3 = "1"`，`If-None-Match: *` | `cargo check -p crm-server --bins` + `cargo test -p crm-server --test s9_dr` |
| SFTP | `ssh2 = "0.9"`（libssh2/OpenSSL 系统依赖；Arch `libssh2 openssl pkg-config`） | 先 `stat` 目标：存在比 sidecar sha→`ExistsSame/Conflict`；不存在用唯一临时名+`rename`，**rename 后 stat+回读 sha**；`rename(2)` 可能覆盖，靠先 stat+比 sha、rename 后回读、单写者锁降低竞态；竞态窗口内仍有写入风险（DR-07b） | `russh = "0.45"`+`russh-sftp = "2"`（纯 Rust，无系统库） | 同上；无 libssh2 时先试 `libssh2-sys` 内置源码，失败即切 russh（B4a 第 1 天定案） |

两实现同一组契约测试（DR-03/04/06/07/07b/41/42）；S3 把 `sha256` 放 `x-amz-meta-sha256`，SFTP 用 `<key>.sha256` 旁车（先写旁车再 rename 正文，缺失则回读计算）。配置 `backend="s3"|"sftp"`，凭据只从 `LoadCredential`/`dr.env` 读；若 B4 首日两者均编译失败，停止并回报，不引入第三种后端。

### 3.4 MinIO 自建部署（单节点 B 档）

- 主机：与 CRM server **不同故障域**（不同机/房间/电源/网络）；同机部署不算异地。
- 安装：官方 `minio` 二进制 + systemd，`MINIO_ROOT_USER/PASSWORD` 放 `/etc/default/minio`（0600）；数据 `/srv/minio/data`；`--address 127.0.0.1:9000 --console-address 127.0.0.1:9001`，仅经 VPN/反代暴露。
- TLS：`/etc/minio/certs/public.crt|private.key`；CRM 侧 `dr-ca.pem`（0644）固定 CA，禁 `allow_http`；证书到期前 30d 告警。
- 桶：`crm-dr` 开 versioning + `NoncurrentVersionExpiration=7d`（否则删除不回收容量）；**不启用 object-lock**（避免与 GFS 删除冲突，防删除由凭据分离保证）。
- IAM：`dr-put` 仅 `s3:PutObject/GetObject/AbortMultipartUpload/ListMultipartUploadParts` on `arn:aws:s3:::crm-dr/<instance>/*`，以及 `s3:ListBucket/ListBucketMultipartUploads` on `arn:aws:s3:::crm-dr` + 条件 `s3:prefix=<instance>/*`；`dr-delete` 继承读/列权限 + 额外 `s3:DeleteObject` 仅对象 ARN，单独交付 prune 服务；匿名全拒。
- 容量：≥256GB 可用；推荐 2×512GB ZFS mirror（512GB 可用）或 4×256GB erasure 2+2；磁盘 <20% 告警并停传。
- 运维：`mc admin info` + node_exporter 采容量/在线；`crm-dr capacity` 读 MinIO admin/quota；SFTP 用 `df`；MinIO 自身配置/证书纳入管理员离线备份（非本方案自动项）。

### 3.5 `.crmdr` 归档格式与 sidecar

```text
magic "CRMDR1\0\0"(8B) | ver u8=1 | flags u8 | header_len u32 BE | header JSON
header = {archive_id, instance_id, slot, kind, created_at, schema_version, app_version,
          dr_key_fps[], master_key_fp, db_sha256, db_bytes, blob_manifest_sha256,
          blob_epoch, blob_count, blob_bytes}
payload = age(recipients) over tar: manifest.json | db.enc | blobs.json | master-key.escrow
```

- header 明文仅路由/指纹/完整性，无密钥；`manifest.json` 复写同名字段，内外不一致→`E_DR_HEADER_MISMATCH`；`header_len≤64KiB`；tar 只接受固定 entry 名（防穿越）。
- **sidecar（0B `attachments.md:302`）**：每归档落盘 `crm-<kind>-<slot>.db.blobs.json`（原子写，0640），字段仅 `content_hash/size/storage_key/key_id/epoch/visibility`，无 CEK/密钥/业务明文；同内容副本进 tar；并上传独立小对象 `<instance>/archive/<YYYY>/<MM>/<DD>/crm-<kind>-<slot>.db.blobs.json`（与 `.crmdr` 同目录前缀，可被 prune 读取）。
- sidecar 的 `slot` 含 kind（如 `daily-20261214`），即 0B 的 `crm-<slot>.db.blobs.json`；本地/远端同名规则，便于 prune 与归档配对。
- `db.enc`=SQLCipher 密文；`blobs.json` 从**快照副本**查询，按 `content_hash` 排序保证 sha 稳定；`master-key.escrow`=age(M hex)；恢复顺序读 tar 取 entry 再开库。
- 加密全部在 `crm-dr` 进程内完成（客户端加密语义），后端只见密文；对象键 `<instance>/archive/<YYYY>/<MM>/<DD>/crm-<kind>-<slot>.crmdr`、`<instance>/blobs/<ab>/<cd>/<hash>`；`kind=daily` 的 slot 用业务日 `YYYYMMDD`、monthly 用 `YYYYMM`，同 key 重跑幂等。

### 3.6 调度与保留（GFS + 引用集）

| 触发 | unit | 命令 | 说明 |
|---|---|---|---|
| 每 15min | `crm-dr-slot.timer` | `crm-dr backup --kind slot` | `OnCalendar=*:0/15`，`Persistent=true`，`RandomizedDelaySec=60`（显式，不用旧 timer 的 300s） |
| 每日 02:00 CST | `crm-dr-daily.timer` | `crm-dr backup --kind daily` | `OnCalendar=*-*-* 02:00:00 Asia/Shanghai`；`D=now 的 Asia/Shanghai 日期`，目标 `daily/crm-<D>.db`（不得落 D-1）；daily **绕过** `scheduled_slot_tick` 的 UTC daily 分支，直接 `backup_to`；存在则 `verify_backup`+skipped，缺失才创建；同日补跑/手工/跨日同规则；成功后本地 daily prune 到 1 |
| 每日 02:30 CST | `crm-dr-prune.timer` | `crm-dr prune` | 仅当日 daily 成功后执行；用 `dr-delete` 凭据 |
| admin 触发 | `crm-dr.path` | 监听 `data/dr-run.request` | `POST /admin/dr/run` 落请求文件，不直接起进程 |

- **GFS**：最近 96 slot（24h）；每小时首个 slot 168h；daily 30d；每月 1 日 02:00 的 daily 保留 12 个月（不另设 timer）。单对象可命中多层，不重复存。
- **prune 引用集**：读取**所有保留归档**的同目录远端 sidecar `crm-<kind>-<slot>.db.blobs.json`，求 blob hash 并集；hash 不在并集且超 7d 宽限才删。仅匹配已有归档的 sidecar 计入；孤儿 sidecar 7d 后 tombstone 删除；任一 sidecar 缺失/损坏/版本不识别 → **一律不删**，status=`warn`，下轮重试；本地 `dr-index.json` 只作加速，丢失可用 `list()`+sidecar 重建引用集。
- **删除顺序**：先 append-only 墓碑 `data/dr-tombstones.jsonl`（fsync，含 key/hash/时间/原因/actor）+ journald，再 delete 归档及其 sidecar；失败保留对象并下轮重试；旧归档删除前不删 blob。
- **不可变/宽限**：key 不可覆盖；tier 到期后再等 7d；MinIO versioning 为第二道保险；object-lock 不启用。
- **校验分级**：每轮密文层校验（header/age magic/长度/head）；每日抽样；**明文层**（解密+`verify_backup` 清单比对）只在管理员带 identity 的季度演练/`crm-dr verify --identity` 执行——D2 的代价。
- 错过 slot：只做当前 slot，不补历史；`Persistent=true` 只补当日一次；时钟回退（slot<上次）→`clock_rollback` 跳过，要求 NTP。

### 3.7 容量估算（DB 50MB、附件 200GB）

| 项 | 估算 | 说明 |
|---|---|---|
| slot 层 24h | 96×50MB=4.8GB | 全量快照；SQLCipher 不可压缩 |
| hourly 2–7d | 144×50MB=7.2GB | 第 2–7 天每小时首个 slot（6×24） |
| daily 30d | 30×50MB=1.5GB | 含第 1–7 天 daily（与 hourly 独立，均保留） |
| monthly 12 月 | 11×50MB=0.55GB | 每月 1 日 daily |
| DB 合计 | ≈14.05GB | 单副本；不含 staging（4 slot+1 daily≈250MB） |
| blob 存量 | 200GB | 内容寻址，只传一次 |
| blob 已删但被归档引用 | 2GB/月×12=24GB（假设每月删 2GB） | monthly 档仍引用，满 12 个月+7d 才可删 |
| 远端合计 | ≈238.4GB | 14.05+224+清单/索引≈0.35；MinIO 可用 ≥256GB，建议 512GB |
| 备份上行 | 均值 0.44+0.19≈0.63Mbps；峰值 50MB/60s≈6.7Mbps | 建议 ≥20Mbps（25Mbps 留余量）；首次 200GB 播种 @20Mbps≈22.2h |

### 3.8 恢复流程（干净主机，8 段计时）

| 段 | 动作 | 预算 | 公式/条件 |
|---|---|---|---|
| S1 | 事件确认、恢复授权、双人复核、确认 slot | 5min | identity 持有者+数据 owner |
| S2 | 干净主机/OS/同版本二进制/配置 | 20min | 镜像或安装包 |
| S3 | 定位并下载最新完整归档+sidecar | 2min | 50MB×8/BW；20Mbps≈20s+开销 |
| S4 | 完整性校验（header/age magic/长度/sha） | 1min | 50MB 本地 sha |
| S5 | age 解密、`master-key.escrow` 还原 M | 1min | identity 离线输入 |
| S6 | DB 拷入 `data/crm.db`（0600）+ `verify_backup` 清单比对 | 5min | 行数/audit/change_log seq |
| S7 | 启动 server、确认 schema/user_version、挂 blob 根 | 5min | 同版本 |
| S8 | 冒烟：登录、列表、审计序号、清单（DB/元数据） | 5min | **不要求附件 hash 在 2h 内可读**；任一 DB/元数据失败即回退 |
| 合计 | 核心服务 | **≤44min**（目标 120min，留 76min 缓冲） | 人工延迟预算见 §8 |

**RTO 并发口径（只此一套）**：blob 全量下载与 44min 核心恢复/smoke **并行**；`T_blob=200GB×8/BW+10min`，`RTO=max(44,T_blob)≤120min` → **BW≥242.42Mbps**。360Mbps→200GB 传输 74.07min+10min=84.07min（总 RTO 84.07min）；含校验：100Mbps≈4.6h、300Mbps≈1.65h、500Mbps≈63min、1Gbps≈37min。串行不采用（若串行需 ≥404.04Mbps）；首次 200GB 播种 @20Mbps≈22.2h，单独记为 `seeding` 窗口，DB 核心 RTO 不受影响。**备份上行 20/25Mbps 与恢复下载 242.42Mbps 是两条独立链路，分别验收。**

降级路径：S6 后即启动（核心先恢复），附件按需；恢复清单以 **sidecar 引用集**为基准逐 hash 核对；把 `blob_meta.last_backup_epoch` 提升到归档 `blob_epoch` 再允许 GC（D12/DR-30）；缺失 blob 写入 `data/dr-restore-report.json`，命中未恢复 blob 返回 404+`E_BLOB_PENDING`（0B 的 404 口径，客户端重试），`crm-dr blob-fetch --missing` 后台补传并复核 hash；不因缺附件拒绝启动。归档无签名，恢复由双人复核 key_fps/slot/清单，防 server 用 recipient 投毒未来归档。

### 3.9 状态、端点与 CLI

`data/dr-status.json`（tmp+fsync+rename，0640）：`{schema:1, instance_id, updated_at, last_run_at, last_ok_at, last_full_ok_at, rpo_state∈{ok,at_risk,breach}, slot, kind, backend, bytes, duration_ms, dr_key_fps[], master_key_fp（M 的 SHA-256 前 16 hex）, archive, blob_epoch, last_backup_epoch, blob_pending, blob_backlog_bytes, oldest_blob_epoch, estimated_drain_secs, consecutive_failures, last_error}`；绝不含 M/B/口令/私钥。

- `GET /admin/dr/status`：admin-only；读文件算 `stale_secs/level(ok|warn|critical)`；缺失 404 `E_DR_NO_STATUS`，损坏 500 `E_DR_STATUS_CORRUPT`。
- `POST /admin/dr/run`：admin-only；原子写 `data/dr-run.request` 返回 202；未消费请求 409 `E_DR_RUN_PENDING`；`crm-dr` 先删请求再执行；不直接在线程内跑备份。
- CLI：`crm-dr keygen --offline|key-fp|backup|prune|verify|restore|blob-fetch|capacity|status|config-check`，支持 `--now RFC3339`（测试/补跑，同 `crm-backup tick --now`）与 `--json`；退出码 0 成功、2 参数/校验、3 锁冲突、4 运行/后端失败。

### 3.10 监控 / 告警 / RPO 边界

- 每次运行写 status+journald `dr.run`；unit `OnFailure=crm-dr-alert@%n.service`，alert 写 journald `dr.alert` 并可选 POST `DR_WEBHOOK_URL`（HMAC、5s 超时、1 次重试）；**无邮件**。
- 阈值：最近成功 >30min=`warn`、>60min=`critical`；连续失败 ≥3；密文校验失败；磁盘/桶余量 <20%；status 超 2×slot 未更新；`estimated_drain_secs > 900`=`warn`、`>1800`=`critical`。告警不阻断备份（DR-38）。
- Web：admin-only 横幅轮询 status（60s）；非 admin 不渲染且接口 403；i18n zh/en；可选远端心跳用于 server 整体宕机探测。
- **RPO_db**：`15+(T_snap+T_archive_upload+J)/60` min；`T_snap≤30s`、`J≤60s`、归档 50MB；20Mbps→16.83min、2Mbps→19.83min。**RPO_blob**：`15+drain/60` min，`drain=backlog×8/BW_db`；10GB@20Mbps drain 66.7min→RPO_blob 81.7min；1GB→21.7min；首次 200GB drain 22.2h→RPO_blob≈22.5h。
- 违约判定：`rpo_state` 同步置位：**首个失败/漏槽即 `at_risk`**；`last_ok_age > RPO_db`（即 >15+T_snap+上传+抖动）即 **`breach`**，独立于 30/60min 告警（不是等到 45min）；45min 仅 `critical`；漏 1 slot 最坏 RPO≈30min+上传。`last_full_ok_at` 由 daily 成功更新；DB 归档先发布，附件积压不推迟 RPO_db，但 `RPO_blob` 可能远超 15min。

## 4. 权限与安全

### 4.1 权限

| 动作 | admin | 其他角色 | 说明 |
|---|---|---|---|
| 查看状态/触发备份/恢复 | 允许 | 403 `DENIED`+`E_DR_FORBIDDEN` | 端点、Web 横幅、CLI 均按 admin |
| 持有 identity/恢复码 | 管理员离线介质 | 无 | 不进服务器、仓库、证据 |
| 运行备份进程 | `crm` OS 用户 | — | 独立于交互用户；unit 加固 |

### 4.2 威胁模型

| 威胁 | 防护 | 防不住 |
|---|---|---|
| 站点丢失/勒索软件 | 异地单目标加密归档；不可变+宽限 | 单目标仍可能同时丢失；无多异地 |
| 备份目标被攻破 | 服务器只持 recipient；目标只有密文；桶最小权限 | 目标可删对象（独立删除凭据+双人复核） |
| **server 沦陷（备份凭据）** | `dr-put` **无 Delete**；prune 用独立 `dr-delete`；key 不可覆盖 | 可用 recipient **投毒未来归档**；删除由凭据隔离降低（OS root 仍可读删除凭据），投毒靠恢复双人复核+离线 identity，非密码学证明 |
| identity 丢失/损坏 | 恢复码封装 identity；离线双份+纸质指纹卡 | identity **与恢复码同时**丢失才永久不可恢复 |
| 内部人误删/误配 | admin-only、tombstone、失败不删旧、引用集缺失不删 | root/对象存储管理员可破坏 |
| 传输窃听 | S3 TLS、SFTP host key 固定 | 终端被 keylogger 时口令/identity 可被截获 |

### 4.3 DR 密钥生命周期（D2 落地）

1. **生成**：离线工作站 `crm-dr keygen --offline`（`age::x25519::Identity::generate`），输出 `dr-identity.agekey`（0600）与 `dr-recipient.txt`（0644）；不联网、不进服务器；服务器 unit 不加载该子命令。
2. **指纹**：`dr_key_fp=sha256:<hex(sha256(recipient_ascii))[..16]>`；多接收者时 `dr_key_fps[]` 全量写入 header/status；纸质卡与 `dr.toml` 均记全部 fp，轮换/恢复前人工核对。
3. **分发**：仅 recipient 进 `/etc/crm/dr.toml`（0644）；identity 永不复制到服务器；**服务器常驻进程不加载 identity**，仅 `crm-dr restore/verify` 在管理员显式 `--identity <path>` 时读取，不读配置。
4. **恢复码**：`DrRecoveryBlob`=Argon2id(口令)+AES-GCM 封装 identity（复用 `crypto.rs:256-313` 的 KDF/AAD 参数，AAD=`crm-car-dr-recovery-v1`；不复用 32 字节校验）；与 identity 分开放置；仅 identity 丢失可用恢复码重建；两者同失才不可恢复；错误→`E_DR_RECOVERY_DENIED`。
5. **轮换**：离线生成新 identity，把新 recipient 加入 `dr.toml`（age 多接收者）；≥30d 内归档/escrow 对新旧双收、`dr_key_fps` 双记录；旧 identity 保留至其加密的最后一档过期（≥12 个月+7d）后销毁（销毁后旧档不可恢复，需提前公告）。
6. **销毁**：`shred -u` 两份 identity+纸质件粉碎；SSD/CoW 需 FDE 或介质销毁；移除旧 recipient；记录指纹/时间，不记密钥。M 轮换（SQLCipher rekey）不在 B4；M 丢失用最近归档 escrow 恢复，故 escrow 随每份归档更新。

### 4.4 凭据与脱敏

S3/SFTP 凭据 0600，经 `LoadCredential`/`EnvironmentFile` 注入；**slot/daily 服务只加载 `dr-put`（无 Delete）**，`crm-dr-prune.service` 才加载 `dr-delete`；M 经与 `crm-backup` 相同的 `LoadCredential`/0600 文件注入，退出即释放；S3 rustls 校验证书、SFTP 拒 TOFU；日志只记 key/kind/slot/bytes/duration/fp，错误信息白名单过滤。

## 5. 失败 / 冲突 / 重试 / 幂等

### 5.1 幂等与顺序

- `put_if_absent`：同 key 同 sha 成功；不同 sha 冲突且不覆盖；delete 幂等。
- 归档键由 slot 决定：**存在即 skipped，不覆盖**；sha 仅用于诊断差异，不重写，下一 slot 覆盖新数据（DR-15）。
- sidecar 同 key 同内容幂等；孤儿 sidecar（无对应归档）7d 后由 prune 以 tombstone 删除。
- blob 只传 `epoch>E_prev`；重复传同 hash no-op；`last_backup_epoch` 仅在全部 blob 成功后推进，推进前崩溃下轮重传（DR-20）。
- 恢复：目标已存在拒绝（`backup.rs:129-134`）；成功后置 `data/.dr-restored` 提示标记，防误当生产库双写。

### 5.2 重试、锁、积压与漏槽

| 场景 | 行为 |
|---|---|
| 网络/5xx/超时 | 单轮 3 次退避 1s→5s→30s；失败本轮失败，下 slot 自然重试（幂等） |
| 403/凭据错误/桶策略 | 不重试；critical 告警并停传，保留未传 staging |
| 锁冲突 | `LOCK_NB` 失败退出 3；systemd 记失败，下轮再试；不抢锁 |
| DB 归档尚未上传成功的本地份数 ≥4 | **停建新 DB 快照**（不调用 `scheduled_slot_tick`），critical；**禁止 `prune_backup_dir` 静默删除 pending 归档**；blob 重试由主库 `epoch>last_backup_epoch` 独立驱动，不占 DB staging 计数 |
| 运行中磁盘/桶满 | abort 本轮、保留已上传对象、S3 multipart abort、status critical；不产生半成品 |
| 桶容量 | `crm-dr capacity`：S3 用 MinIO admin/quota，SFTP 用 `df`；不扩 `DrBackend` 五方法 |
| 错过 1 slot | 只做当前 slot；最坏 RPO≈30min+上传；不补历史，daily 当日补一次 |
| 校验失败/引用 blob 缺失 | 校验失败不发布新归档；blob 缺失不推进 epoch、不 prune，`E_BLOB_MISSING` 告警，DB 归档保留，保留上一个成功点 |
| 本地空间 <1GB | 开跑前失败（`E_DR_SPACE_LOW`），不产生半成品 |

### 5.3 状态机与错误契约

状态：`idle→running→ok|failed`；连续失败 0→1→2→3；`critical` 后下一次 `ok` 清零，level 按 `ok↔warn↔critical` 回落。HTTP 只映射既有码（`foundation.rs:355-390`）：

| 场景 | HTTP | `details.reason` |
|---|---|---|
| 无/过期 Bearer | 401 | `UNAUTHORIZED`（auth 层，无 DR reason） |
| 未配置/缺 recipient | 422 | `E_DR_NOT_CONFIGURED` |
| 非 admin | 403 | `E_DR_FORBIDDEN` |
| 无状态文件 | 404 | `E_DR_NO_STATUS` |
| 已有运行/未消费请求 | 409 | `E_DR_RUN_PENDING` |
| 同 key 不同 sha | 409 | `E_DR_IMMUTABLE` |
| 空间/配额不足 | 409 | `E_DR_SPACE_LOW` |
| 后端不可达/5xx | 500 | `E_DR_BACKEND_UNAVAILABLE` |
| 归档/清单校验失败 | 500 | `E_DR_VERIFY_FAILED` |
| 状态文件损坏 | 500 | `E_DR_STATUS_CORRUPT` |
| CLI 无 identity | exit 2 | `E_DR_IDENTITY_REQUIRED` |

恢复期其余 reason：`E_DR_HEADER_MISMATCH/E_DR_INSTANCE_MISMATCH/E_DR_KEY_MISMATCH/E_DR_DECRYPT/E_DR_RECOVERY_DENIED/E_BLOB_MISSING`，只出现在 CLI/status，不新增顶层码。

## 6. 迁移与回滚

1. **无 DB 迁移**：B4 不新增表/列；`BackupManifest` 只加 `#[serde(default)]` 字段（`blob_epoch/blob_count/blob_bytes/blob_manifest_hash`），旧清单可反序列化，S8 的 `.db` 备份继续用 `crm-backup`。故不产出 `0006_dr.sql`。
2. **依赖顺序**：blob 字段/`blob_meta` 依赖 B2 的 `0005`（`attachments.md:45-116`）；B4 先于 B2 时 `blob_count=0`、status 标 `blob_sync=unavailable`，DB 灾备仍可用，不伪造 blob 数据。
3. **上线**：装 `crm-dr`/`dr.toml`/recipient，跑 `config-check`+手工 `backup --kind daily`+管理员 `verify --identity`，再启 timer；首周只开 daily，观察 7 天后再开 15min slot。
4. **回滚**：`systemctl disable --now crm-dr-*.timer crm-dr.path`；保留 `/etc/crm` 与远端对象（不删）；本地 `crm-backup.timer` 不受影响；无 schema 变更。
5. **审计**：prune 删除写 append-only `data/dr-tombstones.jsonl`（fsync）+journald，不改 E19；恢复/演练先 `verify_backup` 清单比对，再对**生产库**写 E19 `action=restore`（写恢复库会改 audit_seq）；演练写旁路 JSON；自动 15min 运行不刷 E19。
6. **兼容**：status 带 `schema`，未知字段忽略；`crm-dr` 与 server 同版本发布，跨版本恢复要求 app_version 兼容（不一致告警，`--force-version` 仅管理员）。

## 7. 验收矩阵

> 全部「待实现」。命令/路径见每行；`server/tests/s9_dr.rs` 放 age/archive/DrBackend/S3/SFTP/CLI/状态；`core/tests/s9_dr.rs` 只保留 `MasterKey`/`BackupManifest` 单测；`scripts/s9_dr_drill.sh` 做真实进程/演练。

| ID | 正/反 | 场景 | 预期 | 命令 | 证据路径 | 状态 |
|---|---|---|---|---|---|---|
| DR-01 | 正 | 15min slot 正常上传 | sidecar+DB 归档发布，blob 独立复制，epoch 前进 | `cargo test -p crm-server --test s9_dr dr_slot_ok` | `deliverables/evidence/s9-dr/dr_slot_ok.log` | 待实现 |
| DR-02 | 反 | 后端起不可用/上传超时 | 旧归档保留、epoch 不变、at-risk/breach 告警 | `cargo test -p crm-server --test s9_dr dr_backend_down` | `deliverables/evidence/s9-dr/dr_backend_down.log` | 待实现 |
| DR-03 | 正 | S3(MinIO) 五方法往返 | put/head/list/get/delete 全通，TLS 校验，流式 | `cargo test -p crm-server --test s9_dr dr_s3_roundtrip` | `deliverables/evidence/s9-dr/dr_s3_roundtrip.log` | 待实现 |
| DR-04 | 正 | SFTP 五方法往返 | 同 key 幂等；host key 固定；rename 后回读 sha | `cargo test -p crm-server --test s9_dr dr_sftp_roundtrip` | `deliverables/evidence/s9-dr/dr_sftp_roundtrip.log` | 待实现 |
| DR-05 | 正 | MinIO IAM/匿名/list | 匿名拒绝；`list()` 用桶 ARN+prefix 成功；越权拒绝 | `cargo test -p crm-server --test s9_dr dr_minio_policy` | `deliverables/evidence/s9-dr/dr_minio_policy.log` | 待实现 |
| DR-06 | 反 | 缺配置/凭据错误 | 422 `E_DR_NOT_CONFIGURED`/500 `E_DR_BACKEND_UNAVAILABLE` | `cargo test -p crm-server --test s9_dr dr_backend_config` | `deliverables/evidence/s9-dr/dr_backend_config.log` | 待实现 |
| DR-07 | 反 | 同 key 已存在不同 sha | 409 `E_DR_IMMUTABLE`，不覆盖 | `cargo test -p crm-server --test s9_dr dr_immutable` | `deliverables/evidence/s9-dr/dr_immutable.log` | 待实现 |
| DR-07b | 反 | SFTP 目标已存在不同内容 | 先 stat 比 sha→Conflict，不 rename 覆盖 | `cargo test -p crm-server --test s9_dr dr_sftp_exists_conflict` | `deliverables/evidence/s9-dr/dr_sftp_exists_conflict.log` | 待实现 |
| DR-08 | 正 | 离线 keygen/多指纹 | 生成 recipient+identity；header/status 有 `dr_key_fps[]` | `cargo test -p crm-server --test s9_dr dr_keygen_fp` | `deliverables/evidence/s9-dr/dr_keygen_fp.log` | 待实现 |
| DR-09 | 反 | 仅服务器配置（无 identity）解密 | exit 2 `E_DR_IDENTITY_REQUIRED`，不自动解密 | `cargo test -p crm-server --test s9_dr dr_server_cannot_decrypt` | `deliverables/evidence/s9-dr/dr_server_cannot_decrypt.log` | 待实现 |
| DR-10 | 反 | 错误 identity/恢复码 | `E_DR_DECRYPT`/`E_DR_RECOVERY_DENIED`，不泄露细节 | `cargo test -p crm-server --test s9_dr dr_wrong_identity` | `deliverables/evidence/s9-dr/dr_wrong_identity.log` | 待实现 |
| DR-11 | 正 | B 轮换双接收者 | 新旧 identity 均可解新档；旧档用旧 identity 可解 | `cargo test -p crm-server --test s9_dr dr_key_rotate` | `deliverables/evidence/s9-dr/dr_key_rotate.log` | 待实现 |
| DR-12 | 反 | 销毁旧 identity 后读旧档 | 预期失败，无托管副本可绕过 | `cargo test -p crm-server --test s9_dr dr_destroyed` | `deliverables/evidence/s9-dr/dr_destroyed.log` | 待实现 |
| DR-13 | 反 | escrow 的 M 与 db.enc 不匹配 | 恢复失败 `E_DR_KEY_MISMATCH`，不覆盖目标 | `cargo test -p crm-server --test s9_dr dr_escrow_mismatch` | `deliverables/evidence/s9-dr/dr_escrow_mismatch.log` | 待实现 |
| DR-14 | 反 | 全链路泄露/删除凭据扫描 | 无 M/B/口令/私钥；server 无 Delete 权限 | `cargo test -p crm-server --test s9_dr dr_secret_scan` | `deliverables/evidence/s9-dr/dr_secret_scan.log` | 待实现 |
| DR-15 | 正 | 同 slot 重跑/内容变化 | 存在即 skipped，不覆盖；sha 仅诊断 | `cargo test -p crm-server --test s9_dr dr_slot_idempotent` | `deliverables/evidence/s9-dr/dr_slot_idempotent.log` | 待实现 |
| DR-16 | 正 | 02:00 CST daily 正常 | 目标 `daily/crm-<业务日D>.db`，清单一致，本地 prune 到 1 | `cargo test -p crm-server --test s9_dr dr_daily` | `deliverables/evidence/s9-dr/dr_daily.log` | 待实现 |
| DR-16b | 正 | daily 补跑/手工同日/跨日 | 存在则 verify+skipped；缺失才创建；daily 绕过 UTC 分支、不得落 D-1 | `cargo test -p crm-server --test s9_dr dr_daily_catchup` | `deliverables/evidence/s9-dr/dr_daily_catchup.log` | 待实现 |
| DR-17 | 正 | GFS 保留选择 | 96/168/30/12；单对象命中多层不重复存 | `cargo test -p crm-server --test s9_dr dr_gfs` | `deliverables/evidence/s9-dr/dr_gfs.log` | 待实现 |
| DR-18 | 反 | 本轮失败/校验失败后 prune | 不删任何旧归档与 blob | `cargo test -p crm-server --test s9_dr dr_fail_no_prune` | `deliverables/evidence/s9-dr/dr_fail_no_prune.log` | 待实现 |
| DR-19 | 反 | header 篡改/age magic 损坏 | 密文层校验失败，不发布、不推进 epoch | `cargo test -p crm-server --test s9_dr dr_tamper` | `deliverables/evidence/s9-dr/dr_tamper.log` | 待实现 |
| DR-20 | 正 | 快照后新 blob | 只复制 `epoch>last`，归档先发布、blob 后完成 | `cargo test -p crm-server --test s9_dr dr_blob_epoch` | `deliverables/evidence/s9-dr/dr_blob_epoch.log` | 待实现 |
| DR-21 | 正 | 错过 1/3 个 slot | 只补当前 slot；最坏 RPO≈30min+上传，无风暴 | `cargo test -p crm-server --test s9_dr dr_missed_slot` | `deliverables/evidence/s9-dr/dr_missed_slot.log` | 待实现 |
| DR-22 | 反 | 两进程并发 | 第二进程 flock 失败退出 3，不触库 | `cargo test -p crm-server --test s9_dr dr_lock` | `deliverables/evidence/s9-dr/dr_lock.log` | 待实现 |
| DR-23 | 正 | 干净主机 8 段核心恢复 | 清单全等，总时长 ≤120min（预算 44min） | `bash scripts/s9_dr_drill.sh` | `deliverables/evidence/s9-dr/drill-<ts>.json` | 待实现 |
| DR-24 | 反 | 行数/audit seq 不一致 | `verify_backup` 失败，保留目标，不启动 | `bash scripts/s9_dr_drill.sh --manifest-mismatch` | `deliverables/evidence/s9-dr/manifest-mismatch.json` | 待实现 |
| DR-25 | 反 | 错误 M 打开恢复库 | exit 2，目标不被覆盖 | `cargo test -p crm-server --test s9_dr dr_wrong_master` | `deliverables/evidence/s9-dr/dr_wrong_master.log` | 待实现 |
| DR-26 | 正 | 核心先恢复、附件按需 | 服务可用；缺 blob 出报告并由 blob-fetch 补 | `bash scripts/s9_dr_drill.sh --degraded` | `deliverables/evidence/s9-dr/degraded.json` | 待实现 |
| DR-27 | 反 | 带宽 <242.42Mbps 全量附件 | 报告 `degraded_full_blob`，不宣称 RTO 达标 | `bash scripts/s9_dr_drill.sh --bandwidth` | `deliverables/evidence/s9-dr/bandwidth.json` | 待实现 |
| DR-28 | 正 | ATT-38 恢复后 blob 校验 | sidecar 引用集全覆盖，hash 全匹配 | `bash scripts/s9_dr_drill.sh --verify-blobs` | `deliverables/evidence/s9-dr/verify-blobs.json` | 待实现 |
| DR-29 | 反 | ATT-39 截断/hash 不符 | 标 corrupt/隔离+告警，不删除，计数入报告 | `bash scripts/s9_dr_drill.sh --corrupt` | `deliverables/evidence/s9-dr/corrupt.json` | 待实现 |
| DR-30 | 正 | 恢复后 GC 边界 | `last_backup_epoch` 提升到 `blob_epoch` 后才允许 GC | `cargo test -p crm-server --test s9_dr dr_gc_after_restore` | `deliverables/evidence/s9-dr/dr_gc_after_restore.log` | 待实现 |
| DR-31 | 正 | 冒烟：登录/列表/审计序号/清单 | DB/元数据通过；不要求附件 hash | `bash scripts/s9_dr_drill.sh --smoke` | `deliverables/evidence/s9-dr/smoke.json` | 待实现 |
| DR-32 | 正 | status 原子写与端点 | 字段含 blob_backlog/dr_key_fps、无密钥；admin 200 | `cargo test -p crm-server --test s9_dr dr_status_ok` | `deliverables/evidence/s9-dr/dr_status_ok.log` | 待实现 |
| DR-33 | 反 | 最近成功 >30/>60min | `warn`/`critical`，`stale_secs` 正确 | `cargo test -p crm-server --test s9_dr dr_status_stale` | `deliverables/evidence/s9-dr/dr_status_stale.log` | 待实现 |
| DR-34 | 反 | 连续 3 次失败 | critical + `OnFailure` 触发告警 | `cargo test -p crm-server --test s9_dr dr_fail_streak` | `deliverables/evidence/s9-dr/dr_fail_streak.log` | 待实现 |
| DR-35 | 反 | 密文校验失败/空间 <20% | critical，不删旧归档 | `cargo test -p crm-server --test s9_dr dr_critical` | `deliverables/evidence/s9-dr/dr_critical.log` | 待实现 |
| DR-36 | 反 | 非 admin 访问 `/admin/dr/*` | 403 `DENIED`+`E_DR_FORBIDDEN`，无状态泄露 | `cargo test -p crm-server --test s9_dr dr_forbidden` | `deliverables/evidence/s9-dr/dr_forbidden.log` | 待实现 |
| DR-37 | 反 | 状态缺失/损坏 | 404 `E_DR_NO_STATUS`/500 `E_DR_STATUS_CORRUPT` | `cargo test -p crm-server --test s9_dr dr_status_missing` | `deliverables/evidence/s9-dr/dr_status_missing.log` | 待实现 |
| DR-38 | 反 | webhook 不可达 | 备份仍成功、status 落盘，仅告警失败 | `cargo test -p crm-server --test s9_dr dr_webhook_down` | `deliverables/evidence/s9-dr/dr_webhook_down.log` | 待实现 |
| DR-39 | 反 | systemd `OnFailure` | alert unit 启动，journald 记 unit/退出码 | `bash scripts/s9_dr_drill.sh --onfailure` | `deliverables/evidence/s9-dr/onfailure.json` | 待实现 |
| DR-40 | 反 | MinIO 容量 <20%/配额满 | 告警并停传，不删归档、不伪造成功 | `cargo test -p crm-server --test s9_dr dr_capacity` | `deliverables/evidence/s9-dr/dr_capacity.log` | 待实现 |
| DR-41 | 反 | SFTP host key 变化 | 拒绝连接，不 TOFU | `cargo test -p crm-server --test s9_dr dr_hostkey` | `deliverables/evidence/s9-dr/dr_hostkey.log` | 待实现 |
| DR-42 | 反 | S3 证书不匹配/allow_http | 拒绝连接，不回退明文 | `cargo test -p crm-server --test s9_dr dr_tls` | `deliverables/evidence/s9-dr/dr_tls.log` | 待实现 |
| DR-43 | 反 | `.crmdr` 截断/尾块损坏 | age 认证失败，exit 2，不产生恢复库 | `cargo test -p crm-server --test s9_dr dr_truncated` | `deliverables/evidence/s9-dr/dr_truncated.log` | 待实现 |
| DR-44 | 反 | 归档 `instance_id` 不匹配 | 拒绝恢复 `E_DR_INSTANCE_MISMATCH` | `cargo test -p crm-server --test s9_dr dr_instance` | `deliverables/evidence/s9-dr/dr_instance.log` | 待实现 |
| DR-45 | 反 | 引用集索引/sidecar 丢失/损坏 | 一律不删 blob/归档，status=warn，下轮重试 | `cargo test -p crm-server --test s9_dr dr_prune_manifest_missing` | `deliverables/evidence/s9-dr/dr_prune_manifest_missing.log` | 待实现 |
| DR-46 | 正 | 月档引用的已删 blob | 12 个月+7d 内不删，过期后可删 | `cargo test -p crm-server --test s9_dr dr_prune_monthly_ref` | `deliverables/evidence/s9-dr/dr_prune_monthly_ref.log` | 待实现 |
| DR-47 | 正 | RPO_db/RPO_blob/RTO 算术回归 | 脚本断言 16.83/19.83min、drain 66.7min、RPO_blob 81.7min、242.42Mbps、84.07min | `cargo test -p crm-server --test s9_dr dr_arithmetic` | `deliverables/evidence/s9-dr/dr_arithmetic.log` | 待实现 |
| DR-48 | 反 | 沦陷 server 用 `dr-put` 删除/覆盖 | 403/拒绝；prune 凭据不加载；恢复双人复核 | `cargo test -p crm-server --test s9_dr dr_no_delete_credential` | `deliverables/evidence/s9-dr/dr_no_delete_credential.log` | 待实现 |

**脚注**：`dr_s3_roundtrip`/`dr_keygen_fp` 等均 = `server/tests/s9_dr.rs`（`cargo test -p crm-server --test s9_dr <t>`）；core 只保留 `MasterKey`/`BackupManifest` 单测，不承载 age/archive/DrBackend；`s9_dr_drill.sh` 需 `scripts/s9_dr_test_env.sh` 起 MinIO/sshd（环境变量给 endpoint/凭据），无服务时测试 `#[ignore]` 跳过且**不算通过**；设计期证据 `s9/evidence/0c/{static_check,wc}.log`，实现期证据 `deliverables/evidence/s9-dr/<t>.log|json`。

覆盖映射：0C 项 1→DR-01/02/23/27/47；项 2→DR-03~07/07b/40/41/42/48；项 3→DR-08~14；项 4→DR-15/16/16b/17~22；项 5→DR-23~31/45/46；项 6→DR-32~39；项 7 即本表。CONTRACT S9-B4：①双后端 DR-03~07/07b/48；②RPO/RTO+保留 DR-01/02/15~17/23/27/47；③密钥分离 DR-08~14；④演练+MinIO DR-23~31/05/40/45/46。矩阵 **50 条 = 20 正 + 30 反**，每条需求正反例齐备。

## 8. 风险、边界与不做项

**硬冲突与最小替代（不扩范围）**

1. **daily 与 `scheduled_slot_tick`**：函数 daily 名用 UTC 日（`backup.rs:213`）且 `backup_to` 拒绝已存在目标（`:69-75`）。本设计 daily **绕过** `scheduled_slot_tick` 的 UTC daily 分支，直接 `backup_to`；目标为 **Asia/Shanghai 业务日 D** 的 `daily/crm-<D>.db`（不得落 D-1）：02:00 正常、`Persistent` 补跑、手工同日、跨日都按 D；存在则 `verify_backup`+skipped，缺失才创建；不再预生成“下一 UTC 日”。首槽（00:00Z D）看到 `crm-D.db` 已存在即跳过其 daily 分支。
2. **需求 M12 把异地容灾列为不做**（`需求想法细节.txt:91`）与 S9-B4 冲突；S9 契约优先（`EXECUTION-CONTRACT.md:24`），不改需求原文，报告 §11 记录。
3. **RPO/RTO 口径**：需求 ≤24h/≤4h，本设计 15min/2h 更严；但 15min 是 **DB 稳态**目标，`RPO_blob` 受附件积压约束（10GB@20Mbps drain 66.7min→RPO_blob 81.7min；首播 200GB drain 22.2h→≈22.5h），必须分别报告，不能用一个 15min 掩盖。
4. **`BackupManifest` 扩展**：只加 serde 默认字段，旧档/旧测试仍可读；若要求清单字节不变，回退为 blob 信息只放 sidecar（B4 按可回退设计）。
5. **B2 依赖**：`blob_meta` 来自 0005；B4 单独上线时附件灾备降级为 DB-only，报告写明。

**风险（写清不达标条件）**：①identity 与恢复码同时丢失=永久不可恢复；②server 沦陷可用 recipient 投毒未来归档，且持 M 读当前库；删除由 `dr-put` 无 Delete + 独立 `dr-delete` 降低，但 OS root 仍可读删除凭据，投毒靠恢复双人复核，非密码学证明；③单异地目标 SPOF，与主站同故障域则形同虚设；④RTO 2h 依赖人（S1+S2 占 25min），夜间/无人值守会超；⑤SFTP 先 stat 后 rename 仍有竞态，靠单写者 flock，B4 实测；⑥50MB DB 是估算，实际增长线性推高容量/带宽；⑦依赖版本需 B4a 首日 `cargo check -p crm-server --bins`+`cargo test -p crm-server --test s9_dr` 锁定，失败按 §3.3 回退；⑧sidecar 缺失时 prune 不删会暂时泄漏容量，需人工修复索引；⑨季度演练占用资源。**不达标判定**：核心恢复 >120min、或全量附件在 <242.42Mbps 下宣称 2h、或任一保留归档的 sidecar 引用集缺 blob、或恢复清单不一致——任一 FAIL。

**边界**：单文件 200MB、总量 200GB；只做 15min 快照级 DB RPO（无 PITR）；不做跨地域/多目标/HA、客户端本地灾备、邮件、默认 Postgres；不改 `requirements/`、`specs/`、`0001-0005`。

**待裁定（≤5）**：①MinIO versioning 生命周期参数（7d 是否足够）；②WAL 增量上传是否作为 B4c；③全量附件 RTO 是否接受“并发 ≥242.42Mbps 才达标”的书面降级；④`dr` 依赖 default-on 加入 `server/Cargo.toml`；⑤sidecar 版本升级策略（v2 不识别时永久不删，需人工迁移）。

## 9. 分阶段实现建议

| 单元 | 入口 | 内容 | 验收 |
|---|---|---|---|
| B4a | `server/Cargo.toml`、`server/src/bin/crm-dr.rs`、`server/src/dr/`、`core/src/backup.rs`（清单扩展）、`scripts/s9_dr_test_env.sh` | 依赖编译；`DrBackend`+S3/SFTP（stat/rename/回读）；`.crmdr`+sidecar+age/escrow；slot/daily/GFS/prune 引用集；flock/status/CLI 0/2/3/4/`--now`；MinIO/SFTP 契约测试 | DR-01~22、07b、16b、32、40~48；`cargo check -p crm-server --bins` |
| B4b | `server/src/http.rs`、`web/`（横幅）、`scripts/systemd/crm-dr-*`、`scripts/s9_dr_drill.sh`、MinIO 文档 | `/admin/dr/status|run`；`OnFailure`/webhook/横幅；8 段恢复+降级+blob-fetch；季度演练脚本 | DR-23~31、33~39 |
| B4c（可选） | 同 B4a | WAL 增量上传/带宽优化 | 仅 B4a 实测带宽不足时立项 |

季度演练：每季度首个周六 09:00（Asia/Shanghai）在隔离主机执行 `scripts/s9_dr_drill.sh`，产出 `deliverables/evidence/s9-dr/drill-<ts>.json`（8 段计时、清单计数、带宽、结论）；证据只留摘要与路径，不提交 identity/密钥。
