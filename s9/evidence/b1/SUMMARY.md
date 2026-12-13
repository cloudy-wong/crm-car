# S9.B1 30 人并发 · 验收摘要

- 单元：S9.B1（`s9/prompts/units/b1.md`），B1→B4 链第一站
- 基线：tag `s9.a6`（`2294728`）；分支 `s9/b1-concurrency`；合并见 `handoff/b1.md`
- 结论：**PASS**（30 分钟正式压测取证；首跑 FAIL 1 次，退回修复 1 次后通过）
- 关键门槛：列表 P95 ≤1.5s@1 万客户、搜索 ≤500ms、保存 ≤300ms、错误率 <0.1%、无 5xx/死锁/丢更新

## 1. 交付

| 项 | 内容 |
|---|---|
| 连接层 | 单写连接 + 4 读连接池（`CRM_READ_POOL`，`query_only=1`）；WAL / `synchronous=NORMAL` / `foreign_keys=ON` / `busy_timeout=5000ms`（均可 env 覆盖） |
| 写锁 | `try_lock` + 指数退避，默认 7 次 × 20ms 基数（≈2.54s 有界窗口）；超界 503 `DB_BUSY`（`details.code=db_busy`） |
| 索引 | 迁移 `0006_perf_indexes`：`account(updated_at DESC)`、`account(COALESCE(last_activity_at,updated_at) DESC)` 两个偏序索引；EXPLAIN 实测消 TEMP B-TREE；可逆 |
| 压测 | `scripts/s9_load.sh`：release server + 10k/30k/30k/200k 造数 + 29 业务用户 + 1 admin，30 分钟混合 list/search/save/push/pull；同一 `evaluate()` 判定，`--self-test-failure` 防伪绿 |
| 测试 | `server/tests/s9_b1_concurrency.rs` 5 例（WAL/busy_timeout、并发无丢更新、读池并行、锁预算 503、压测反例） |

## 2. 30 分钟正式压测（最终，`deliverables/evidence/s9-load.json`）

- 环境：`CRM_READ_POOL=4`、`CRM_BUSY_TIMEOUT_MS=5000`、`CRM_BUSY_RETRIES=7`、`CRM_BUSY_BACKOFF_MS=20`、`CRM_WAL_AUTOCHECKPOINT=10000`
- 规模：30 VU（29 业务 + 1 admin）；10k 客户 / 30k 联系人 / 30k 商机 / 200k 活动（造数 110.27s）
- 总量：131,694 请求 / 1800.47s / **73.14 rps** / `error_rate=0` / `http_5xx=0` / `sqlite_busy=0` / `deadlocks=0` / `lost_updates=0` / `status=passed`

| 端点 | n | P50 | P95 | P99 | 门槛（P95） |
|---|---:|---:|---:|---:|---:|
| list | 40,256 | 25.10ms | **89.38ms** | 1106.39ms | ≤1500ms |
| search | 33,641 | 82.39ms | **139.61ms** | 1167.27ms | ≤500ms |
| save | 25,158 | 5.34ms | **18.81ms** | 1080.44ms | ≤300ms |
| push | 19,249 | 4.38ms | **17.51ms** | 1075.79ms | — |
| pull | 13,390 | 20.79ms | **88.57ms** | 1100.68ms | — |

## 3. 首跑 FAIL 与修复（不抹证据）

- 首跑（旧预算 5×5ms）：125,759 请求 / 1800.49s / 69.85 rps；P95 全达标，但 save 出现 **2 个 503 `DB_BUSY`**（`http_5xx=2`、`sqlite_busy=2`），按“无 5xx”判 FAIL。
- 定位：写锁 155ms 预算太短，30 用户持续写下的 WAL 检查点/存储停顿偶发超过预算；非读池问题。
- 修复：写锁预算改 7 次 × 20ms（≈2.54s，仍有界，503 语义与小预算用例不变）；`wal_autocheckpoint` 可配化，默认维持 10000（A/B 证明 1000 页 + 4 长读连接尾巴更大，见 `IMPL.md` §5.1）。
- 复跑：上表 PASS；两次均用同一脚本、同一阈值，未改判定逻辑。

## 4. 测试与门禁

```text
cargo test -p crm-server --test s9_b1_concurrency   # 5 passed / 0 failed
cargo test --workspace                              # exit 0（0 failed，263 passed）
pnpm --dir web test                                 # 30 passed / 0 failed
cargo fmt --all --check                             # exit 0
python3 scripts/static_check.py --repo .            # ok=true
python3 kit/scripts/verify.py --selftest            # exit 0
python3 kit/scripts/verify.py --report ... --repo . # exit 0，硬错误 0
bash s9/scripts/full-gate.sh b1 --skip-desktop      # S9 GATE PASS
```

日志（gitignore）：`s9/evidence/b1/*.log`。

## 5. 证据

- `deliverables/evidence/s9-load.json`（30 分钟最终实测）
- `deliverables/evidence/s9-load-smoke.json`（1 分钟 smoke，含 A/B 前口径）
- `s9/evidence/b1/{IMPL,REVIEW,SUMMARY,CONTEXT}.md` + 门禁日志
- `s9/handoff/b1.md`

## 6. 未测 / 边界

- `auth.rs`（白名单外）每请求仍用无界写锁读会话，读并发在鉴权段轻微串行；smoke/30min 未出现 5xx，但属下一步优化点。
- 外部持写锁时的 HTTP 端到端 503 未测；用 `state.write()` 超预算→503 映射 + 锁释放后 200 覆盖。
- 读池固定 4、启动后不可调；`CRM_READ_POOL=0` 退化为写连接。
- P99 约 1.1s（偶发检查点/存储停顿），门槛按 P95，不作为失败项；30 分钟窗口内无 5xx。
- push 的丢更新未单独核验（只核验 save 的 `row_version` 增量）；`lost_updates=0` 覆盖 save 路径。
- `core/examples/s2_evidence.rs:117` 仍写死 `MIGRATIONS.len()==2`（既有示例，不在测试路径）。
