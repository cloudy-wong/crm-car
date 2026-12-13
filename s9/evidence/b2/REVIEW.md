# S9.B2 附件服务端/协议 — 独立验收（verifier，fresh context）

- 分支：`s9/b2-attachments`（`git status`：14 改 + 4 未跟踪；未 commit / merge / tag，由主会话收口）
- 验收方式：只读 `git diff` / 未跟踪文件 + 亲自复跑门禁 + 逐条读 9 个必测用例；**未改业务代码/测试/迁移**（本文件除外）
- 依据：`s9/prompts/units/b2.md`、`s9/design/attachments.md` §3.1–§3.4/§4/§5/§7、`s9/EXECUTION-CONTRACT.md` §4/§5、`s9/STATE.md:20`、`s9/evidence/b2/impl-notes.md`
- **结论：FAIL**（1 条严重：保留的旧 `/blob` 端点是新增附件策略之外的权限/审计绕过；其余为一般/信息项）

---

## 1. verifier 亲自复跑（本机实测）

| 命令 | 结果 |
|---|---|
| `cargo test -p crm-server --test s9_attachments` | **15 passed; 0 failed**（standalone 34.72s） |
| `cargo test -p crm-server --test s7_extensions_api` | **5 passed; 0 failed** |
| `cargo test -p crm-server --test s9_user_admin` | **21 passed; 0 failed**（57.10s） |
| `cargo test -p crm-core --test s2_migration` | **3 passed; 0 failed**（0.42s） |
| `cargo test --workspace --no-fail-fast` | **exit 0；全部 suite 0 failed**（含 s9_attachments 15、s9_b1_concurrency 5、s9_user_admin 21、s7_extensions_api 5、r002 3…） |
| `python3 scripts/static_check.py --repo .` | `ok=true`，`failed=[]`（R-002 写入链 3 passed） |
| `cargo fmt --all --check` | exit 0（FMT_OK） |

未跑：`pnpm --dir web test`（B2 未改 `web/`）、`s9/scripts/full-gate.sh`（由主会话/收口跑）。

设计期证据补充核对：`s9/evidence/0b/fix-schema-full.log` = 14/14 checks（v0 回填、已删 E15 不复活、`foreign_key_check []`、`ux_attachment_hash` 拒绝重复 hash）。

---

## 2. 发现（按严重度）

### F1【严重 · 阻塞】保留的旧 `/blob` 端点绕过 B2 的 ref 授权 / admin-only / 审计

- 文件：
  - `server/src/http.rs:154`（`POST /blob`）、`server/src/http.rs:155`（`GET /blob/:id`）
  - `server/src/http.rs:1644-1719`（`upload_blob`：只 `authenticate`，不查父实体 scope、不查 `is_internal` 角色、不写 E19/change_log）
  - `server/src/http.rs:1720-1738`（`download_blob`：不查父实体 scope、不写 E19）
  - `core/src/store/custom.rs:822-882`（`upload_attachment`：无任何 scope/内部附件角色校验）
  - `core/src/store/custom.rs:884-901`（`download_attachment`：仅拒绝 `Rep|Viewer`；`Manager/Director` 可读 internal，且无 scope）
- 风险：设计 §3.3 明确「旧 `POST /blob`、`GET /blob/:id` 保留到 B3，**走同一 ref 授权与审计**；B3 后返回 410」；`STATE.md:20` 本期口径为 **admin-only**。现状：
  1. rep 可直接 `POST /blob` 且 `is_internal=1` 成功（违反 D7 写授权，无审计）；
  2. `Manager/Director` 用 E15 id 可 `GET /blob/:id` 读到 v0 内部附件（违反 admin-only）；
  3. 普通 v0 附件跨 scope 下载不校验父实体 owner/team（S7 差距 #5，设计要求 B2/B3 补）；
  4. 旧下载不写 E19（审计可绕过），旧上传不写 change_log（新 `GET /attachments`/`/sync/attachments` 看不到旧上传）。
- 复现/断言（代码级，s7 用例已证明旧路由在线）：
  - `server/tests/s7_extensions_api.rs:246-254`：同一条 `GET /blob/{id}` 对 rep=403、admin=200，说明该路由是 live 的；把 token 换 manager/director 即 200（`custom.rs:896` 仅拦 `Rep|Viewer`）。
  - rep `POST /blob` + `is_internal=1` → 期望 403 `E_INTERNAL_ATTACHMENT`，实际 200（`http.rs:1698` 直呼 `store::upload_attachment`，后者无角色检查）。
  - 旧路由响应无 E19：`download_blob` 内无 `insert_audit`。
