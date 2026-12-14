# S9 状态（唯一进度源）

> 最后更新：2026-12-15（**S9.12 整合完成并打 tag `s9`**；S9 全部单元收口）
> 基线：tag `s9.b4`（merge `05a5138`）→ S9.12 整合提交 tag `s9`；0A/0B/0C + A1–A6 + B1–B4 + 12 已收口。
> 当前单元：**S9.12 完成**。合并校验（10 个分支均并入 master）、全量门禁 PASS（workspace 316 / Web 30 / desktop 8 / static 14 ok / verify 硬错误 0）、根 `docs/STATUS.md` 与报告 §4/§8/§10/§11 回填、tag `s9`。
> 下一步：S9 已收口；后续新需求先更新 `EXECUTION-CONTRACT.md` 与需求基线再立项，不自动排期。
> 链状态：`s9/queue/CHAIN` = `enabled=0, next=none`；**未创建后续 schedule**。
> B1→B4 规则：`s9/prompts/units/chain-b1-b4.md`；B4 收口后链已停，S9.12 由用户确认后在本会话完成。

## 1. 已确认决策

| 项 | 决策 |
|---|---|
| 桌面隔离 | 一人一 profile、一进程一活 profile；切换账号需退出；首次登录联网；profile 解锁密码独立 |
| 管理 | 仅 admin 开号；Web 用户管理 UI；无邮件找回/2FA/SSO；最后 admin 保护 |
| 身份 | `user/team/role` 以 server 为权威同步（迁移期可映射表） |
| 权限 | 本地 RBAC/scope/字段掩码与 server 对齐；server 最终裁决 |
| 归属 | `owner_id/team_id` 受控同步；离线被拒不静默回滚，标 `rejected(server)` |
| 并发 | SQLite 调优+压测，4 核 8G SSD，30 用户/30min，达标即停 |
| 附件 | 全部附件；按需下载、断点续传、离线排队；内部附件方案 C（server 解密流式，admin-only，admin 离线不可看）；见 `design/attachments.md` |
| 容灾 | B 档；S3 兼容 + SFTP；RPO 15min / RTO 2h；密钥与主密钥分离、管理员离线保管；MinIO 自建一并设计 |
| 排除 | 2FA/SSO、邮件、Windows/Android、HA 自动切换、Postgres 默认迁移、附件全量预取 |

## 2. 单元状态

