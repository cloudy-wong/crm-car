# S9.B4 容灾实现（batch B）验收摘要

> 分支：`s9/b4-dr`；batch A 基线：`bc9f9ef`（tag `s9.b3`）；本批只做恢复/监控/演练/MinIO 文档，不重写 batch A。
> 结论：**PASS**（11 个 `s9_dr` 用例 + 8 个演练模式 + 全量门禁；真实 S3/SFTP 等无凭据项如实标未测）。

## 1. 改动文件（均在白名单内）

| 文件 | 内容 |
|---|---|
| `server/src/dr/restore.rs`（新） | 8 段恢复 S1–S8、失败不产生目标库、`dr-restore-report.json`、`.dr-restored`、`verify --identity` 双层校验、缺失 blob 清单、远端 blob 逐 hash 复核 |
| `server/src/dr/drill.rs`（新） | `crm-dr drill --local` 及 8 个演练模式（local/manifest-mismatch/degraded/bandwidth/verify-blobs/corrupt/smoke/onfailure） |
| `server/src/dr/mod.rs` | 注册 `restore`/`drill` |
| `server/src/dr/status.rs` | `rpo_state` breach 口径（>15min+T）、连续失败/空间<20%/密文校验失败/drain 分级、容量字段 |
| `server/src/dr/run.rs` | 状态写容量/可用空间、密文校验失败标记、journald `dr.alert`、webhook 失败不阻断 |
| `server/src/state.rs` | `DrSettings`（dr.toml/instance/data/staging，`CRM_DR_*` 覆盖）；无迁移 |
| `server/src/http.rs` | `GET /admin/dr/status`、`POST /admin/dr/run`（admin-only、原子请求文件、409） |
| `server/src/bin/crm-dr.rs` | `restore`/`verify` 走新模块；`blob-fetch --missing` 复核 sha；新增 `drill` 子命令 |
| `server/tests/s9_dr.rs` | 新增 5 个 batch B 用例（含 CLI 契约），与 batch A 6 个合计 11 个 |
| `scripts/s9_dr_drill.sh`（新，可执行） | 本地演练入口；0=PASS，非 0=FAIL；临时密钥/目录由 drill 自建并清理 |
| `s9/design/dr-minio-deploy.md`（新） | 单节点 MinIO B 档部署（故障域/TLS/桶/IAM/容量/告警/验证命令/未测） |
| `s9/evidence/b4/**` | 本摘要、REVIEW、CONTEXT、`drill/*.json` |

未改：`migrations/`、`requirements/`、根 `docs/`、`deliverables/`、`web/`、`scripts/systemd/`、`Cargo.toml`（batch A 已加 age/object_store/ssh2/tar，本批未新增依赖）。

## 2. 七条验收用例（实测）

| # | 用例 / 命令 | 结果 | 证据 |
|---|---|---|---|
| 1 | `cargo test -p crm-server --test s9_dr s9_dr_restore_drill_local`（backup→archive→restore→清单全等；8 段齐全；总时长 ≤44min 断言；恢复库 0600；`.dr-restored`；无明文临时文件） | **PASS** | `s9/evidence/b4/s9_dr-tests-b.log` |
| 2 | `cargo test -p crm-server --test s9_dr s9_dr_status_endpoint`（admin 200/无密钥；非 admin 403 `DENIED`+`E_DR_FORBIDDEN` 且不泄露；缺 404；损坏 500；未配置 422；`POST /run` 202/重复 409） | **PASS** | 同上 |
| 3 | `cargo test -p crm-server --test s9_dr s9_dr_stale_levels`（>30min warn、>60min critical；连续 3 次失败 critical；空间 <20% critical；密文校验失败/drain 分级；RPO breach 在 >15min+90s=990s） | **PASS** | 同上 |
| 4 | `cargo test -p crm-server --test s9_dr s9_dr_restore_failures`（错误 identity→`E_DR_DECRYPT`；M 不符→`E_DR_KEY_MISMATCH`；instance 不符→`E_DR_INSTANCE_MISMATCH`；截断→`E_DR_TRUNCATED`/`E_DR_DECRYPT`；目标存在拒绝且不覆盖；均不产生恢复库） | **PASS** | 同上 |
| 5 | `cargo test -p crm-server --test s9_dr s9_dr_cli_contract`（无 identity exit 2 `E_DR_IDENTITY_REQUIRED`；截断归档 `E_DR_TRUNCATED`；`blob-fetch --missing` 缺报告 exit 2 / 有报告按 missing 补传并复核） | **PASS** | 同上 |
| 6 | `bash scripts/s9_dr_drill.sh --local --manifest-mismatch --degraded --bandwidth --verify-blobs --corrupt --smoke --onfailure` | **PASS（8/8 模式）** | `s9/evidence/b4/drill/*.json`：`drill-local.json`、`manifest-mismatch.json`、`degraded.json`、`bandwidth.json`、`verify-blobs.json`、`corrupt.json`、`smoke.json`、`onfailure.json`、`summary.json` |
| 7 | 全量门禁：`cargo test --workspace`、`pnpm --dir web test`、`cargo fmt --all --check`、`bash s9/scripts/full-gate.sh b4 --skip-desktop`、`bash scripts/s9_dr_drill.sh --local` | **PASS**：workspace **313 passed / 0 failed**；web **30 passed**；static `ok=true checked=14`；verify 硬错误 0、warnings 0；drill PASS | `s9/evidence/b4/full-gate-b.log`、`cargo_test.log`、`web_test.log`、`fmt.log`、`static.log`、`verify_report.log`、`drill-local-run.log` |

