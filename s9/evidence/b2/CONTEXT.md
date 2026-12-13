# S9.B2 上下文与计量

- 执行形态：主会话编排 + 3 个 fresh 子代理（迁移、服务端实现、verifier 两轮由两个 fresh verifier 执行修复前后的验收）。
- 实际时间：约 05:00–07:20（+08），其中 cargo 全量门禁约 12 分钟。
- 预算：b2.md 约定顶层 ≤15 次工具调用/≤15k tokens、worker ≤40k/25 次、verifier ≤30k/15 次。**实际超出**：迁移 worker 约 20 次、服务端 worker 约 60+ 次、修复 worker 约 25 次；原因是 53 条设计矩阵 + 24 条用例 + 真实 TCP/多块 Range 的实现-编译-修测试循环。按 AGENTS.md「质量 > token 投入 > 进度」，未为省调用删测试；超支在此记录。

## 1. 过程

1. 顶层：读 `b2.md`/`chain-b1-b4.md`/`STATE`/`CONTRACT`/`design/attachments.md`，跑基线（cargo 263、web 30、static ok），开分支 `s9/b2-attachments`。
2. 迁移 worker：0005 六表+回填+版本 6；修正 5 个测试的版本/表数硬编码；`cargo test --workspace` 263/0。
3. 服务端 worker：crypto/files/state/attachments.rs/http 接线 + 15 个用例；`s9_attachments` 15/15、workspace 0 failed。
4. verifier #1（fresh）：FAIL，F1 旧 `/blob` 绕过 + F2–F10；见 `REVIEW.md`。
5. 修复 worker：F1 旧路由同判（scope+M6+internal admin-only+E19）、F2 reason、F3 GC 事务/审计、F4 storage_usage、F5 多块 Range、F6 缺口测试、F7 since=0 快照、F8 413→422；新增 9 用例；`s9_attachments` 24/24。
6. verifier #2（fresh）：PASS；workspace 287/0、static 14/0、fmt 0；见 `REVIEW-round2.md`。
7. 顶层：复跑 `full-gate.sh b2 --skip-desktop` PASS；补 SUMMARY/CONTEXT；merge/tag/排期 B3。

## 2. 白名单偏离（均已记录、最小化）

- `core/src/store/mod.rs`：注册 0005（必须）。
- `core/tests/{s2_migration,smoke,s9_profiles,s8_backup}.rs`、`server/tests/s9_user_admin.rs`：user_version 5→6、表数 38→44（版本机制的直接结果）。
- `core/src/store/custom.rs`：3 个 store 助手（R-002 静态检查禁止 store 外 raw UPDATE attachment）。
- `server/Cargo.toml`/`Cargo.lock`：新增 `futures-util = "0.3"`（`Body::from_stream` 直依赖）；未改 workspace 其它依赖。
- `server/src/state.rs`：仅 `blob_root` 配置 + `with_blob_root`。
- 旧 `/blob` 路由改动在 `http.rs`（附件接线白名单内）。

## 3. 关键决策与理由

- **迁移版本 6**：数组下标计 user_version，0006 已占 5；0005 插到 0006 前会被既有 v5 库跳过且 0006 重跑失败。因此 0005 作为第 6 项注册、`PRAGMA user_version=6`；文件名沿用 0B 预留的 0005 号段，头注释说明。
- **内部附件 admin-only**：按 `STATE.md:19` 与契约，不采用需求原件的 admin/director/manager 口径；`/auth/me` 的字段预判仍为旧口径，已记入 B3/A5 残余。
- **错误码**：不扩 `ErrorCode::http_status()`；>200MB→422、Range→422、配额/磁盘→409、超频（未实现）→403。测试名保留 `_413/_416` 以对齐 b2.md，断言按设计映射并在文件头注释。
- **流式**：`ChunkStream` 按 4MiB 块读/解密；Range 只解密覆盖区间；CEK 只在服务端内存/DB。
- **旧路由**：不删（B3 前兼容 s7），但加同判门禁与审计；旧上传仍走 v0 store，不产 ref/change_log，B3 后 410。

## 4. 教训

- b2.md 的 40k/25 次 worker 预算与 53 条矩阵不匹配；下次同类单元应按 B2a/B2b 拆两个串行 worker，或把预算写实。
- 迁移版本机制债务应在 B2 前改成按文件名解析（本次用「追加注册 + 版本 6」绕过）；B3 若加 0006 客户端表会再次遇到序号错位，建议 B3 先改成显式版本数组。
- 旧端点兼容必须与新版策略同判，否则 verifier 必然判严重；「保留到 B3」不等于「保留旧鉴权」。