- 最小修复（`server/src/http.rs` 在白名单内）：
  1. `upload_blob`：解析出父实体后，按 `attachments::parent_for` 同口径做 `scope_allows` + M6 `C` + `is_internal → is_admin()`；失败 403 `E_INTERNAL_ATTACHMENT/E_SCOPE/E_MODULE` 并写 E19 denied；成功写 E19 create（与 change_log）。
  2. `download_blob`：用 E15 的 `entity_type/entity_id` 解析父实体，`scope_allows` + M6 `R` + `is_internal → is_admin()`；成功先写 E19 export 再出字节，失败 403 写 denied（与 `/attachments/:id/content` 同判）。
  3. 若不打算在本单元修，必须在 `s9/STATE.md` 把 ATT-23 与「旧路由 ref 授权」正式改判到 B3，并同步修正设计 §3.3 的「B2 起同判」表述——不能默认留洞。
- 裁决说明：这是 S7 遗留端点，不是 B2 新增的回归；若主代理认定「旧路由 gating 已正式改判 B3」，则本条降为一般，其余项可 PASS。按当前设计/STATE 口径，本 verifier 判严重 → FAIL。

### F2【一般】`complete` 审计失败返回的 `details.reason` 错误（应为 `E_AUDIT_UNAVAILABLE`）

- 文件：`server/src/attachments.rs:1559-1560`（`insert_audit` 失败包成 `E_AUDIT_UNAVAILABLE`）→ `server/src/attachments.rs:1593-1598`（`app_reason(err, "E_SESSION_STATE")` 覆盖 reason）。
- 现象：注入 audit 触发器后 `POST /complete` 返回 500，但 `details.reason="E_SESSION_STATE"`；设计 §4.2 要求 500 `E_AUDIT_UNAVAILABLE`。下载路径已正确，仅 complete 路径错。
- 最小修复：`Err(err)` 分支不要统一写 `E_SESSION_STATE`，保留错误自带 reason（或对 `E_AUDIT_UNAVAILABLE` 特判）。

### F3【一般】GC 非单事务，且过期会话清理不写审计

- 文件：`server/src/attachments.rs:2503-2547`（`deleting`→删文件→`purged`→`storage_usage`→审计，逐条裸语句，无 `tx`）；`server/src/attachments.rs:2548-2559`（过期会话置 `expired`、删 part，无 E19）。
- 风险：进程崩溃/`storage_usage` 更新失败会留下 `state='deleting'` 且文件已删/未删的中间态，候选查询只选 `state='complete'`，该 blob 永不重试；设计 §5 要求「事务内删文件与置 `purged`」、会话清理「均写审计」。
- 最小修复：候选处理包 `transaction`（文件删除可在事务内做 `deleting` 标记 + 删除 + `purged`，或保留重试扫描 `deleting` 状态）；会话清理补 E19。

### F4【一般】v1 `complete` 不累加 `storage_usage.blob_total`，GC 却递减

- 文件：`server/src/attachments.rs:1362-1600`（complete 事务无 `storage_usage` 更新）；`server/src/attachments.rs:2526-2529`（GC 减 `blob_total`，`MAX(0, …)` 夹底）。
- 风险：新 v1 上传完全不计数，旧 v0 计入，GC 再减 → 计量漂移（当前无 API 读该表，故非用户可见；配额走 `SUM(blob.size_bytes)`，不受影响）。
- 最小修复：complete 落 blob 时 `+size`（仅非 dedup），或统一改为按 `SUM(blob)` 派生并删除该计数。

### F5【一般 · 测试缺口】Range 只测单块，多块跨越/块内偏移未测

- 文件：`server/tests/s9_attachments.rs:896-981`（3000B 单块，`bytes=100-199`、`2999-`）。
- 现象：代码 `ChunkStream::next_chunk`（`attachments.rs:2063-2094`）的 `idx=pos/chunk_size`、`within`、`max(0,…)` 逻辑本身正确，但「start 落在第 2 块」「end 跨块边界」无正例，属设计要求「从覆盖 start 的块起裁切」的未测项。
- 最小修复：加一条 >4MiB 文件的 Range（如 `bytes=4194300-4194400`）断言 206 与字节。

### F6【一般 · 测试缺口】矩阵中若干 B2 行未覆盖

- 已有 9 条必测 + 6 条加分（15/15 真断言）；缺：ATT-04（无/过期 Bearer）、ATT-10（会话过期 PUT/complete）、ATT-13（并发 complete）、ATT-21（下载不存在/已 purge 404）、ATT-23（旧路由门禁，见 F1）、ATT-24（manager scope 外下载）、ATT-29（下载 vs purge）、ATT-32（配额释放后重传）、ATT-44（rep 本人 scope 普通附件）、ATT-48（新 epoch 不 purge）、ATT-49（两实体并发 init）、ATT-19 的 manager/director 分支。
- 影响：核心行为已由 9 条必测覆盖；上述缺口多为边界，不单独阻断，但 ATT-23 与 F1 绑定，必须处理。