定向测试汇总：`11 passed; 0 failed; finished in ~13s`。

## 3. 演练模式实测（`drill/*.json`）

| 模式 | 关键结果 |
|---|---|
| `local` | 8 段 S1–S8 全 ok；总耗时远低于 44min 预算；目标库 `mode=600`；`.dr-restored` 存在；`plaintext_temp_files=[]` |
| `manifest-mismatch` | 篡改 audit_seq/行数后清单必不相等（`verify_failed=true`）；已存在目标拒绝（`E_DR_RESTORE_EXISTS`）且内容不变 |
| `degraded` | 核心 DB 恢复成功、`startup_blocked=false`；缺 1 个引用 blob 写入报告 |
| `bandwidth` | 默认 100Mbps 计算得 `degraded_full_blob`、`claim_rto_met=false`；阈值 242.42Mbps（十进制 GB 口径，与 §3.8 一致） |
| `verify-blobs` | sidecar 引用集 2/2 全部 hash 匹配 |
| `corrupt` | 截断/尾块翻转均 `E_DR_*`、无恢复库；隔离副本保留、不删除、计数 2、告警行 |
| `smoke` | user_version/表数/audit_seq/change_log_seq 与清单一致 |
| `onfailure` | 模拟 unit/exit=4/`crm-dr-alert@...`/journald `dr.alert`（`real_systemd=false`） |

## 4. 覆盖映射（设计 §7）

- **恢复/RTO**：DR-23/24/25/26/27/28/29/31/43/44（用例 1/4/6）。
- **端点/状态**：DR-32/33/34/35/36/37（用例 2/3）。
- **监控/RPO**：`rpo_state` 首个失败 at_risk、>990s breach；连续 3 次失败 critical；空间<20%、密文校验失败、drain>900/1800 分级（用例 3 + `status.rs`）。
- **凭据/CLI**：无 identity exit 2；identity 错误 `E_DR_DECRYPT`；`--missing` 补传（用例 4/5）。
- **MinIO 部署**：`s9/design/dr-minio-deploy.md` 覆盖 §3.4 全部条目，验证命令逐条列出。

## 5. 未测（如实，不宣称通过）

1. **真实 S3/MinIO、SFTP 往返**：无 endpoint/凭据/服务；仅内存后端语义用例与编译通过。
2. **真实 200GB 附件恢复与带宽**：`bandwidth` 为公式核算；无真实链路，未宣称 242.42Mbps 实测达标。
3. **真实 systemd `OnFailure`**：本地模拟 unit/退出码/journald；无真实主机。
4. **生产库 E19 `action=restore`**：本批只写旁路 JSON/`.dr-restored`；未接生产审计（避免改恢复库 audit_seq；按要求标未测）。
5. **S3 TLS CA 注入/证书校验、SFTP host key/rename 竞态、MinIO IAM 策略生效**：无真实后端。
6. **webhook HMAC**：仅 http:// 明文 POST、5s 超时、失败记录；设计要求的 HMAC 未实现（风险见 REVIEW）。
7. **Web admin 横幅轮询**：`web/` 不在本批白名单，未做；仅 HTTP 端点。

## 6. 门禁命令与退出码

```bash
cargo test -p crm-server --test s9_dr        # exit 0，11 passed
cargo test --workspace                       # exit 0，313 passed / 0 failed
pnpm --dir web test                          # exit 0，30 passed
cargo fmt --all --check                      # exit 0
bash s9/scripts/full-gate.sh b4 --skip-desktop  # exit 0（S9 GATE PASS）
bash scripts/s9_dr_drill.sh --local          # exit 0（S9 DR DRILL PASS）
```
