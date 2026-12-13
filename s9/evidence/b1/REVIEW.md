# S9.B1 独立验收（verifier，fresh context）

- 分支：`s9/b1-concurrency`（未 commit / 未 merge / 未打 tag，由主会话收口）
- 验收方式：只读 diff + 亲自复跑门禁；不读全仓、不改文件
- 结论：**VERDICT: PASS**（30 分钟正式压测当时未跑，列为主会话验收项）

## 1. 逐条结论

| # | 检查 | 结果 | 证据摘要 |
|---|---|---|---|
| 1 | 白名单 | PASS | 仅授权 10 改 + 5 新；`requirements/`、`specs/`、`web/`、`desktop/`、`Cargo.toml` 零改动；`git status` 无临时库/大日志/密钥 |
| 2 | 写串行/丢更新 | PASS | 唯一 `Arc<Mutex<Db>>`；22 个只读 handler 走读池；读连接 `query_only=1`；5 行并发各 `row_version=2`；同行同版本 4 并发 = 1×200 + 3×409 |
| 3 | 重试语义 | PASS | `write()` 5 次指数退避（5/10/20/40/80ms≈155ms）后 503 `DB_BUSY`，非无限自旋；预算内锁释放后 HTTP 200 |
| 4 | PRAGMA | PASS | 用例查实际值：`journal_mode=wal`、`synchronous=1`、`foreign_keys=1`、`busy_timeout=5000`、读连接 `query_only=1` |
| 5 | 迁移 0006 | PASS | 只增 2 个偏序/表达式索引，down 反向 DROP + `user_version=4`；不碰 E04/E18/E19/E22/change_log；`s2` down_all 路径全绿 |
| 6 | 压测防伪绿 | PASS | `evaluate()` 为唯一判定函数；`--self-test-failure` exit=1、`status=failed`、failures 8 条；JSON 含每端点 count/P50/P95/P99/RPS/error_rate/status_codes + 顶层 http_5xx/sqlite_busy/deadlocks/lost_updates/thresholds；guard 用例真调脚本 |
| 7 | 口径（1 分钟 smoke） | PASS | list P95 122.68ms、search 173.41ms、save 31.63ms；error 0、5xx 0、busy 0、lost 0；30 VU / 60.5s / 73.01 rps |
| 8 | 回归 | PASS | 见下 §2 |
| 9 | 可维护性风险 | 非阻断 | 见下 §3 |

## 2. verifier 亲自复跑

```text
cargo test -p crm-server --test s9_b1_concurrency   # 5 passed / 0 failed
cargo test --workspace                              # 53 suites, 263 passed / 0 failed (exit 0)
cargo fmt --all --check                             # exit 0
python3 scripts/static_check.py --repo .            # exit 0
pnpm --dir web test                                 # exit 0
bash scripts/s9_load.sh --self-test-failure         # exit 1（预期：反例必须非 0）
```

## 3. 非阻断风险 / 未测

- `details.code="db_busy"` 小写与顶层 `error="DB_BUSY"` 大小写口径不一致（不影响识别）。
- `read()` 读池全忙时无界 `lock()` 排队（`state.rs:134`）；`std::thread::sleep` 在 async handler 内（`state.rs:110`）。
- `auth.rs`（白名单外）在进入 handler 前仍无界占用写连接读会话/用户，读并发在 auth 段有轻微串行化；外部持写锁时的端到端 503 未测，测试用 `state.write()` 错误→503 映射覆盖。
- 读池默认 4 且启动后不可调；`CRM_READ_POOL=0` 会退化为写连接。
- `core/examples/s2_evidence.rs:117` 仍写死 `MIGRATIONS.len()==2`（既有示例，不在 `cargo test` 执行路径）。
- push 的丢更新未在 smoke 中单独核验（只核验 save 的 `row_version` 增量）。
- 30 分钟正式压测、>4 并发读池耗尽行为：当时未测；30 分钟结果见 `SUMMARY.md` / `deliverables/evidence/s9-load.json`。
