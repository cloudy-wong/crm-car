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
running 11 tests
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
test result: ok. 11 passed; 0 failed; 0 ignored

# full-gate
workspace 313 passed / 0 failed
web 30 passed
static ok=true checked=14
verify hard_failures=[] warnings=[]
S9 GATE PASS · b4

# drill
[PASS] local / manifest-mismatch / degraded / bandwidth /
       verify-blobs / corrupt / smoke / onfailure
S9 DR DRILL PASS
```

## 4. 证据落盘

- `s9/evidence/b4/s9_dr-tests-b.log`：11 用例。
- `s9/evidence/b4/full-gate-b.log` 及 `cargo_test.log`/`web_test.log`/`fmt.log`/`static.log`/`verify_report.log`。
- `s9/evidence/b4/drill-local-run.log`：验收命令 `--local`。
- `s9/evidence/b4/drill-all.log`：8 模式全跑。
- `s9/evidence/b4/drill/*.json`：8 个模式报告 + `summary.json`。
- 日志均为本地证据，`*.log` 不提交。

## 5. 环境说明

- 沙箱 `~/.cargo` 只读；构建使用 `CARGO_HOME=/tmp/cargo-home`（临时，不落仓库）。这会影响 README/门禁在受限环境下的复现；正常开发机直接 `cargo` 即可。
- 无 S3/SFTP/MinIO 服务与凭据；所有真实后端项按「未测」记录。
- 未创建计划任务、未合并 master、未打 tag（batch B 待验收）。
