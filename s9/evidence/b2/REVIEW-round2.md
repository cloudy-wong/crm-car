# S9.B2 附件服务端/协议 — 第 2 轮独立复验（verifier，fresh context）

- 分支：`s9/b2-attachments`（`git status`：14 改 + 4 未跟踪；**未 commit / merge / tag**）
- 复验范围：第 1 轮 `REVIEW.md` F1–F10 + `impl-notes.md` §7 修复记录 + 本轮 `git diff`/新增文件
- 纪律：**未改业务代码/测试/迁移**；只新增本文件；测试全部由本 verifier 亲自在本机复跑
- 基线：第 1 轮 15 用例 → 本轮 `s9_attachments` **24 用例**（9 条退回修复用例）
- **结论：PASS**（F1 已闭合；F2/F3/F4/F5/F7/F8 均已落地且有真断言；无新的严重问题）

---

## 1. verifier 亲自复跑（本机实测，非引用实现者日志）

| # | 命令 | 结果 |
|---|---|---|
| 1 | `cargo test -p crm-server --test s9_attachments` | **24 passed; 0 failed**（26.19s，exit 0；24 条用例名全部实跑，见下） |
| 2 | `cargo test -p crm-server --test s7_extensions_api` | **5 passed; 0 failed**（12.97s，exit 0） |
| 3 | `cargo test -p crm-server --test s9_user_admin` | **21 passed; 0 failed**（29.49s，exit 0） |
| 4 | `cargo test --workspace --no-fail-fast` | **exit 0；全部 suite 0 failed**；合计 **287 passed / 0 failed / 0 ignored**（含 s9_attachments 24、s7_extensions_api 5、s9_user_admin 21、s9_b1_concurrency 5、s2_migration 3…；doc-tests 0） |
| 5 | `cargo fmt --all --check` | **exit 0** |
| 6 | `python3 scripts/static_check.py --repo .` | **`ok=true`, `checked=14`, `failures=[]`**（R-002 写入链等 14 项全过） |

交叉校验：B1 收口 263 + 本轮新增 24 = **287**，与 workspace 总数一致，说明没有 suite 被跳过/摘除。
`server/tests/s9_attachments.rs` 无 `#[ignore]`、无 `todo!/unimplemented!`；24 条均为真实请求 + DB/字节断言。

未跑（与第 1 轮同口径，非本单元范围）：`pnpm --dir web test`（B2 未改 `web/`）、`s9/scripts/full-gate.sh`（主会话收口跑）。

---

## 2. F1（严重，旧 `/blob` 绕过）逐条核验：**已闭合**

| 子项 | 代码路径（实测行号） | 测试断言（实测行号） | 结论 |
|---|---|---|---|
| rep `POST /blob` + `is_internal=1` → 403，且 **0 E15 / 0 文件** | `http.rs:1698` 先 `legacy_gate_upload`，再才 `store::upload_attachment`（`:1710-1725`）；`attachments.rs:261-289 legacy_authorize` 先 `require_internal`（`:230-239`，`internal_allowed = actor.is_admin()`） | `s9_attachments.rs:2020` 用例 (1)：403 + reason=`E_INTERNAL_ATTACHMENT` + `COUNT(attachment WHERE content_hash)=0`（`:2055`）+ `walk_files(blob)==before`（`:2058-2064`）+ E19 denied 含 ip（`:2066-2076`） | **PASS** |
| manager/director 读 internal → 403 + denied | `legacy_gate_download`（`attachments.rs:345-407`）→ `legacy_authorize`（`require_internal` 先于 scope/module）；失败 `legacy_denied` 写 denied（`:291-316`） | 用例 (3)：manager/director 均 403 `E_INTERNAL_ATTACHMENT`（`:2110`），denied 审计 ≥2（`:2119-2130`） | **PASS** |
| admin 读 internal → 200 + E19 **success**（先审计后出字节） | `http.rs:1757-1760`：`legacy_gate_download` → `legacy_audit_export`（`attachments.rs:446-475`）→ 最后才 `store::download_attachment` | 用例 (4)：200、字节一致、E19 export success 且含 `bytes/content_hash`（`:2132-2155`） | **PASS** |
| 普通 v0 跨 scope 下载 → 403 `E_SCOPE` + denied | `legacy_authorize` 的 `parent_for`+`rules::scope_allows`（`attachments.rs:272-287`） | 用例 (5)：rep 读他人普通 403 `E_SCOPE` + denied（`:2162-2176`） | **PASS** |
| rep 本人普通附件 → 200（ATT-44） | 同上，scope 通过 | 用例 (6)：200 + 字节一致（`:2178-2200`） | **PASS** |
| E19 denied 含 `ip` | `legacy_denied` 固定写 `{"ip": ip,"reason":…}`（`attachments.rs:307-315`）；`http.rs:1697/1756` 取同一 `audit_ip` | 用例 (1) 直接断言 `json_extract(field_changes,'$.ip')=203.0.113.55`（`:2070-2075`）；新端点 denied 含 ip 由 `s9_att2_unauthorized_403_audit:1188-1191` 覆盖 | **PASS** |