| 单元 | 状态 | 证据/备注 |
|---|---|---|
| 0A 身份/租户/权限设计 | 完成 | `design/identity.md`、`evidence/0a/{SUMMARY,REVIEW,CONTEXT}.md`；评审 2 轮 PASS；tag `s9.0a` |
| 0B 附件同步设计 | 完成 | `design/attachments.md`（382 行，矩阵 53=25 正/28 反）、`evidence/0b/{SUMMARY,REVIEW,CONTEXT}.md`；评审 3 轮 PASS；tag `s9.0b` |
| 0C 容灾设计 | 完成 | `design/dr.md`（356 行，矩阵 50=20 正/30 反）、`evidence/0c/{SUMMARY,REVIEW,REVIEW-round2,REVIEW-round2-delta,CONTEXT}.md`；评审 2 轮 FAIL→PASS + 收口润色；tag `s9.0c` |
| A1 用户管理 API | 完成 | 21 用例；full-gate PASS；verifier 2 轮 PASS；`evidence/a1/`；tag `s9.a1` |
| A2 用户管理 UI | 完成 | `web/src/AdminUsers.tsx` 等 6 文件；10 个 A2 用例（web 30/0）；full-gate PASS；verifier PASS；tag `s9.a2`；证据 `evidence/a2/` |
| A3 身份同步 | 完成 | `GET /sync/identity` + 独立 identity_apply + push 拒绝 + epoch；core 7/7、server 1/1；verifier 2 轮 FAIL→PASS；`evidence/a3/`；tag `s9.a3` |
| A4 桌面 profile | 完成 | `core/src/profile.rs` 等 9 文件；core 9/9 + desktop 8/8；verifier 2 轮 FAIL→PASS；`evidence/a4/`；tag `s9.a4` |
| A5 权限/掩码对齐 | 完成 | verifier 3 轮 FAIL→FAIL→PASS；core 5/5 + server 9/9；workspace 247/0；merge `ae1729d`；tag `s9.a5`；见 `evidence/a5/` |
| A6 归属/转交/离线拒绝 | 完成 | 4 实体 `/owner` 端点 + 归属白名单 + push Rejected + `/sync/rejected` + Web 红点；core 8/0、server 3/0、workspace 258/0；verifier 2 轮 FAIL→PASS（F1 team_id 绕过、F2 缺 base_row_version）；merge `e2de508`；tag `s9.a6`；见 `evidence/a6/` |
| B1 30 人并发 | 完成 | 读池 4 + 写锁 7×20ms + 0006 索引 + `scripts/s9_load.sh`；30min PASS（131,694 req / 73.14 rps / 0 错误 / 0 5xx / 0 lost）；首跑 2×503 已修复并留证；`evidence/b1/`；tag `s9.b1` |
| B2 附件服务端/协议 | 完成 | 0005 六表+v0 回填（version 6）；24 用例（真实 TCP/续传/去重/Range/internal/GC）；verifier 2 轮 FAIL→PASS（F1 旧 `/blob` 绕过已修）；`evidence/b2/`；tag `s9.b2` |
| B3 附件客户端 | 完成 | 15 用例（8 必测 + 3 附加 + 4 回归）；verifier 首轮 PASS + delta PASS（F1–F6 已修）；workspace 302/0；full-gate PASS；merge `e8baf90`；tag `s9.b3`；见 `evidence/b3/` |
| B4 容灾实现 | 完成 | 14 用例；verifier FAIL→PASS；workspace 316/0；full-gate PASS；drill 8/8；merge `05a5138`；tag `s9.b4`；见 `evidence/b4/` |
| 12 整合/tag s9 | 完成 | 10 个 s9 分支均已并入 master；`bash s9/scripts/full-gate.sh 12` PASS（`s9/evidence/12/`）；根 `docs/STATUS.md`、报告 §4/§8/§10/§11 回填；修复 static_check/verify 扫描剪枝；tag `s9` |

## 3. 门禁状态

