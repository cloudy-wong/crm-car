# S9.B4 batch B 施工上下文（CONTEXT）

> 分支 `s9/b4-dr`，batch A `bc9f9ef`。本文件记录实际命令与失败/重试，不记录密钥/identity。

## 1. 命令清单（按执行顺序）

```bash
git log --oneline -3 && git status
cat s9/prompts/units/b4.md s9/prompts/units/chain-b1-b4.md s9/STATE.md s9/EXECUTION-CONTRACT.md
cat s9/design/dr.md s9/evidence/b4/IMPL-A.md
# 代码阅读：dr/*.rs、crm-dr.rs、http.rs、state.rs、backup.rs、tests、full-gate.sh、perf.sh
cargo check -p crm-server --bins
cargo test -p crm-server --test s9_dr --no-run
cargo test -p crm-server --test s9_dr
cargo fmt --all
cargo build -p crm-server --bin crm-dr
bash scripts/s9_dr_drill.sh --local --manifest-mismatch --degraded --bandwidth \
     --verify-blobs --corrupt --smoke --onfailure
bash scripts/s9_dr_drill.sh --local
bash s9/scripts/full-gate.sh b4 --skip-desktop
```

## 2. 失败与重试记录

| # | 现象 | 处理 |
|---|---|---|
| F1 | `cargo check` 失败：`failed to unpack itertools v0.13.0: Read-only file system`（`~/.cargo` 只读、registry 缺解包目录） | 把 `~/.cargo/registry` 复制到可写 `/tmp/cargo-home`，所有 cargo 命令加 `CARGO_HOME=/tmp/cargo-home`；仓库无改动 |
| F2 | 编译错误：`drill.rs` 中 `hash` moved 后又借用（storage_key format） | `content_hash: hash.clone()` |
| F3 | 测试编译错误：`DrStatus` 未导入 | `use crm_server::dr::DrStatus;` |
| F4 | `s9_dr_status_endpoint` 断言取错层级（真实错误体是 `{error, message, details}`，`error` 为错误码字符串） | 改为 `body["details"]["reason"]`、`body["error"]=="DENIED"` |
| F5 | `s9_dr_stale_levels` 31min 期望 warn 实得 critical | 复核 §3.10：告警阈值（30/60min）与 RPO breach 口径独立；`view` 不再让 breach 强制 critical，breach 先以 warn 暴露，>60min critical；测试改为 1000s→breach+warn |
| F6 | `s9_dr_restore_failures`：第二次 `build_archive` 撞已存在的 `snapshot.db` | snapshot 文件名加 pid+nanos 唯一化 |
| F7 | 首次实现把 `--missing` 只校验长度 | 改为同时复核 sha256；补 CLI 契约用例 |
| F8 | 全量门禁首轮在没有 CLI 用例/verify 断言时 PASS；补用例后复跑 | 最终 `full-gate.sh b4` PASS，workspace 313/0 |

## 3. 关键实测输出

```text
# cargo test -p crm-server --test s9_dr
running 14 tests
s9_dr_put_if_absent_conflict ... ok
s9_dr_archive_encrypted ... ok
s9_dr_retention_gfs ... ok
s9_dr_status_no_audit_spam ... ok
s9_dr_retry_backoff_no_dup ... ok
s9_dr_failure_keeps_old_snapshot ... ok
s9_dr_restore_drill_local ... ok
s9_dr_status_endpoint ... ok
s9_dr_stale_levels ... ok
s9_dr_restore_failures ... ok
s9_dr_cli_contract ... ok
test result: ok. 14 passed; 0 failed; 0 ignored

# full-gate
workspace 316 passed / 0 failed
web 30 passed
static ok=true checked=14
verify hard_failures=[] warnings=[]
S9 GATE PASS · b4

# drill
[PASS] local / manifest-mismatch / degraded / bandwidth /
       verify-blobs / corrupt / smoke / onfailure
S9 DR DRILL PASS
```

## 3.1 verifier 退回修复轮（第二轮）

| # | 现象 | 处理 |
|---|---|---|
| V1 | verifier F1 疑似误判 retention 升序 | 核对为降序（最新优先），不改方向；加注释并强化 GFS 断言（最新 30 daily/12 月档、第 31/13 不保留、fresh daily 跑 prune 后仍在） |
| V2 | F2 随机 `Ulid` 导致 sidecar 重跑 `E_DR_IMMUTABLE` | archive_id 确定性派生；`put_retry` Created/ExistsSame 均成功；skipped 时补传本地 sidecar；新增故障注入回归用例 |
| V3 | F3 at_risk 后永不 breach | `view` 改为 stale>990s 无条件 breach，未超阈值保留 at_risk；补用例 |
| V4 | F4 fmt 失败、SUMMARY 与 HEAD 不一致 | `cargo fmt --all`；用 `CARGO_HOME=$PWD/target/cargo-home` 在修复后重跑 full-gate，日志在提交后复跑 |
| V5 | F5 recover/blob_pending 禁 prune/MinIO 假用例/flock | 新增 `recover` 子命令与往返测试；blob_pending 跳过 prune + 断言；MinIO 文档改为如实未测；新增 flock 用例 |
| V6 | 测试编译：`Datelike` 未导入、月度日期用 31 天近似导致不足 13 个 | 导入 `Datelike`；月度档改用 `Months::new(m)` 生成真正每月 1 日 |

定向测试：**14 passed / 0 failed**；全量门禁：workspace **316/0**、web 30、fmt/static/verify 全 0、`S9 GATE PASS`；drill 8/8 PASS。
说明：本节日志均由修复后的工作树/HEAD 复跑生成；SUMMARY 中的数字与最终 HEAD 一致。

## 4. 证据落盘

- `s9/evidence/b4/s9_dr-tests-b.log`：14 用例（6 条必测 + 8 条 batch B/修复新增与强化）。
- `s9/evidence/b4/full-gate-b.log` 及 `cargo_test.log`/`web_test.log`/`fmt.log`/`static.log`/`verify_report.log`。
- `s9/evidence/b4/drill-local-run.log`：验收命令 `--local`。
- `s9/evidence/b4/drill-all.log`：8 模式全跑。
- `s9/evidence/b4/drill/*.json`：8 个模式报告 + `summary.json`。
- 日志均为本地证据，`*.log` 不提交。

## 5. 环境说明

- 沙箱 `~/.cargo` 只读；构建使用仓库内 `CARGO_HOME=$PWD/target/cargo-home`（git 忽略，1.1GB），主代理收口门禁亦用同一路径复跑。正常开发机直接 `cargo` 即可。
- 无 S3/SFTP/MinIO 服务与凭据；所有真实后端项按「未测」记录。
- 本单元不创建 S9.12 计划任务；merge/tag 由主代理在独立验收 PASS 后执行（见 `REVIEW.md` §5）。
