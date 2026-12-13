# S9.B1 30 人并发 · 实现证据

- 分支：`s9/b1-concurrency`（从 master 开；未 commit / 未 merge / 未打 tag，收口由主会话做）
- 机器：Cloudy，24 CPU，Linux；release 构建
- 连接参数：`CRM_READ_POOL=4`（默认）、`CRM_BUSY_TIMEOUT_MS=5000`（默认）、`CRM_BUSY_RETRIES=7`（默认）、`CRM_BUSY_BACKOFF_MS=20`（默认，指数退避 20/40/80/160/320/640/1280ms ≈2.54s 有界窗口）、`CRM_WAL_AUTOCHECKPOINT=10000`（state 与压测脚本默认一致，见 §5.1 A/B）

## 1. 改了什么

| 文件 | 改动 | 行数 |
|---|---|---|
| `server/src/state.rs` | 读池 + 有界写锁 + PRAGMA；`with_limits` 供测试构造小预算 | +182/-1 |
| `server/src/http.rs` | `lock()` 改 `ApiResult`；新增 `read()`；22 个只读 handler 走读池；写 handler `?` 传播 | +60/-60 |
| `server/src/bootstrap.rs` | 未改：`Db::open` 已有 WAL/NORMAL/FK，`busy_timeout` 统一在 `ServerState` 对写连接与读连接补，避免超白名单 | 0 |
| `migrations/0006_perf_indexes.{sql,down.sql}` | 2 个偏序/表达式索引，可逆 | +15 |
| `core/src/store/mod.rs` | `MIGRATIONS` 追加 0006 一项（版本变 5） | +5 |
| `core/src/foundation.rs` | `ErrorCode::Busy`（503，`DB_BUSY`） | +3 |
| `scripts/s9_load.sh` | 30 VU 压测脚本（bash + 内嵌 python3 stdlib），含 `--self-test-failure` | +472 |
| `server/tests/s9_b1_concurrency.rs` | 5 个定向用例 | +304 |
| `core/src/profile.rs`、4 个既有测试 | 迁移版本期望值跟随 `MIGRATIONS.len()`（见白名单例外） | +10/-8 |

关键行为：

- **写串行**：唯一写连接 `Arc<Mutex<Db>>`；`write()` 用 `try_lock` + 指数退避，超 `CRM_BUSY_RETRIES` 返回 503 `DB_BUSY`（`details.code="db_busy"`、`details.retries/backoff_ms`）。写连接 `wal_autocheckpoint` 走 env（默认 10000 页≈40MB，与 `Db::open` 一致，见 §5.1）。
- **读并发**：同一路径 + 同一 key 开 `CRM_READ_POOL` 个只读连接（`PRAGMA query_only=ON`），`read()` 轮询；池全忙时排队等连接（读不消耗写锁预算、不 503）。读池用 `tokio::sync::Mutex`、`read()` 为 async（避免在 async handler 内阻塞 tokio 线程），22 个只读 handler `.await`；无路径内存库或开连接失败时优雅退化为写连接。
- **PRAGMA**：写/读连接统一 `busy_timeout`、`journal_mode=WAL`、`synchronous=NORMAL`、`foreign_keys=ON`。
- 未改业务语义/权限/审计/同步协议；未新增 Cargo 依赖。

## 2. 索引与 EXPLAIN QUERY PLAN

在 `0001_init.sql` 全量建表的临时 SQLite 上执行（10k account 规模由压测库实测）：

```
BEFORE list:   SCAN account USING INDEX ix_account_status + USE TEMP B-TREE FOR ORDER BY
BEFORE search: SCAN account USING INDEX ix_account_status + USE TEMP B-TREE FOR ORDER BY
AFTER  list:   SCAN account USING INDEX ix_account_live_updated
AFTER  search: SCAN account USING INDEX ix_account_activity_order
```

- `ix_account_live_updated ON account(updated_at DESC) WHERE deleted_at IS NULL`：列表 `ORDER BY updated_at DESC LIMIT 200` 消排序。
- `ix_account_activity_order ON account(COALESCE(last_activity_at, updated_at) DESC) WHERE deleted_at IS NULL`：搜索 `ORDER BY COALESCE(...) DESC LIMIT 50` 消排序。
- `change_log.seq` 是 `INTEGER PRIMARY KEY`（rowid 别名），pull `WHERE seq>? ORDER BY seq` 无需新索引；`contact(account_id)`、`opportunity(account_id)` 0001 已建，未重复添加。

## 3. 测试计数

```bash
cargo test -p crm-server --test s9_b1_concurrency   # 5 passed; 0 failed
cargo test --workspace                              # 全部 suite 0 failed
cargo fmt --all --check                             # OK
```