补充：`post /blob` 的 multipart 解析（含 `is_internal`）在门禁之前完成，门禁**在写库/落盘之前**执行，故被拒不会产生任何行/文件（代码顺序可证）。旧路由 live 性由 `s7_extensions_api:5 passed`（其中 `test_s7_blob_api_dedupe_and_internal_denied`）独立证明，非口头声明。

---

## 3. F2–F8 修复核验（是否落地 + 是否真断言）

| 项 | 代码落点（实测） | 测试真断言（实测） | 结论 |
|---|---|---|---|
| **F2** complete 审计失败 reason | `attachments.rs:1810-1813` 注入 `details.reason=E_AUDIT_UNAVAILABLE`；`:1848-1858` Err 分支特判保留，不再被 `E_SESSION_STATE` 覆盖 | `s9_att2_complete_audit_fail_closed:2203`：注入 audit 触发器 → 500 且 reason 精确等于 `E_AUDIT_UNAVAILABLE`（`:2246`）、E15 计数 0、移除触发器后重试 201 且出现 E19 success | **PASS** |
| **F3** GC 单事务 + 会话审计 | `gc` `attachments.rs:2703`；候选逐条 `tx`：`deleting`→删文件→`purged`→`storage_usage`→E19→commit（`:2763-2809`）；删文件失败 `drop(tx)` 回滚保留 `complete`（`remove_key` 对 NotFound 幂等，`:656-664`）；过期会话同样单事务并写 `blob_upload/delete/expired` E19（`:2813-2848`） | `s9_att2_gc_keeps_referenced`：purged=1、文件消失、ref 墓碑保留、审计保留、其它引用仍 200；过期会话 `state='expired'` 且审计 `entity_type='blob_upload'/action=delete/reason=expired` 恰 1 条（`:1621-1627`）。崩溃窗口为代码级核验（未注入） | **PASS** |
| **F4** `storage_usage == SUM(live blob)` | `complete` 非 dedup 新 blob 在**同一事务**内 `+size`（`attachments.rs:1663-1668`）；GC 递减 `MAX(0,…)`（`:2791-2794`） | GC 用例 `:1563-1574`：`storage_usage.blob_total == COALESCE(SUM(size_bytes) WHERE purged_at IS NULL)`；dedup 用例 `:766-800` 亦断言计数不重复累加 | **PASS** |
| **F5** 多块 Range | 流式 `ChunkStream` 逻辑本轮未改（`attachments.rs:2063-2094` 附近） | 新增 `s9_att2_range_multi_chunk:2279`：4MiB+5000B 两块，①`bytes=4194300-4194400`（跨块）→206/`Content-Range`/`Content-Length:101`/字节切片；②`bytes=4194304-`（第二块起点）→5000B；③`bytes=4194290-`（跨块末段）→5014B；三者均逐字节比较 | **PASS** |
| **F7** `since=0` 全量快照 | `sync` `attachments.rs:2860`；`since==0` 改为直接查 live `attachment_ref JOIN blob` 并按 scope/internal 逐行裁剪，`next_since=MAX(change_log.seq)`（`:2869-2917`）；`since>0` 仍走 change_log（`:2919+`） | `s9_att2_sync_snapshot_since_zero:2769`：手工造「迁移前 E15+blob+ref、无 change_log」→ `since=0` 恰好 2 条（含存量 ref id）且 `next_since>0`；用该游标再查为空（不重复） | **PASS** |
| **F8** 块 body 超限 422 | `put_chunk` body 改为 `Result<Bytes, BytesRejection>`（`attachments.rs:1124-1140`）映射 422 `E_FILE_TOO_LARGE`；仍然 `http.rs:163-169` 的 `DefaultBodyLimit` 触发 | `s9_att2_chunk_body_limit_422:2378`：5MiB body → **422**（显式 `assert_ne!(status,413)`）reason=`E_FILE_TOO_LARGE`；正常块随后仍 204 | **PASS** |