### F7【一般】0005 未回填 `change_log`（设计 §6 第 3 步）

- 文件：`migrations/0005_attachments_blob.sql`（118 行，止于 `PRAGMA user_version=6`，无 `INSERT INTO change_log …`）；`s9/evidence/b2/migration.log` §5.4 已披露「属后续 B3/同步范围」。
- 影响：B2 之前已存在的 E15/ref 不会出现在 `GET /sync/attachments`（该端点只读 change_log），B3 客户端切到增量同步后会漏掉存量附件，直到 `since=0` 全量重拉——但本端点也没有全量（`since=0` 仍只读 change_log）。必须补回填或在 B3 前一次性生成。
- 最小修复：迁移末尾按 `attachment_ref` 生成 `entity='attachment'`、`entity_id=ref.id` 的 upsert 记录（投影同 §3.3），分批/可重跑。

### F8【一般】块请求超 `DefaultBodyLimit` 时返回 axum 413，未映射 422

- 文件：`server/src/http.rs:163-169`（`DefaultBodyLimit::max(BLOB_CHUNK_SIZE+64)`）。
- 现象：body > 4MiB+64 时由 axum 直接 413，未走 `E_CHUNK_INDEX/E_FILE_TOO_LARGE`；设计 §5 要求块 body 超限 422（ATT-52「无新顶层码」）。正常客户端按 init 返回的 `chunk_size` 不会触发，但异常客户端可见。
- 最小修复：自定义 rejection / 放宽 limit 后在 handler 内校验长度并 422。

### F9【一般 · 性能风险】下载流式在 `poll_next` 内做同步文件 I/O；complete/put_chunk 在 std Mutex 内做 200MB 文件 I/O

- 文件：`server/src/attachments.rs:2063-2121`（`File::seek/read_exact/open_chunk` 直接在 `poll_next`）；`attachments.rs:672`（`init` 持 `state.write()`）、`:896`（`put_chunk`）、`:1181`（`complete` 全程持写锁，含 `assemble_blob` 读 200MB）。
- 风险：30 并发/200MB 场景下阻塞 tokio worker 与全局写锁，可能导致其它写请求 503/超时；B2 未做并发压测。
- 建议：`spawn_blocking`/`tokio::fs`，complete 的文件拼装移出 DB 锁；列入 B4 压测项。

### F10【一般 · 交付物】`s9/evidence/b2/` 缺 `SUMMARY.md` / `CONTEXT.md`

- b2.md 要求 `{SUMMARY,REVIEW,CONTEXT}.md + 日志`；当前只有 `impl-notes.md` + `migration.log` + 本 REVIEW。收口前由实现方补。

### 信息项（不阻断，记录）

- `core/src/rules.rs:395-412` 的 `/auth/me.fields.internal_attachment` 对 rep/viewer 才是 hidden（manager/director = full），与 server 实际 admin-only（`attachments.rs:225-227`）不一致 → UI 预判冲突；设计 D7 已注明由 A5 统一，列入 A5/B3。
- `complete` 重放恒返回 `deduplicated:true`（`attachments.rs:1231`），与首次非去重结果不一致（协议字段小偏差）。
- `complete` 的墓碑判定用 `deleted_at > upload.created_at`（`attachments.rs:1367-1384`），同实体同名但不同 visibility 的墓碑会误 409（非安全，仅边界）；建议按 `blob_id/visibility` 收窄。
- `ETag` 未加引号（`fill_content_headers`，`attachments.rs:2423`），测试按裸 hash 断言；与 HTTP 语义略偏。
- 0005 单步回滚（v6→v5）后无法重放（`ALTER TABLE ADD COLUMN` 不可重入）；框架只提供 `migrate_down_all`，全量回滚→再 up 已验证；`migration.log` §5.1 已披露。

---

## 3. 9 个必测用例「真断言」抽查