| 检查 | 当前 |
|---|---|
| `cargo test --workspace` | 基线 195 passed（S8.4-D 收口；0B 未跑） |
| Web | 20 passed（同上） |
| 静态审计 | ok=true, checked=14, failures=[]（0B 顶层复跑） |
| verify.py | ok=true, hard_failures=[], warnings=[]（基线） |
| S9.0A 设计评审 | PASS（2 轮：FAIL 5 条→修复→PASS；见 `s9/evidence/0a/REVIEW.md`） |
| S9.0A 静态审计 | ok=true, checked=14, failures=[] |
| S9.0B 设计评审 | PASS（3 轮：FAIL 5 → FAIL 2 → PASS；见 `s9/evidence/0b/REVIEW.md`） |
| S9.0B 静态审计 | ok=true, checked=14, failures=[] |
| S9.0B 迁移 SQL 复现 | fix-schema-full 14/14；verifier 独立 16/16（临时库全量 0005） |
| S9.0B cargo/Web | 未跑（按 0B 门禁：只设计、不涉代码） |
| S9.0C 设计评审 | PASS（2 轮：FAIL 2 严重/3 一般 → 修复 → PASS；6 条非阻断收口润色后 delta PASS；见 `evidence/0c/REVIEW-round2*.md`） |
| S9.0C 静态审计 | ok=true, checked=14, failures=[]（顶层复跑） |
| S9.0C cargo/Web | 未跑（设计单元，只改 `s9/` 文档） |
| S9.A1 定向测试 | 21 passed / 0 failed（`cargo test -p crm-server --test s9_user_admin`） |
| S9.A1 全量门禁 | `bash s9/scripts/full-gate.sh a1 --skip-desktop` PASS：workspace 216、web 20、static 14 ok、verify hard=0 |
| S9.A1 评审 | PASS（2 轮：FAIL 1 严重旁路 → 修复 → PASS；见 `evidence/a1/REVIEW.md`） |
| S9.A2 定向测试 | `pnpm --dir web test` 30 passed / 0 failed（其中 A2 10 个用例，见 `web/src/s9_user_admin.test.tsx`） |
| S9.A2 全量门禁 | `bash s9/scripts/full-gate.sh a2 --skip-desktop` PASS：workspace 216、web 30、tsc 0、static ok=true、verify hard=[] warnings=[] |
| S9.A2 评审 | PASS（1 轮；5 条非阻塞 finding 记录在 `evidence/a2/REVIEW.md`） |
| S9.A3 定向测试 | core `s9_identity_sync` 7 passed、server `s9_identity_sync` 1 passed、A1 回归 21/21 |
| S9.A3 全量门禁 | `bash s9/scripts/full-gate.sh a3 --skip-desktop` PASS：workspace 224、web 30、static ok=true、verify exit=0；主会话复跑同结果 |
| S9.A3 评审 | 第 1 轮 FAIL（F1 严重：子树 path 未进 change_log）→ 修复 → 第 2 轮 PASS；见 `evidence/a3/REVIEW.md` |
| S9.A4 定向测试 | core `s9_profiles` 9 passed / 0 failed；desktop 8 passed / 0 failed（含 5 条真实 HTTP 契约） |
| S9.A4 全量门禁 | `bash s9/scripts/full-gate.sh a4` PASS：cargo 233、web 30、desktop 8、static ok=true、verify hard=[]（主会话独立复跑同结果） |
| S9.A4 评审 | 第 1 轮 FAIL（2 严重：锁生命周期、解锁未接线）→ 退回修复 1 次 → 第 2 轮 PASS；见 `evidence/a4/REVIEW.md` |
| S9.A5 定向测试 | core `s9_permissions` 5/0、server `s9_permissions_http` 9/0、web 30/0、tsc 0（实现者 + 三轮 verifier 独立复跑一致） |
| S9.A5 全量门禁 | `bash s9/scripts/full-gate.sh a5 --skip-desktop` PASS：workspace 247、web 30、static ok=true、verify exit 0（合并后主会话复跑） |
| S9.A5 评审 | 第 1 轮 FAIL（F1 401 循环）→ 修复 → 第 2 轮 FAIL（F3 掩码手机回写）→ 停链 → 用户恢复后修 F3 → 第 3 轮 PASS；见 `evidence/a5/REVIEW.md`；tag `s9.a5` |
| S9.A6 定向测试 | core `s9_owner_transfer` 8 passed / 0；server `s9_owner_transfer` 3 passed / 0（主会话独立复跑） |
| S9.A6 全量门禁 | `bash s9/scripts/full-gate.sh a6 --skip-desktop` PASS：cargo/web/tsc/fmt/fmt_desktop/static/verify_selftest/verify_report 全 exit=0；workspace 258、web 30、static ok=true checked=14、verify hard=[] warnings=[]（主会话复跑同结果） |
| S9.A6 评审 | 第 1 轮 FAIL（F1 严重：`input.team_id` 绕过跨团队；F2 严重：缺 `base_row_version` 仍 200）→ 退回修复 1 次 → 第 2 轮 PASS；见 `evidence/a6/REVIEW.md`；merge `e2de508`；tag `s9.a6` |
| S9.B1 定向测试 | `cargo test -p crm-server --test s9_b1_concurrency` 5 passed / 0 failed（WAL/busy_timeout、并发无丢更新、读池并行、锁预算 503、压测反例） |
| S9.B1 30 分钟压测 | 第 1 次 FAIL：125,759 req，save 2×503 `DB_BUSY`（旧 5×5ms 预算）。调参后第 2 次 **PASS**：131,694 req / 1800.47s / 73.14 rps / error 0 / 5xx 0 / busy 0 / deadlocks 0 / lost 0；P95 list 89.38、search 139.61、save 18.81、push 17.51、pull 88.57ms；见 `deliverables/evidence/s9-load.json` |
| S9.B1 全量门禁 | `bash s9/scripts/full-gate.sh b1 --skip-desktop` PASS：cargo/web/tsc/fmt/fmt_desktop/static/verify_selftest/verify_report 全 exit=0；workspace 263 passed；web 30 |
| S9.B1 评审 | 2 轮 PASS（首轮实现 PASS；FAIL 后 delta 二轮 PASS）；残留见 `evidence/b1/REVIEW.md` 与 `IMPL.md` §5；tag `s9.b1` |
| S9.B2 定向测试 | `cargo test -p crm-server --test s9_attachments` 24 passed / 0 failed（真实 TCP、续传、hash 不符、去重、多块 Range、超限、越权+审计、internal admin-only、GC、sync 快照） |
| S9.B2 全量门禁 | `bash s9/scripts/full-gate.sh b2 --skip-desktop` PASS：workspace 287、web 30、tsc/fmt 0、static ok=true checked=14、verify 硬错误 0；主会话独立复跑同结果 |
| S9.B2 评审 | 第 1 轮 FAIL（F1 严重：旧 `/blob` 绕过 scope/admin-only/审计 + F2–F10）→ 退回修复 1 次 → 第 2 轮 PASS；见 `evidence/b2/REVIEW.md`/`REVIEW-round2.md`；merge `d607c6f`；tag `s9.b2` |
| S9.B3 定向测试 | `cargo test -p crm-core --test s9_attachment_client` 15 passed / 0 failed（8 必测 + 3 附加 + 4 条 F1–F6 回归：rate-limit 退避、downloading 崩溃恢复、internal 在线仅内存、quota_exceeded） |
| S9.B3 全量门禁 | `bash s9/scripts/full-gate.sh b3 --skip-desktop` PASS：workspace 302、web 30、tsc/fmt/fmt_desktop 0、static ok=true checked=14、verify 硬错误 0；desktop 8 passed / 0；主会话复跑同结果 |
| S9.B3 评审 | verifier 首轮 **PASS**（6 项一般 finding）→ 修复 F1–F6（真实 Range 续传/下载状态/限流退避/配额可观测/读取命令/internal 校验）+ 补 4 回归用例 → delta **PASS**；见 `evidence/b3/REVIEW.md`/`REVIEW-round2.md`/`FIX.md`；merge `e8baf90`；tag `s9.b3` |
| S9.B4 定向测试 | `cargo test -p crm-server --test s9_dr` 14 passed / 0 failed（7 条必测 + sidecar 重试幂等/pending 禁 prune/recover+flock/端点/stale/CLI 契约/恢复失败/GFS 强化） |
| S9.B4 全量门禁 | `CARGO_HOME=$PWD/target/cargo-home bash s9/scripts/full-gate.sh b4 --skip-desktop` PASS：workspace 316、web 30、tsc/fmt/fmt_desktop 0、static ok=true checked=14、verify 硬错误 0；`bash scripts/s9_dr_drill.sh` 8/8 PASS；主代理 HEAD 后独立复跑（`evidence/b4/root-gate-final.log`） |
| S9.B4 评审 | verifier 第 1 轮 **FAIL**（F2 随机 archive_id 致 sidecar 永久 `E_DR_IMMUTABLE`；F3 breach 不升级；F4/F5）→ 修复 F2/F3/F5 + 强化 F1 断言 → delta **PASS**；见 `evidence/b4/REVIEW.md` §5；merge `05a5138`；tag `s9.b4` |
| S9.12 整合 | `bash s9/scripts/full-gate.sh 12` PASS：workspace 316、web 30、desktop 8、tsc/fmt 0、static ok=true checked=14、verify 硬错误 0/warnings 0；根 STATUS/报告回填；tag `s9` |