F6 补充覆盖：新增 `unauthenticated_401`、`session_expired`、`manager_scope`、`epoch_window` 四条 + `legacy_gate` 覆盖 ATT-23/44 与 manager/director 分支；仍未覆盖 ATT-13/21/29/32/49 等纯边界（第 1 轮即判不单独阻断，见 §6）。

---

## 4. 回归 / 断言弱化 / 假绿检查

- **无弱化旧断言**：`git diff` 的测试改动只有 5 个文件的迁移版本/表数（`user_version 5→6`、表数 `38→44`、manifest schema 5→6、profiles/smoke 同步），没有删除或放宽任何业务断言。
- **新用例是真断言**：24 条全部走真实 `Router`（`oneshot`）或真实 `TcpListener`；无仅断言 200/空数组的用例。`git diff` 中 `s9_attachments.rs` 为新增文件，行数与 9 条新增用例相符（24−15）。
- **迁移注册顺序安全**：`0005` 注册在 `0006` 之后（`core/src/store/mod.rs:24-55`），新库按 1..6 顺序执行、既有 v5 库只补跑 0005；`s2_migration` 3/3、`s9_user_admin::s9_a1_migration_reversible` 均过。
- **无假绿路径**：`cargo test --workspace` 的 287 与 B1 263+24 对齐；`s9_attachments` 24 条名称与运行输出一一对应；无 `ignore/todo`.
- **工作区改动白名单**：`http.rs`（旧路由门禁 + 路由接线 + 删除 E15 直查 list）、`attachments.rs`（新）、`crypto.rs/files.rs/state.rs/lib.rs`（助手）、`store/custom.rs` 3 个 store 写助手（R-002 合规所需）、`Cargo.toml/lock` 仅 `futures-util`；未见跨模块 raw UPDATE。

---

## 5. 新严重问题再评估（权限绕过 / 审计绕过 / 数据丢失 / 假绿）

**未发现新的严重问题。** 逐面核对：

- **权限绕过**：新 init/PUT/complete/content/delete/list/sync 均服务端裁决（actor 取 token），内部附件 `is_admin()`，ref→父实体 scope；旧 `/blob` 两端点本轮已同判（§2）。`DELETE /attachments/:id`、`PUT /chunks` 越权返回 403 且不泄露 storage_key/hash。`GET /attachments` 对越 scope 父实体返回 200 空集（不能作存在性探测），资源级读/写仍 403，与第 1 轮结论一致。
- **审计绕过**：新下载 fail-closed（先 E19 再出字节，失败 500 且 0 字节）；complete/delete/GC 审计与业务写同事务；旧下载成功先 E19 export 后取字节；旧上传/下载 denied 均写 E19；E19 只追加由触发器保证。
- **数据丢失**：complete 失败删新建 blob、回滚 DB；GC 仅 `ref_count=0 + 最后墓碑满 7d + epoch<=backup`；purge 保留 E15/ref/审计；同 hash 重传生成新 live blob。GC 候选与执行在同一 `state.write()` 锁内串行，不存在「候选后被并发 dedup 引用」的窗口。
- **假绿**：见 §4；另有 24 条用例名实跑、workspace 合计对齐、静态检查 14/14。

