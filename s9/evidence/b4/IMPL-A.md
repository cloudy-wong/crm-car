# S9.B4 容灾实现 batch A 证据（后端 / 归档 / 保留 / 状态 / CLI）

> 单元：S9.B4（batch A）；分支：`s9/b4-dr`；基线：tag `s9.b3`。
> 范围：只做 a) `DrBackend`+`.crmdr`+age+保留+调度/状态/CLI；**不做** batch B（恢复演练脚本、HTTP 端点、MinIO 文档、最终 SUMMARY）。
> 环境：rustc 1.100.1；libssh2 1.11.1 / OpenSSL 4.1.1 已安装；`~/.cargo/registry/src` 只读，构建使用 `CARGO_HOME=target/cargo-home`（在 `target/` 内，git 忽略，不进静态检查）。

## 1. 依赖最终版本（无回退）

| 依赖 | 版本 | 说明 |
|---|---|---|
| age | **0.10.1**（`default-features=false`） | X25519 recipient/identity、流式加密；未启用 cli-common |
| object_store | **0.11.2**（features=`aws`，rustls） | S3/MinIO `PutMode::Create`、`with_allow_http(false)` |
| ssh2 | **0.9.7**（libssh2-sys 0.3.4，系统 libssh2） | SFTP；`known_hosts` 固定，拒绝 TOFU |
| tar | **0.4.46**（batch A 新增） | 固定 4 entry 归档 |

`cargo check -p crm-server --bins` 通过（证据 `cargo-check-bins.log`，exit 0），**未触发**设计 §3.3 的 object_store→aws-sdk-s3 / ssh2→russh 回退。

## 2. 文件清单

新增：

- `server/src/dr/mod.rs`：错误 `details.reason=E_DR_*`、模块导出。
- `server/src/dr/backend.rs`：`DrBackend{put_if_absent/get/head/list/delete/capacity}`、`ObjectMeta`、`InMemoryBackend`、`S3Backend`（object_store）、`SftpBackend`（ssh2，先 stat 比 sha→Conflict；唯一临时名+rename；rename 后 stat+回读 sha）。
- `server/src/dr/archive.rs`：`.crmdr`（magic `CRMDR1\0\0`+ver+flags+header_len+header JSON+age 载荷）、固定 tar 4 entry、header/manifest 一致性与 DB sha/escrow 校验、sidecar 生成/原子写。
- `server/src/dr/keys.rs`：离线 identity/recipient、`dr_key_fp=sha256:<sha256(recipient)[..16]>`、age 加解密、恢复码封装 identity（复用 core Argon2id + AES-GCM，AAD=`crm-car-dr-recovery-v1`）。
- `server/src/dr/config.rs`：`dr.toml` 极简解析、S3/SFTP/memory 配置、归档/sidecar 键规则。
- `server/src/dr/run.rs`：slot/daily 计算、快照、sidecar、发布、blob 复制、重试退避、状态、失败保留旧快照。
- `server/src/dr/retention.rs`：GFS 96/168/30/12、引用集并集、sidecar 缺失/损坏/未知版本一律不删、墓碑+fsync 后删除、7d 宽限。
- `server/src/dr/status.rs`：`data/dr-status.json` 原子写 0640、`stale_secs/level`、阈值。
- `server/src/bin/crm-dr.rs`：`keygen --offline|key-fp|backup|prune|verify|restore|blob-fetch|capacity|status|config-check`，退出码 0/2/3/4，flock `LOCK_NB`。
- `server/tests/s9_dr.rs`：6 个验收用例（含反例）。

修改：

- `server/Cargo.toml`：新增 age/object_store/ssh2/tar。
- `server/src/lib.rs`：`pub mod dr;`。
- `core/src/backup.rs`：`BackupManifest` 新增 4 个 `#[serde(default)]` 字段（`blob_epoch/blob_count/blob_bytes/blob_manifest_hash`），旧清单可读，不改备份内核行为。
- `Cargo.lock`：依赖锁定。

未改（batch B 入口）：`server/src/http.rs`、`server/src/state.rs`、migrations、web、根 docs/deliverables、scripts/systemd。

## 3. 测试与门禁（实测）

| 命令 | 结果 | 日志 |
|---|---|---|
| `cargo check -p crm-server --bins` | exit 0 | `cargo-check-bins.log` |
| `cargo test -p crm-server --test s9_dr` | **6 passed, 0 failed** | `s9_dr-tests.log` |
| `cargo test --workspace` | **exit 0，全部 test binary 0 failed** | `workspace-tests.log` |
| `cargo fmt --all --check` | exit 0 | `fmt-check.log` |
| `pnpm --dir web test` | **7 files / 30 tests passed** | `web-tests.log` |

6 个用例实际名称与输出：

```text
test s9_dr_put_if_absent_conflict ... ok
test s9_dr_retention_gfs ... ok
test s9_dr_failure_keeps_old_snapshot ... ok
test s9_dr_status_no_audit_spam ... ok
test s9_dr_retry_backoff_no_dup ... ok
test s9_dr_archive_encrypted ... ok
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.35s
```

每个用例的反例断言：

