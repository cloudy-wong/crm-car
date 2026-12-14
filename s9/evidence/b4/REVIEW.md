# S9.B4 batch B 自查（REVIEW）

## 1. 白名单核对

| 允许路径 | 实际操作 | 结论 |
|---|---|---|
| `server/src/dr/**` | 新增 `restore.rs`/`drill.rs`；改 `mod.rs`/`status.rs`/`run.rs` | ✅ |
| `server/src/http.rs`（仅 DR） | 仅新增 `/admin/dr/status`、`/admin/dr/run` 路由与 4 个 DR 辅助函数；未动既有路由 | ✅ |
| `server/src/state.rs`（仅 DR 配置） | 新增 `DrSettings` 字段/构造/方法；无迁移、不改连接池/锁 | ✅ |
| `server/src/lib.rs` | 未改（`pub mod dr` 已由 batch A 注册） | ✅ |
| `server/src/bin/crm-dr.rs` | `restore`/`verify`/`blob-fetch` 改用新模块 + `drill` 子命令 | ✅ |
| `core/src/backup.rs` | 未改（batch A 已完成 manifest 字段） | ✅ |
| `server/Cargo.toml` | 未改（batch A 已加依赖；本批无新增） | ✅ |
| `scripts/s9_dr_drill.sh`（新） | 新建，可执行 | ✅ |
| `s9/design/dr-minio-deploy.md`（新） | 新建 | ✅ |
| `s9/evidence/b4/**` | SUMMARY/REVIEW/CONTEXT + `drill/*.json` | ✅ |
| `server/tests/s9_dr.rs` | 新增 5 用例（batch A 6 个保留） | ✅ |
| **未改**：`migrations/`、`requirements/`、根 `docs/`、`deliverables/`、`web/`、`scripts/systemd/` | 已核对 `git status` | ✅ |

## 2. 设计对照与已知偏差

1. **S3 计时口径**：CLI 在进入 `restore_archive` 前读入归档字节，S3 段只计 `parse_envelope`/头解析；报告 detail 记录总字节。真实 50MB 下载耗时在 S3 段未单列（风险低，drill 内存后端无网络）。
2. **`blob_pending` 语义**：归档头没有 pending 字段，恢复报告用「sidecar 引用集中本地缺失的 blob 数」推导 `degraded/blob_pending`；DB 核心恢复不被附件阻塞，符合 §3.8。
3. **告警 level 与 rpo_state 解耦**：`rpo_state=breach`（>15min+90s）不再直接强制 `level=critical`；30min 内为 warn、>60min critical（§3.10 阈值表）。用例同时断言 breach 口径与 30/60 边界。
4. **空间告警**：`capacity_bytes` 来自 `dr.toml`，`available_bytes` 用 `df` 读 staging 目录；未接 MinIO admin/quota（真实 bucket 容量未测）。`capacity_bytes=0` 时不触发空间告警（安全降级，不伪造数据）。
5. **webhook**：只支持 `http://`、明文 POST、5s 超时、失败仅 `tracing::warn!`，**未实现 HMAC**（设计要求 HMAC、1 次重试）。属已知偏差；备份/状态不受失败影响（用例 `failure_keeps_old_snapshot` 与代码路径保证）。
6. **生产 E19 restore**：未实现，只写 `dr-restore-report.json`/`.dr-restored`；按要求标未测，避免向恢复库写 audit 改变清单。
7. **`verify --identity` 双层**：密文层由 `verify_envelope`（magic/version/header 长度/age magic/instance/文件长度）；明文层解密后 `verify_backup` + `user_version`。用例覆盖正常归档与截断归档。
8. **`blob-fetch --missing`**：以 `data/dr-restore-report.json` 的 `missing_blobs` 为准；下载后校验 sha256 与长度（不再只看长度），写 0600。若报告缺失 exit 2 `E_DR_NO_RESTORE_REPORT`。
9. **`.crmdr` 截断/尾块坏**：截断通常 `E_DR_TRUNCATED`，age 认证失败映射 `E_DR_DECRYPT`；任何失败都不 rename 到目标库，临时目标由 RAII 清理。
10. **MinIO 文档**：含占位口令/主机名与完整命令；未在真实主机执行（见文档 §9）。