## 4. 会话日志

| 日期 | 单元 | 结果 | 下次第一条命令 |
|---|---|---|---|
| 2026-12-13 | 工作区建立 | 完成 | 读 `s9/STATE.md`；起 0A/0B/0C 设计子代理 |
| 2026-12-13 | S9.0A 排期 | 等待启动 | 读 `s9/prompts/units/0a.md`；只做 0A；按预算决定是否链 0B |
| 2026-12-13 | S9.0A 身份设计 | 完成（评审 2 轮 PASS，tag `s9.0a`） | 读 `s9/prompts/units/0b.md`；只做 0B |
| 2026-12-13 | S9.0B 附件设计 | 完成（评审 3 轮 PASS，tag `s9.0b`） | 读 `s9/prompts/units/0c.md`；只做 0C |
| 2026-12-13 | S9.0C 容灾设计 | 完成（评审 2 轮 PASS，tag `s9.0c`） | 等用户确认；确认后按 `ROADMAP.md` A1 生成任务包，开分支 `s9/a1-user-admin` |
| 2026-12-13 | S9.A1 排期 | 已调度（一次性新会话） | 读 `s9/prompts/units/a1.md`；只做 A1；不要调度 A2 |
| 2026-12-13 | S9.A1 用户管理 API | 完成（21 用例，verifier 2 轮 PASS，tag `s9.a1`） | 等待用户确认 A2；确认后读 `s9/prompts/units/a2.md`，开分支 `s9/a2-user-admin-ui` |
| 2026-12-13 | S9.A2 排期 | 已调度（一次性新会话） | 读 `s9/prompts/units/a2.md`；只做 A2；不要调度 A3 |
| 2026-12-13 | A2→A6 链编排 | 用户授权自动链；已建 `chain-a2-a6.md` + A3/A4/A5/A6 单元包 | A2 会话按链规则排 A3；A6 后停 |
| 2026-12-13 | S9.A2 用户管理 UI | 完成（web 30/0；full-gate PASS；verifier 1 轮 PASS；tag `s9.a2`） | 等待 A3 会话；启动读 `s9/prompts/units/a3.md`，开分支 `s9/a3-identity-sync` |
| 2026-12-13 | S9.A3 身份同步 | 完成（core 7/7 + server 1/1；workspace 224/0；verifier 2 轮 FAIL→PASS；tag `s9.a3`） | 等待 A4 会话；启动读 `s9/prompts/units/a4.md`，开分支 `s9/a4-desktop-profile` |
| 2026-12-13 | S9.A4 桌面 profile | 完成（core 9/9 + desktop 8/8；workspace 233/0；verifier 2 轮 FAIL→PASS；tag `s9.a4`） | 等待 A5 会话；启动读 `s9/prompts/units/a5.md`，开分支 `s9/a5-permissions` |
| 2026-12-14 | S9.A5 权限/掩码对齐 | 完成（verifier 3 轮 FAIL→FAIL→PASS；F3 修复 `2c84bfa`；workspace 247/0；merge `ae1729d`；tag `s9.a5`） | 等待 A6 会话；启动读 `s9/prompts/units/a6.md`，开分支 `s9/a6-owner-transfer` |
| 2026-12-14 | S9.A6 归属/转交/离线拒绝 | 完成（verifier 2 轮 FAIL→PASS；core 8/0 + server 3/0；workspace 258/0；merge `e2de508`；tag `s9.a6`；链已停） | 等待用户确认 B1；确认后读 `s9/prompts/units/b1.md`，开分支 `s9/b1-concurrency` |
| 2026-12-14 | B1→B4 链编排 | 用户授权；新建 `chain-b1-b4.md` + `b1.md`–`b4.md`；`CHAIN`=`enabled=1,next=S9.B1`；B1 已排期 02:26 | 等 B1 会话；启动读 `s9/prompts/units/b1.md`，开分支 `s9/b1-concurrency` |
| 2026-12-14 | S9.B1 30 人并发 | 完成（30min PASS；首跑 2×503 退回修复 1 次；verifier 2 轮 PASS；full-gate PASS；tag `s9.b1`） | 等 B2 会话；启动读 `s9/prompts/units/b2.md`，开分支 `s9/b2-attachments` |
| 2026-12-14 | S9.B2 附件服务端/协议 | 完成（24 用例；verifier 2 轮 FAIL→PASS，F1 旧 `/blob` 已修；workspace 287/0；full-gate PASS；tag `s9.b2`） | 等 B3 会话（07:15）；启动读 `s9/prompts/units/b3.md`，开分支 `s9/b3-attachment-client` |
| 2026-12-14 | S9.B3 附件客户端 | 完成（15 用例；verifier PASS + delta PASS；F1–F6 已修；workspace 302/0；full-gate PASS；merge `e8baf90`；tag `s9.b3`） | 等 B4 会话（12:43）；启动读 `s9/prompts/units/b4.md`，开分支 `s9/b4-dr` |
| 2026-12-14 | S9.B4 容灾实现 | 完成（14 用例；verifier FAIL→修复→PASS；workspace 316/0；full-gate PASS；drill 8/8；merge `05a5138`；tag `s9.b4`；B1→B4 链终点已停） | 等待用户确认 S9.12；确认后再按 ROADMAP 生成任务包，不预排、不并行 |
| 2026-12-15 | S9.12 整合与报告 | 完成（合并校验、全量门禁 PASS、根 STATUS/报告 §4/§8/§10/§11 回填、tag `s9`） | S9 已收口；新需求先更新契约与需求基线再立项 |