定向用例（全绿）：

| 用例 | 断言 |
|---|---|
| `s9_b1_wal_and_busy_timeout` | WAL / synchronous=NORMAL / FK=ON / busy_timeout=5000 实际生效；读池 >1 且 `query_only=1` |
| `s9_b1_concurrent_write_no_lost_update` | 5 行并发各成功且 `row_version=2`；同一行同 base 版本 4 并发 = 1 个 200 + 3 个 409 |
| `s9_b1_read_pool_parallel` | 持有一个读 guard 仍可取第二个；8 并发 GET 全 200 无 5xx |
| `s9_b1_busy_retry_bounded` | 写锁被占超预算 → `ApiError` 响应 503 `DB_BUSY` + details.code=db_busy；预算内释放后重试拿到写锁；HTTP PATCH 在锁释放后 200 |
| `s9_b1_load_report_guard` | `--self-test-failure` exit 非 0，JSON `status=failed` 且 failures 非空 |

## 4. 1 分钟 smoke（实测，非满 30 分钟）

命令：

```bash
bash scripts/s9_load.sh --minutes 1 --out deliverables/evidence/s9-load-smoke.json
```

- 造数：10k 客户 / 30k 联系人 / 30k 商机 / 200k 活动（`crm-seed`，33.85s）
- 1 admin + 29 独立业务用户（真实独立 access/refresh token；登录 + 改密流程）
- 闭环负载模型：30 VU，混合 list/search/save(PATCH+`expected_row_version`)/push(upsert)/pull，VU 思考时间 200–500ms（模拟真实销售节奏，不计入端点延迟）；每 VU 更新自己预分配的客户并在结束后校验 `row_version` 增量
- 时长 60.37s，共 4398 请求，72.85 rps，错误率 0，5xx 0，`SQLITE_BUSY`/死锁 0，`lost_updates` 0，`status=passed`（`environment.wal_autocheckpoint=10000`，读池 4，重试 7×20ms 指数退避）

| 端点 | n | P50 | P95 | P99 | RPS | 错误率 |
|---|---|---|---|---|---|---|
| list | 1376 | 25.46ms | 86.76ms | 1126.48ms | 22.79 | 0 |
| search | 1043 | 86.67ms | 162.85ms | 1172.06ms | 17.28 | 0 |
| save | 889 | 6.28ms | 25.04ms | 1098.83ms | 14.73 | 0 |
| push | 659 | 5.08ms | 16.30ms | 1043.65ms | 10.92 | 0 |
| pull | 431 | 21.95ms | 95.28ms | 1125.12ms | 7.14 | 0 |

门槛：list ≤1500ms / search ≤500ms / save ≤300ms（P95）、错误率 <0.1%、5xx=0、SQLITE_BUSY=0、死锁=0、lost_updates=0 → 全部通过。

## 5. 未测 / 限制 / 差距

### 5.1 第一次 30 分钟正式压测 FAIL（2026-12-14，已定位并修复）

- 实测（`deliverables/evidence/s9-load.json`，修复前）：125,759 请求 / 1800.49s / 69.85 rps；P95 list 156.62ms、search 245.15ms、save 30.48ms、push 30.34ms、pull 164.84ms 全达标；`error_rate=2e-05`、`lost_updates=0`、`deadlocks=0`；但 save 出现 **2 个 503 `DB_BUSY`**（`http_5xx=2`、`sqlite_busy=2`），body 均为 `details:{code:db_busy,retries:5,backoff_ms:5}`，即旧写锁 155ms 预算耗尽。
- 根因：`Db::open` 的 `wal_autocheckpoint=10000`（约 40MB）在 30 用户持续写下约每 40MB 触发一次检查点，`commit()` 持写锁拷贝大量页；本机存储偶发 >155ms 停顿，30 分钟内命中 2 次。不是读池问题。
- 修复（阈值与脚本判定逻辑未动）：
  1. `server/src/state.rs` 写连接新增 `PRAGMA wal_autocheckpoint = N`，`N` 走 `CRM_WAL_AUTOCHECKPOINT`，最终默认 **10000**（约 40MB，与 `Db::open` 一致），读连接不设；
  2. 写锁默认预算改为 `CRM_BUSY_RETRIES=7`、`CRM_BUSY_BACKOFF_MS=20`（≈2.54s，仍有界），503 语义不变；
  3. `scripts/s9_load.sh` 的 `environment` 增加 `wal_autocheckpoint` 便于复现，不触碰 thresholds/evaluate；
  4. 定向用例补 `PRAGMA wal_autocheckpoint=10000` 断言。