本轮新观察到的**低风险**残余（不阻断，建议 B3 旧路由 410 时一并消失）：

- **R1（低）旧上传审计非原子**：`http.rs:1690-1732` 先 `store::upload_attachment`（E15/blob 已写）再 `legacy_audit_created`；若 E19 写入失败，返回 500 但数据已提交，重试走 dedup 可补审计。正常路径审计必然写入，不构成可利用的审计绕过，但不符合「审计失败整单回滚」的最严口径。建议 B3 前把旧上传包进同一事务或在 410 时移除。
- **R2（低）旧下载只支持 v0 格式**：`http.rs:1762` 仍调 `store::download_attachment`（v0 主密钥/AAD 整段解密），对 v1 新上传的 E15 行无法解码（新 `/attachments/:id/content` 已同时支持 v0/v1）；旧路由本身 B3 后 410，不阻塞本期。
- **R3（交付物）** `s9/evidence/b2/` 仍缺 `SUMMARY.md`/`CONTEXT.md`（F10）：impl-notes 注明由主会话补；属收口文档项，不影响代码正确性，**收口前需补齐**。

---

## 6. 残余项与 B3/B4 标注（均可记「不阻断」）

| 项 | 状态/去向 |
|---|---|
| F9 下载流式 `poll_next` 内同步文件 I/O、complete/put 持写锁做文件 I/O | 未修，impl-notes §7 明确列入 **B4 压测**（`spawn_blocking`/`tokio::fs`/锁外拼装）；本轮 30 并发非附件压测未覆盖该路径，标「未测」，不影响 B2 正确性 |
| `since=0` 无分页 | 已实现全量快照（F7）；B2 数据量与 B3 客户端首同步可接受，列 **B3** 优化 |
| 旧上传不产 ref/change_log | impl-notes §5.10 标 **B3 410** 前不产；旧内容不进新列表/增量同步，已披露 |
| `0005` 单步回滚不可重放 | `migration.log` §5.1 已披露；框架全量 down→up 已验证（本轮 s2_migration/s9_a1 通过） |
| 下载令牌 / 限流 / KEK 轮换 / 孤儿扫描 / v0 流式 / reverify | impl-notes §5 均明确标 **B3/B4**，未冒充完成 |
| F6 剩余边界用例（ATT-13/21/29/32/49 等） | 第 1 轮已判「不单独阻断」；建议 B3 回归补 |

---

## 7. 判定

**PASS**（第 2 轮，本单元唯一一次退回后的复验）。

- 阻断项：**0 条**。第 1 轮 F1（严重）已由「旧 `/blob` 两端点同判 + 前置门禁 + E19 create/export/denied」闭合，且正反例测试覆盖（rep internal 403 且 0 E15/0 文件；manager/director internal 403；admin 200+success 审计；普通 v0 跨 scope 403；本人 200；denied 含 ip）。
- F2/F3/F4/F5/F7/F8 均有代码落点 + 真断言，且未弱化旧断言、未引入新回归（workspace 287/0、fmt 0、static ok=true）。
- 收口前建议（不改变本轮判定）：主会话补 `s9/evidence/b2/{SUMMARY,CONTEXT}.md`（F10）；提交时确认 `s9/evidence/b2/` 四件套与 `REVIEW-round2.md` 一并入库。