1. `put_if_absent`：同 key 不同 sha→`409 CONFLICT`+`E_DR_IMMUTABLE` 且旧对象未被覆盖；声明 sha 与实际不符→`E_DR_VERIFY_FAILED`；delete 不存在成功。
2. `.crmdr`：密文与 staging 均无 `SQLite format 3`、无 M hex、无 identity secret；错误 identity→`E_DR_DECRYPT` 且不产生恢复库；解密后 tar entry 恰为固定 4 项、DB sha 与头一致、清单与 `verify_backup` 一致。
3. GFS：192 slot（8d）+40 daily+13 monthly，保留集 168 slot/30 daily/12 monthly；最老 slot/月度档被删；引用中 blob 不删、超 7d 无引用 blob 删、7d 内不删；任一保留档 sidecar 缺失→`E_DR_PRUNE_MANIFEST_MISSING` 且**零删除**。
4. 状态：自动运行前后 `audit_log` 行数相等（不刷 E19）；`dr-status.json` 0640、无 tmp 残留、无 M/identity；损坏→`E_DR_STATUS_CORRUPT`、缺失→`E_DR_NO_STATUS`。
5. 重试：注入 2 次瞬时失败→退避 `[1s,5s]`；注入 3 次→`[1s,5s,30s]`；对象只 1 份；同 slot 重跑 skipped 且不再传。
6. 失败保留：预置旧归档/过期归档，全部上传失败（注入）→ 旧归档与旧 epoch 不变、过期归档未被 prune、新归档不存在；status `consecutive_failures=1`/`rpo_state=at_risk`、无密钥。

## 4. CLI 冒烟（`cli-smoke.log`）

```text
keygen --offline            rc=0（输出 recipient/指纹/文件路径，不输出 identity/恢复码）
config-check --config       rc=0
key-fp --config             rc=0
status（无状态文件）         rc=2  reason=E_DR_NO_STATUS
keygen（缺 --offline）       rc=2  reason=E_DR_IDENTITY_REQUIRED
```

`keygen` 的 identity 写在 0600 文件、recipient 0644；恢复码文件 0600；日志/证据中只有公钥指纹。

## 5. 未测 / 风险 / 与设计的差异（如实）

- **真实 S3/MinIO、SFTP 未测（无凭据/无服务）**：仅编译通过与内存后端语义用例。按设计在证据标「未测（无凭据）」；batch B 的 `scripts/s9_dr_test_env.sh` 起服务后再跑 DR-03/04/05/07b/40~42。
- **S3 CA 注入限制**：object_store 0.11 的 `with_root_certificate` 只接受 `reqwest::Certificate`，本 crate 未新增 reqwest 直接依赖；配置层校验 `s3_ca_pem` 文件存在并显式 `allow_http=false`，部署时需把同一 CA 装入系统信任库。证据记录为已知偏差，未伪造 TLS 测试通过。
- **S3 `head/list` 不返回 sha**：object_store 元数据未写入 `x-amz-meta-sha256`；412 冲突路径改用「读回对象计算 sha」判定，仍是 O(size)。真实后端建议 batch B 补 metadata。
- **SFTP rename 竞态**：按设计 DR-07b，靠先 stat 比 sha + rename 后 stat/回读 + 单写者 flock 降低，未做密码学保证。
- **blob 复制路径未用真实附件数据验证**：测试库无 `blob` 行（B2 可空），`blob_count=0`；复制循环、`blob_meta.last_backup_epoch` 推进、`E_DR_BLOB_PENDING` 仅类型检查。batch B 需用 B2 真实附件补 DR-20/26/28/29。
- **CLI memory 后端不跨进程持久**：仅供本地演练/单元；生产用 S3/SFTP。`backup` 的完整链路由 `s9_dr` 用例直接调用同一 `run_backup` 覆盖。
- **daily 02:00 Asia/Shanghai 由 systemd timer 触发（batch B）**：本批实现业务日 D 计算与「存在→skipped」，未创建 timer/unit，也未跑 02:00 实机。
- **status 阈值**：`warn>30min`、`critical>60min`、连续失败≥3 critical；`rpo_state=breach` 采用 30min（15min+快照/上传/抖动预算），与设计 §3.10 的公式一致但取整为常数，batch B 端点可改为按 RPO_db 公式计算。
- **删除旧归档的 unlink 失败**：prune 返回 warn 并停止后续删除（保留旧对象），不做无限重试；下轮自然重试。

## 6. batch B 入口

- HTTP：`server/src/http.rs` 增加 admin-only `GET /admin/dr/status`（读 `dr-status.json`，映射 `E_DR_NO_STATUS` 404 / `E_DR_STATUS_CORRUPT` 500 / 非 admin 403 `E_DR_FORBIDDEN`）与 `POST /admin/dr/run`（原子写 `data/dr-run.request`，未消费 409 `E_DR_RUN_PENDING`）。
- 演练：`scripts/s9_dr_drill.sh`（8 段计时/降级/blob-fetch）、`scripts/s9_dr_test_env.sh`（MinIO/sshd）；真实后端契约测试。
- 运维：`scripts/systemd/crm-dr-{slot,daily,prune}.timer/service`、`crm-dr.path`、`OnFailure`、webhook。
- 文档：`s9/design/dr-minio-deploy.md`；`s9/evidence/b4/{SUMMARY,REVIEW,CONTEXT}.md` 与 `drill/`。
- 监控/审计：恢复成功对生产库写 E19 `action=restore`（自动 15min 运行仍不写 E19）；Web admin 横幅轮询。