## 5. 已知小尾巴

- 0B 待 A1 前确认（见 `design/attachments.md` §8）：D7 内部附件扩展授权（本期按 STATE admin-only；admin/director/manager 白名单需裁定）、D10 用户配额默认 20GB、标准错误码是否扩展（413/416/429/503/507 暂用 422/403/500+reason）、E15 `content_hash` 全局唯一在多租户下的边界、同 uid 读 server key、下载令牌 60s 重放窗口、memfd 兼容、B4 RPO 实测。
- 0B 评审 3 轮，超出“1 次退回”契约（第 3 轮仅 F6/F7 定向修复）；原因与计量见 `evidence/0b/CONTEXT.md`。0C 任务包应预置错误码/迁移/授权口径，目标 ≤2 轮。
- 根 `docs/STATUS.md`、`deliverables/施工与验收报告.md`、`docs/S8.4-B-同步协议映射.md` 还有 3 处“托盘立即同步未实测/部分”的旧口径；S8.4-B 证据 `c43f419` 已证明 PASS。建议在 S9.12 整合时一并修正，避免现在碰旧工作流文件。
- `identity.md` 验收矩阵 34 条（17 正 / 17 反）结果列均为“待实现”，A1–A6 需逐条落用例；设计期未跑 cargo/Web。
- 顶层 0A 的计量见 `evidence/0a/CONTEXT.md`：单文件计 18 次、编排 8 次；结论为单元大小合适。
- 0C 设计残余（B4a 首日处理，见 `design/dr.md` §8/§9）：MinIO versioning 7d、WAL 增量是否列 B4c、242.42Mbps 恢复带宽的书面降级、`dr` feature default-on、sidecar v2 升级；另 B4a 需补 `prune_backup_dir` 的 pending 参数、`last_ok/last_full_ok` 更新语义、`put_if_absent` 单写者措辞。
- 0C 已知边界：identity+恢复码同失不可恢复；server 沦陷可投毒、root 可读删除凭据；单异地目标 SPOF；首次 200GB 播种@20Mbps≈22.2h；SFTP rename 竞态窗口需实测。
- B4 拆分按 `design/dr.md` §9：B4a 基础/后端/密钥/测试环境，B4b 恢复/监控/演练，B4c WAL 增量（待定）；附件容灾仍依赖 B2。
- A1 幂等 `sync_applied.result_json` 明文保留临时密码 24h（design §3.1 重放契约）；S9.12 安全复核后保留该契约、未改一次性令牌，风险写入报告 §11.1。
- S9.12 收口残余：未测清单见报告 §10.2（真实 S3/MinIO/SFTP、200GB 恢复带宽、真实 systemd OnFailure、桌面 GTK 自动化、真实 TCP 双端身份/归属/附件联调、客户端 200MB e2e、内部附件查看器等）；`scripts/static_check.py` 与 `kit/scripts/verify.py` 改用 `os.walk` 剪枝 target/node_modules（输出不变，非业务逻辑变更）；`desktop/src-tauri/Cargo.lock` 已按 S9 新增依赖（crm-server 的 age/object_store/ssh2/tar 等）同步，否则 `--locked` 桌面构建会失败。
- A1 已知小尾巴：`revoke-all` 审计 entity_type=session 但 entity_id 用 user_id；自降权只靠 last-admin 兜底；缺“禁用即吊销 session+device / 团队移动子树 path / down 4→3 / 设备重注册撞主键”测试。均记录在 `evidence/a1/REVIEW.md`。
- A2 已知小尾巴：last-admin 统计依赖 `listUsers(status=active,limit=200)`，>200 时偏保守禁用且次级请求失败整页不渲染；编辑弹窗角色下拉可绕过行内 last-admin 禁用（server 409 兜底）；列表设备数为逐行 `getUser` 的 N+1；审计弹层只取最新 50 条再客户端过滤；团队 CRUD 面板未做。见 `evidence/a2/REVIEW.md`。
- A3 已知边界：`/auth/me` 的 `permissions_epoch` 取 max(permission, identity:global)（A1 用例证明必要，与设计“identity:user ?? global”略偏）；`identity_apply` 删除为整行墓碑 upsert（依赖整行 payload）；role 无管理写路径（测试用 append_change 补 role 行）；A1 无团队 DELETE（停用仅 active=0）；身份 >500 人分页与真实 TCP 双端联调未做（属 A5/A6）。见 `evidence/a3/REVIEW.md`。
- A4 非阻断边界（`evidence/a4/REVIEW.md`）：桌面 online 仅看 `server_url` 非空、refresh 失败被吞仍 ReadWrite（真断网不触发只读）；device token 未闭环（sync 仍读 env/DB remote_token，迁移 profile 的 `dev-` 非 ULID 且未注册）；新 profile 无恢复码、文件回退仍记 `key_source=secret-service` 且落 `secrets/`；HTTP 契约测试为自写 axum 复刻而非 `crm_server::router`；第二实例用 core 子进程覆盖锁原语、未 spawn 桌面二进制。前两条建议 A5 同步 actor/token 时处理。
- A5 已关闭 F1/F2/F3；残留边界（`evidence/a5/REVIEW.md`）：清空 phone 发 null 但 server `AccountPatch.phone: Option` 视为未提供（白名单外，未清空）；`ownerFullAllowed/maskMobile` 暂无生产调用点/无 Web 单测（白名单不含测试文件）；手机全码仍只经 export 验证、HTTP `/contacts/:id` 未覆盖；epoch 仅成功 `/auth/me` 后检出（持续聚焦无 401/403 不主动刷新）；viewer 写金额整体 rejected（无 M1.U，字段级忽略用 rep 验证）；`precheck_write` 未接 sync 入队点/桌面调用；export 对 viewer 主联系人手机全掩码属 S7 既有口径。
- A6 残留边界（`evidence/a6/REVIEW.md`）：F4 `/sync/rejected` 读 server 侧 `sync_entity`（客户端表），独立部署恒空，UI 可见未端到端证明（真实桌面双端/TCP 未做）；F6 合同端点用父客户「当前」row_version 回传，对客户端陈旧 `parent_base_row_version` 无效（规格层缺口，建议后续补字段）；F7 push 仅在 `to_apply` 含 `team_id` 时强制覆盖（不含时不校验不一致）；F8 过时注释/重复 denied 审计未清理；`web/src/i18n.ts` 白名单外改动经 verifier 判定必要且最小（R-017 禁 TSX 硬编码中文）。
- B1 残留边界（`evidence/b1/REVIEW.md`/`IMPL.md` §5）：`auth.rs`（白名单外）每请求仍用无界写锁读会话，读并发在鉴权段轻微串行；外部持写锁的端到端 503 未测（用 `state.write()` 映射覆盖）；读池固定 4、`CRM_READ_POOL=0` 退化写连接；P99≈1.1s 属偶发检查点/存储停顿（门槛按 P95，30min 内 0 个 5xx）；push 丢更新未单独核验；`core/examples/s2_evidence.rs:117` 仍写死 `MIGRATIONS.len()==2`（不在测试路径）。
- B1 迁移版本机制债务：`MIGRATIONS` 按数组下标计 user_version，0006 当前为 version 5（0005 号段按 0B 预留 B2 附件）；B2 加 0005 时文件名与版本号会错位，且 `s2_migration`/`smoke`/`s9_profiles`/`s9_user_admin`/`s8_backup` 的版本期望需再 +1，建议 B2 前先决定是否改为按文件名前缀解析版本。
- B2 已按「0005 追加在 0006 之后、user_version=6」落地并修正 5 个测试期望（表数 38→44）；**版本机制债务仍在**：B3 若加 `0006_attachment_client` 会再次错位，建议 B3 先改为显式版本数组或按文件名解析。
- B2 残余（`evidence/b2/SUMMARY.md` §4）：下载流 `poll_next` 同步 I/O、complete/put 在写锁内文件 I/O（B4 压测）；下载令牌/限流/KEK 轮换/孤儿扫描/quarantine/reverify（B3/B4）；`since=0` 快照无分页；旧上传不产 ref/change_log（B3 后旧 `/blob` 410）；0005 单步 down→up 不可重放；旧上传审计非原子、旧下载仅 v0；`client_ip` 暂信任 XFF（仅审计追溯）。
- B2 口径：内部附件 admin-only 与 `rules.rs` `/auth/me.fields.internal_attachment`（manager/director=full）不一致，UI 预判待 B3/A5 统一；错误码未扩 413/416/429/507，按 design §3.3 映射 422/403/409/500+reason。
- B3 残留（`evidence/b3/REVIEW-round2.md`/`FIX.md`）：desktop `HttpAttachmentTransport` 整响应入内存（200MB 峰值，无流式）；internal 在线读取 `attachment_read_internal` 经 IPC base64 进 WebView（仅内存，生产查看器应改 memfd/管道）；401 refresh 未接（按永久失败）；配额 `quota_exceeded` 只报告、引用中 blob 绝不淘汰；真实 HTTP 200MB e2e 与 kill -9 演练未跑；`read_partial` 全量解密入内存；每轮并发只取 N 条（单线程预算语义）。
- B3 状态持久化复用 `sync_state`（`att_state:*`/`att_cache:*`/`att_prefetch`），未新增表；迁移版本机制债务仍在（B3 未加迁移）。
- B4 残余（`evidence/b4/SUMMARY.md` §5/`REVIEW.md` §3）：真实 S3/MinIO、SFTP、TLS/CA/IAM、host key/rename 竞态未测（无凭据）；200GB 与 242.42Mbps 仅公式核算（`degraded_full_blob`）；真实 systemd `OnFailure` 与生产库 E19 `action=restore` 未接；webhook 只有 http 无 HMAC；staging 快照丢失且 blob 集变化时 sidecar 仍可能撞 `E_DR_IMMUTABLE`；S3 CA 依赖系统信任库（object_store 0.11 限制）。S9.12 整合时把真实后端/带宽/OnFailure 作为剩余未测清单。

## 6. 开工前检查

- 确认没有其他会话在改同一仓库（0C 已收口，工作区仅 `s9/` 文档改动）。
- `git rev-parse s8.4d` = `c4a69d9`。
- 不在 `crm-car-design/` 下读写。
- 代码单元从当前 master 开分支 `s9/<unit>`；不直接改 master。
- 设计单元（0A/0B/0C）只改 `s9/` 文档，可直接在 master 提交。
- 链状态在 `s9/queue/CHAIN`（git 忽略）：`enabled=0, next=none`；S9 全部单元（含 S9.12）已收口；未排期后续单元。