| 用例 | 关键断言（非只断言 200/空数组） |
|---|---|
| `s9_att2_upload_download_roundtrip` | **真 `TcpListener` + `axum::serve`**（test:305-310）、手写 HTTP/1.1；断言 `downloaded == payload`、SHA 一致、`ETag==content_hash`、`Accept-Ranges`、E19 success=1 |
| `s9_att2_chunked_resume` | 9MiB/3 块；`received==[0,2]`、`missing==[1]`、`state=uploading`、同块 204、异块 409 `E_CHUNK_CONFLICT`、complete 重放 200 同 ref、最终字节一致 |
| `s9_att2_hash_mismatch_reject` | 422 `E_HASH_MISMATCH` 且 `blob`/`ref` 计数=0，重新 init 可成功 |
| `s9_att2_dedup_same_hash` | `deduplicated=true`、1 E15 + 2 ref + 1 blob（DB 计数 + 磁盘文件数=1）、`ref_count==2` |
| `s9_att2_range_206_416` | 206 + `Content-Range: bytes 100-199/3000` + `Content-Length: 100` + 字节切片；越界/多段/非法前缀 422 `E_RANGE` |
| `s9_att2_oversize_413` | 422 `E_FILE_TOO_LARGE` 且 `!=413` |
| `s9_att2_unauthorized_403_audit` | rep init/download 均 403 `E_SCOPE`；响应不含 hash；E19 denied 的 `json_extract(field_changes,'$.ip')` 等于注入 IP；init 越权也有 denied 行 |
| `s9_att2_internal_admin_only` | rep init internal 403；rep 下载 403+denied+ip；admin 下载 200 且字节一致、ETag；响应头/正文不含 `cek`/`key_id`/wrapped CEK；rep 列表 1 条普通、admin 列表 2 条含 internal |
| `s9_att2_gc_keeps_referenced` | dry_run 不删；引用中候选=0；墓碑 7d + `epoch<=last_backup_epoch` 后真跑 purged=1、文件消失、ref 墓碑行保留、审计保留、其它引用仍可下载；purge 后同 hash 重传 `deduplicated=false` 且旧行保留；过期会话清理 |

加分 6 条（zero-byte、visibility 不互认、complete-after-tombstone、audit fail-closed、error-mapping、sync 逐行裁剪）同样有 DB/字节级断言。

---

## 4. 其余检查结论（A–G）

| 项 | 结论 | 证据 |
|---|---|---|
| A 权限（新端点） | **PASS** | init/complete/download 均 ref→父实体 scope + M6；内部附件 `is_admin()`；列表逐行过滤 internal；sync 逐行 scope+internal；403 不泄露 storage_key；新下载先授权后审计 |
| B 审计 | **PASS**（下载路径） | success 先写 E19 再出字节；审计失败 500 `E_AUDIT_UNAVAILABLE` 且 0 字节（`s9_att2_audit_fail_closed`）；denied 含 ip/reason；E19 只追加（触发器） |
| B 审计（失败原因/旧路由） | 见 F2/F1 | complete 失败 reason 错；旧路由无审计 |
| C 事务/计数 | **PASS**（新协议） | complete 单事务含 E15/ref/blob/change_log/E19；`ux_blob_hash`/`ux_attachment_ref` 存在；hash 不符 0 blob/0 ref；墓碑后 409；GC 条件 `ref_count=0+7d+epoch<=last_backup_epoch`、purge 保留 ref/审计、同 hash 可重传（见 F3/F4 边界） |
| D 加密/格式 | **PASS** | header 98B 偏移与设计逐字段一致；AAD=`core||blob_id||idx||offset`；nonce=prefix||idx；CEK 不返回/不落日志；KEK/主密钥仅 DB/key file；Range 从覆盖块起裁、单块 4MiB 流式；多段/越界 422 |
| E 迁移 | **PASS（含 F7）** | 0005 第 6 项注册、`user_version=6`；既有 v5 只跑 0005；down 可重复；`foreign_key_check` 空；`ux_attachment_hash` 保留；v0 回填/已删 ref 不复活（0B 14/14）；缺 change_log 回填（F7） |
| F 白名单 | **PASS（最小偏离）** | 新增 `attachments.rs`/测试/迁移；`custom.rs` 3 个 store 助手（R-002 需要）；`store/mod.rs` 注册；`Cargo.toml`+`Cargo.lock` 仅 `futures-util`；`state.rs` 仅 blob_root；测试改动仅 user_version/表数（5 文件，无弱化断言） |
| G 未做项 | **标注正确** | 下载令牌、限流、KEK 轮换、孤儿扫描、v0 流式、reverify、scrub 均在 impl-notes §5 标 B3/B4/残余；未冒充完成；但旧路由 gating 被误标为「按要求保持」，见 F1 |

---

## 5. 判定与恢复条件

- **FAIL**：F1（严重）成立时不得 merge/tag。恢复 **PASS** 的最小条件：
  1. 旧 `/blob` 两端点按 §3.3 走 ref（或镜像父实体）scope + M6 + internal admin-only + E19；并给出一条正反例测试；
  2. F2 修 reason（`E_AUDIT_UNAVAILABLE`）；
  3. F10 补齐 `SUMMARY.md`/`CONTEXT.md`。
  其余 F3–F9 可与主代理确认后作为 B3/B4 残余记录（不阻断）。
- 若主代理裁定「旧路由 gating 正式改判 B3」：F1 降为一般，且必须写入 `STATE.md`/设计 §3.3，避免「口径写了 B2、实现留到 B3」的静默偏差；此时本单元可 **PASS**（F2 建议同轮修）。