## 3. 风险

- **RTO 无真实测量**：44min 预算/120min 目标只有本地毫秒级演练；真实 50MB 下载、干净主机装包、人工 S1/S2 未计时。
- **200GB 附件 RTO**：仅按 242.42Mbps 公式核算；真实带宽不足时报告 `degraded_full_blob`，不宣称达标。
- **SFTP rename 竞态**：batch A 已有边界；本批未改。
- **webhook 无 HMAC**：若启用真实 webhook，接收端无法验证来源；建议 S9.12 前补 HMAC 或仅内网。
- **空间告警依赖配置容量**：未配 `capacity_bytes` 时空间阈值不生效。
- **drill 的 verify-blobs 使用 2 个 mock 对象**，不代表 200GB 全量 sidecar 规模。
- **status 端点读文件**：服务与 `crm-dr` 通过同一 data 目录共享；部署时必须保证同一挂载与权限（0600/0640）。

## 3.1 verifier 退回修复复核

- F1 为**疑似误判**：`select_retained` 明确降序排序后 `take`，行为是最新优先；未按错误方向改代码，仅加注释并强化断言。
- F2：确定性 `archive_id` + sidecar 已存在路径已由真实故障注入用例覆盖（非仅 sidecar 前失败）。
- F3：breach 无条件升级，且成功写回 ok 后回落；at_risk 在阈值内保留。
- F4：fmt 已过；本文件/SUMMARY 的数字来自修复后 HEAD 复跑。
- F5：recover 往返、blob_pending 禁 prune、flock 退出码/GFS 强化均有新增用例；MinIO 文档已删除不存在的测试命令。
- 仍存在风险：webhook 无 HMAC、真实 S3/SFTP/200GB/systemd 未测（同 §3）。

## 4. 无泄露核对

- 演练 identity/恢复码由 `keys::generate_identity()` 在临时目录生成，`Base::drop` 删除；未写入仓库。
- `dr-status.json` / 恢复报告只含指纹/实例/slot/清单，不含 M/identity/口令；用例断言状态响应不含测试主密钥 hex。
- 证据目录只保留 JSON/`*.md`；`*.log` 由 `.gitignore` 排除，不提交。
- MinIO 文档中口令/密钥均为占位符。

## 5. 独立 verifier 结论（FAIL → 修复 → PASS）

- 第 1 轮（HEAD `ece21b9`）：**FAIL**。严重 F2（每轮随机 `archive_id` 写入 sidecar，sidecar 先发布后归档失败→同 slot 重跑永久 `E_DR_IMMUTABLE`）、F3（breach 仅在 `ok` 时升级）；一般 F4（证据时间戳早于 HEAD）、F5（缺 `recover`/pending 仍 prune/MinIO 假用例/缺 flock 用例）。F1（保留最旧）经核对为误判：`select_retained` 本就是降序取最新。
- 修复（HEAD `2c51d74`）：确定性 `archive_id=sha256(instance|kind|slot)[..24]`；新增 `s9_dr_sidecar_retry_no_immutable` 真实命中 sidecar `ExistsSame`；breach 改 `stale_secs>990` 无条件；`recover` 子命令/往返测试；blob_pending 跳过 prune；MinIO 文档删除不存在的测试命令；flock exit 3 用例；GFS 断言改为“最新 30/12 在、第 31/13 不在 + fresh daily 真实 prune 后仍在”。
- 第 2 轮（HEAD `2c51d74`）：**PASS**，无新增严重项。残余一般：若 staging 快照丢失且 blob 集变化，sidecar 内容仍可能不同（未触发不可变冲突用例）；`CONTEXT.md` 用例数已修正为 14。
- 主代理独立门禁（HEAD `2c51d74`，`s9/evidence/b4/root-gate-final.log`）：`s9_dr` 14/0、full-gate **S9 GATE PASS**、drill 8/8 **PASS**。