- **A/B 实测（gate 用例暴露的新事实）**：state 默认 1000 页时，1 分钟 smoke 连续两次 `save P95=378/405ms`（>300ms）、`search P95=520ms`；同一二进制仅改 `CRM_WAL_AUTOCHECKPOINT=10000` 后 `save P95=25ms`、smoke `passed`。原因：4 个读连接持续持有 WAL 快照，4MB 小检查点频繁触发却难以完成，写提交反复等待，尾巴比大检查点更差。
- 处理（lead 裁定）：**「频繁检查点」假设被 A/B 推翻，默认维持 10000**。`state.rs` 与 `scripts/s9_load.sh` 默认均为 `CRM_WAL_AUTOCHECKPOINT=10000`（env 可覆盖，`environment` 字段可见），因此 1 分钟 smoke 通过；本轮功能性修复是写锁有界预算 2.54s，检查点页数只做可配置化。
- 修复后 1 分钟 smoke 结果见 §4（复跑 30 分钟由主会话执行）。

### 5.2 其余限制

1. **30 分钟正式压测**：第一次 FAIL（见 5.1）；修复后主会话复跑 **PASS**——`deliverables/evidence/s9-load.json`：131,694 请求 / 1800.47s / 73.14 rps / error 0 / 5xx 0 / busy 0 / deadlocks 0 / lost_updates 0；P95 list 89.38ms、search 139.61ms、save 18.81ms、push 17.51ms、pull 88.57ms。
2. **HTTP 端到端超预算 503 无法在“外部持锁”场景复现**：`auth.rs`（不在白名单）在进入 handler 前用无界 `state.db.lock()` 读会话，外部持写锁时请求会先阻塞在 auth。测试用 `state.write()` 超预算错误 + `ApiError→503` 响应映射覆盖；锁释放后的 HTTP 200 已覆盖。若后续要端到端 503，需把 auth 迁到读池（超本单元白名单）。
3. `auth.rs` 每次请求仍短暂占用写连接读会话/用户，读并发在 auth 段仍有轻微串行化；smoke 未出现 5xx，但这是下一步可优化点。
4. 列表/搜索的逐行 `team_path` + 自定义字段查询（N+1）未改（属业务查询层，超白名单）；实测 P95 在门槛内。
5. `crm-perf.rs` 未改（现有口径无需补充）。
6. `core/examples/s2_evidence.rs:117` 仍写死 `MIGRATIONS.len()==2`（S2 遗留示例，不在 `cargo test --workspace` 执行路径，未改，仅记录）。

## 6. 白名单例外（均已获 lead 授权）

| 文件:行 | 改动 | 必要性 |
|---|---|---|
| `core/src/foundation.rs:355-391` | `ErrorCode` +`Busy`、`as_str`/"DB_BUSY"、`http_status`/503（3 行 + 2 分支） | 唯一能在既有 `ApiError::into_response` 下返回 503 `db_busy` 的最小改动；`server/src/error.rs` 不在白名单 |
| `core/src/store/mod.rs:24-54` | `MIGRATIONS` 追加 0006 一项（5 行） | 任务书明确授权；数组下标即 user_version，0006 作为第 5 项 → 5（0005 号段按 0B 预留 B2 附件，文件名与版本号不相等属预期） |
| `core/tests/s2_migration.rs` | `MIGRATIONS.len()` 4→5、`user_version` 3 处 4→5、注释 | 迁移数量/版本期望值，不改断言结构 |
| `core/tests/smoke.rs:8`、`core/tests/s9_profiles.rs:510`、`server/tests/s9_user_admin.rs:1587/1617` | `user_version` 4→5 | 同上；1606 的 down_all→0 未动 |
| `core/tests/s8_backup.rs:115` | `manifest.schema_version` 4→5 | backup manifest 直接读 `PRAGMA user_version` |
| `core/src/profile.rs:1177-1185` | `validate_migrated()` 由硬编码 4 改为 `crate::store::MIGRATIONS.len() as i64` | 旧单用户库迁移后的生产校验；写死 4 会使迁移路径必然失败，跟随数组可避免 B2 再加迁移时再断 |

`deliverables/evidence/s9-load-smoke.json` 由门禁命令生成（非手写）。

## 7. 复现

```bash
cargo test -p crm-server --test s9_b1_concurrency
cargo test --workspace
cargo fmt --all --check
bash scripts/s9_load.sh --minutes 1 --out deliverables/evidence/s9-load-smoke.json
bash scripts/s9_load.sh --self-test-failure --out /tmp/s9-load-selftest.json   # 必须 exit 非 0
```
