# STATUS · CRM-Car 施工状态

> 唯一进度源：本文件「当前阶段」+ `docs/R-MATRIX.md`。中断后从「当前阶段」续跑。
> 本次交接点：**0.2.0 平台客户端与发行**（2026-12-17）。在 S9 收口（tag `s9`）与 `v0.1.0` 发行基础上，
> 合并 UI 质量修复并新增 Windows/Android **在线客户端**；完整历史见下文各阶段记录。
> S0–S8.4-D 与 S9 的 0A–0C/A1–A6/B1–B4 全部收口；S9.12 完成整合、根 STATUS 与报告 §4/§8/§10/§11 回填。未测项见报告 §10.2，S9 过程证据见 `s9/STATE.md` 与 `s9/evidence/`。

## 元信息

| 项 | 值 |
|---|---|
| 工作区 | `/mnt/persistent/DSH NEXT/CRM-Car` |
| 交接时间 | 2026-12-15（Asia/Shanghai）S9 收口 |
| 执行者 | DSH 会话 `lead` |
| 需求基线 | `requirements/需求想法细节.txt` sha256 `758112c349ad4cfc50891887949e9f590c67efbf817f675879c7d86ee5f28d11`（637 行 / 33496 字符） |
| 技术栈 | A2：Tauri 2 + Rust 领域核 + React/TS；Cargo workspace + pnpm |
| 交接 tag | `s9`（S9 收口；`s9.b4`…`s9.0a`、`s8.4d`、`s8.4b`、`s8.4`、`s8.3`、`s8.2`、`s8.1`、`s8`、`s7`…`s0-s1` 保留可回退） |

## 当前阶段

**0.2.0 平台客户端与发行**（2026-12-17）。

- 分支：`fix/ui-quality-remediation`（commit `730d525`）与遗留修复 `35c98aa` 已合并到 `master`；
  平台客户端变更所在分支 `feat/platform-clients` 在收口时合并。
- 新增 `windows/src-tauri/`（Tauri 2 在线客户端，NSIS）与 `android/src-tauri/`（Tauri 2 mobile，universal APK）；
  共享 `web/dist`，登录页可配置自托管服务器地址。
- 服务端 CORS 增加 Tauri WebView 来源与 `CRM_CORS_ORIGINS`；
  `web/index.html` 的 CSP `connect-src` 调整为允许 `http:`/`https:` 以支持在线客户端连接任意自托管服务器。
- Android 17+ 请求 `ACCESS_LOCAL_NETWORK` 运行时权限；Android 客户端在 API 37 x86_64 模拟器完成
  安装→权限→服务器地址→登录→强制改密→账户页的实测。
- 版本提升到 `0.2.0`；`scripts/release.sh`、`scripts/release-clients.sh`、`scripts/release/assemble-release.sh`
  与发行文档纳入客户端产物。
- 平台客户端范围：Windows/Android 为**在线**客户端，不含本地 SQLCipher/离线 profile/Windows DPAPI；
  完整本机离线能力仍只在 Arch Linux 桌面端。未测边界见 `docs/release/KNOWN-LIMITATIONS.md` §5。
- 验证：`cargo test --workspace` 317 passed / 0 failed；Web 45 passed / 9 files；desktop 9 passed；
  Windows 壳 2 passed；Android 壳 2 passed；`cargo fmt` 全部通过；静态审计 `ok=true`；
  `verify.py --selftest` / 主报告均 exit 0、硬错误 0；docs checker PASS（path_refs=1406、links=160）；
  `bash scripts/release.sh` exit 0（853s）、`assemble-release.sh` 与 `--verify` PASS。
- 证据：`deliverables/evidence/platform-clients/`（截图 + `gate.txt`）、
  `deliverables/平台客户端与0.2.0发行报告.md`；`release/STATE.md` 与 GitHub Release
  <https://github.com/cloudy-wong/crm-car/releases/tag/v0.2.0> 记录最终发布（6 项资产，tag `v0.2.0` → `0d7d01f`）。

**S9 收口**。S0–S8.4-D 与 S9 全单元门禁已复跑；30 人并发、附件分块同步与方案 C、S3/SFTP 容灾 B 档已完成；HA 自动切换、deb/rpm/AppImage 不在 S9 范围（Windows/Android 在线客户端于 0.2.0 阶段另行新增）。

已完成并留有证据：

- S0：`docs/R-MATRIX.md` 登记 18 条 R / 80 条验收用例；非目标 N1–N6、Q1–Q8、冲突裁定 C1–C7 已记录。
- S1：monorepo（`core/`、`server/`、`web/`、`desktop/`、`migrations/`、`scripts/`）；6 端口；ULID/金额/时间基础类型；错误码；迁移框架；CI 可复现命令。
- S2：22 张业务表 + 13 张支撑表、19 个条件唯一索引、11 个只追加/单值列触发器；`change_log` 只追加；迁移 up→down→up 可逆；SQLCipher 4.5.7 + openssl；`strings` 明文 0 命中。证据：`deliverables/evidence/s2-gate.txt`。
- S3：设备注册、push/pull、`since`/`seq` 游标、`row_version` 乐观锁、`base_fields` 字段级不相交合并、`conflict` 表与裁决、墓碑、字段裁剪、`change_id` 幂等。证据：`deliverables/evidence/s3-gate.txt`（68 PASS / 0 FAIL）。
- S4：统一写入链 `M7 鉴权 → M10 审计 → M11 缓存失效`（同事务、审计失败整体回滚）；RBAC/scope 服务端裁剪；viewer/rep 字段掩码；不可见字段静默忽略 + `audit(result=denied)`；只追加触发器；登录/会话/设备 token 绑定与 401/403。证据：`deliverables/evidence/s4-gate.txt`（真实 TCP 19 PASS / 0 FAIL）、`core/tests/s4_cross_cutting.rs`、`server/tests/s4_auth_scope.rs`、`core/tests/r002_write_chain.rs`、`server/tests/r015_auth.rs`、`server/tests/r016_permissions.rs`。
- S5：客户层级 ≤5 禁环（含子树移动深度级联）、状态机 A/B 正反例、BR-01 去重四类键、BR-02 合并（逐字段裁决/七类引用/归属确认任务/7 天撤销）、BR-05 自动转客户、BR-06 赢单校验、E04 阶段历史只追加。证据：`deliverables/evidence/s5-gate.txt`（全量 118 passed；S5 定向 40 条）、`core/tests/s5_master_data.rs`（7 条）、`core/tests/r009_dedupe_merge.rs`（11 条）、`core/tests/r003_hierarchy.rs`、`r004_account_state.rs`、`r005_opportunity_state.rs`、`r010_win_validation.rs`。
- S6：合同状态机 C 6×6 矩阵（8 允许/28 拒绝、terminated 必填 reason）、任务状态机 D 4×4 矩阵（done→open 仅本人 24h、expired 自动且不可回）、明细行合计差 >0.01 阻断/≤0.01 校准（创建与替换同守卫）、BR-03 提醒（到点通知+`audit(notify)`、免打扰顺延、同任务 24h 一次、终态不提醒）、BR-04 停滞（S1=14d/S2=21d/S3=14d、同阶段一次、frozen/amount=0 跳过、阶段变更复位）、BR-05 回归。证据：`deliverables/evidence/s6-gate.txt`（全量 133 passed；S6 定向 36 条；静态审计 ok=true）、`core/tests/s6_followup.rs`（12 条）、`core/tests/r006_contract_state.rs`（4 条）、`core/tests/r018_contract_lines.rs`（7 条）、`core/src/followup.rs`。
- S7：自定义字段 12 型（正反例、必填、ref 存在性、单实体 50/索引 8 上限）、BR-16（仅 indexed、单次 ≤3、超限返回 `available_fields`）、E18 视图（私有/team/all、无权列剔除、字段删除 invalid）、BR-11 服务端搜索（前缀+包含、权重+last_activity、50 条、单字符仅前缀、500ms 降级）、附件 blob（SHA-256 去重/ref_count、200MB、内部附件 403、7 天清理）、导入三段（预检只写 E20/E21、四键判重、5000 行/块整批回滚、update 不覆盖 owner/status/created_at、errors.csv、>50% 中止、24h 映射复用）、导出（UTF-8 BOM、视图列/过滤含自定义字段、服务层掩码、>5 万 admin 确认+audit、不含附件二进制）、批量（200/201/越权/引用跳过 + 四动作）。证据：`deliverables/evidence/s7-gate.txt`（全量 151 passed；S7 定向 39 条；Web 13 条；静态审计 ok=true；verify.py 硬错误 0）、`core/tests/s7_extensions.rs`（13 条）、`server/tests/s7_extensions_api.rs`（5 条）、`web/src/s7.test.ts`（3 条）、`core/src/search.rs`。
- S8：12 指标 M-01…M-12（M-11 用 E19 status 变更 + 窗口首日快照，不新增表）、10 图表 C-01…C-10 与 Web 12 卡/10 图、CSV/PNG 导出与下钻、指标缓存 5min+epoch 失效；双端同步端到端（桌面本地 SQLCipher + Web 会话 + 冲突裁决）；加密复核（strings/配置扫描/恢复码）；六项 P95 全达标（报表 1371.9ms）；VACUUM INTO 加密备份 + 清单校验恢复演练。证据：`deliverables/evidence/s8-gate.txt`（全量 164 passed；S8 定向 24 条；双端 17 PASS；备份清单一致；静态审计 ok=true；verify.py 硬错误 0）、`core/tests/s8_analytics.rs`（8 条）、`core/tests/s8_backup.rs`（4 条）、`server/examples/s8_dual_end.rs`、`core/src/backup.rs`、`web/src/s8.test.tsx`、`deliverables/perf.json`。
- S8.1：XLSX 导入（`calamine` 读首表，复用预检/5000 行块/整批回滚）与 XLSX 导出（`rust_xlsxwriter`，`/export/accounts.xlsx`，复用视图列/过滤/服务层掩码）；补 s8_1_xlsx 3 条、s8_1_xlsx_export 2 条、Web XLSX 接线 1 条；报告 §0 元信息修正为「S0–S8 已收口，未测项以 §10 为准」；新增 `docs/Tauri-手测清单.md`（6 步；当时误判无显示服务器，S8.2 已纠正）。证据：`deliverables/evidence/s8.1-gate.txt`。
- S8.2：`sync_status` 改注入 `now`（FixedClock 用例）；Secret Service 生产路径改为 PAM/显式 `CRM_KEY_FILE`（0600/0400）/systemd 凭据，session collection 仅 `CRM_ALLOW_SESSION_COLLECTION=1` 降级；`crm-backup tick` 每日全量+每小时快照（幂等/保留/清理）与 `scripts/systemd` timer/cron；真实 Chromium 159 验证 PNG 导出；Tauri 在 KDE Wayland 启动窗口并渲染登录页。证据：`deliverables/evidence/s8.2-gate.txt`、`deliverables/evidence/png/chart-export.png`、`deliverables/evidence/tauri-manual/02-tauri-window.png`。
- S8.3：桌面改为**内嵌 axum 本地服务 + 本地 SQLCipher**（窗口加载 `127.0.0.1:18787`，Web dist 由本地服务提供）；修复默认 `fetch` 未绑定 `Window` 的登录 bug；详情增加名称/电话/行业编辑；6 步手测全部执行（登录/改密/列表搜索/详情编辑/冲突裁决/CSV+XLSX 导出）；删除改为校验 `base_row_version`（缺失或不一致进 conflict，不静默覆盖）；备份新增 15 分钟 slot（`--slot-minutes 15`，全量快照）；`verify.py` 测试计数改为文件+函数双口径；`cargo fmt` 全仓。证据：`deliverables/evidence/tauri-manual/S8.3-手测记录.md`、`s8.3-gate.txt`。
- S8.4-A：`core/src/files.rs::DiskFiles` 实现 `Files`（内容寻址键、原子写、0600、路径穿越拒绝），desktop 注入替换 `MemoryFiles`；上传→关闭→重启→下载 SHA-256 一致，磁盘 90B 密文、明文探针 0。Web `downloadBlob` 检测 Tauri 后把字节交 `save_export_file`，Rust 用 GTK 保存对话框真实落盘；CSV 改 Blob 保留 BOM；命令 ACL/capability 与 debug 资源解析修复。证据：`deliverables/evidence/tauri-manual/S8.4-手测记录.md`、`s8.4-gate.txt`。
- S8.4-B：新增 `core/src/sync_client.rs`（pull 应用/字段级合并/冲突/墓碑/push 队列与 `change_id` 幂等）与 `core/src/store/sync_apply.rs`（同步落库，保持 store 边界）；迁移 0003 加 `sync_state/sync_entity/sync_conflict`。server pull 支持 `include_own=1` 拉回自身 push 的规范结果；本地冲突表直接驱动既有冲突页，裁决后按服务端快照重建基线再 push。桌面读 `CRM_SYNC_SERVER/CRM_SYNC_TOKEN` 启动后台循环（默认 30s）、托盘“立即同步”、本地 `POST /sync/run`；断网只写 `last_error`，本地 CRUD 不受影响。设计：`docs/S8.4-B-同步协议映射.md`。证据：`core/tests/s8_4_sync.rs` 7 条、`scripts/s8_4_sync.sh`（15 PASS）、`scripts/s8_4_desktop_sync.sh`（8 PASS）、`s8.4-gate.txt`。
- S8.4-D：先调研再实现。结论：SQLCipher 无公开页级增量 API；`VACUUM INTO` 虽保留 salt 但重写页、无法接源 WAL（实测 598016B 中 595732B 不同，源 WAL 直接报 malformed），外部 restic/borg/rsync 属运维层且对重写密文去重收益近 0；可用路线是“原始主库 base + WAL 后缀段”。实现 `incremental_slot_tick`/`restore_incremental`/`verify_incremental`：`BEGIN IMMEDIATE` 内复制 base、之后只追加 WAL 后缀，逐段 SHA-256/偏移校验，恢复后比对清单；checkpoint/salt 变化/跨日/段数上限/主库变化但 WAL 为空时重建 base（`kind=base`，不叫增量）。CLI `incremental-tick|restore|verify`，systemd 改用增量。设计 `docs/S8.4-D-页级增量设计.md`；证据 `core/tests/s8_4_incremental.rs` 6 条、`scripts/s8_4d_evidence.sh`、`deliverables/evidence/s8.4d-gate.txt`。

## S9 收口（2026-12-15）

S9 契约与唯一进度源为 `s9/EXECUTION-CONTRACT.md`、`s9/STATE.md`；各单元证据在 `s9/evidence/<unit>/`。

| 单元 | 结果 | 关键证据 |
|---|---|---|
| 0A/0B/0C 设计 | 完成 | `s9/design/{identity,attachments,dr}.md`，独立评审 PASS；tag `s9.0a`、`s9.0b`、`s9.0c` |
| A1 用户管理 API | 完成 | `server/tests/s9_user_admin.rs` 21；`s9/evidence/a1/`；tag `s9.a1` |
| A2 用户管理 UI | 完成 | `web/src/s9_user_admin.test.tsx` 10；Web 30；`s9/evidence/a2/`；tag `s9.a2` |
| A3 身份同步 | 完成 | core 7 + server 1；`s9/evidence/a3/`；tag `s9.a3` |
| A4 桌面 profile | 完成 | core 9 + desktop 8；`scripts/s9_profile.sh`；`s9/evidence/a4/`；tag `s9.a4` |
| A5 权限/掩码对齐 | 完成 | core 5 + server 9；`s9/evidence/a5/`；tag `s9.a5` |
| A6 归属/离线拒绝 | 完成 | core 8 + server 3；`s9/evidence/a6/`；tag `s9.a6` |
| B1 30 人并发 | 完成 | `scripts/s9_load.sh` 30min PASS（131,694 请求 / 73.14 rps / 0 错误 / 0 5xx / 0 lost）；`deliverables/evidence/s9-load.json`；tag `s9.b1` |
| B2 附件服务端/协议 | 完成 | `server/tests/s9_attachments.rs` 24；0005 六表 + v0 回填；`s9/evidence/b2/`；tag `s9.b2` |
| B3 附件客户端 | 完成 | `core/tests/s9_attachment_client.rs` 15；`s9/evidence/b3/`；tag `s9.b3` |
| B4 容灾 | 完成 | `server/tests/s9_dr.rs` 14；`scripts/s9_dr_drill.sh` 8/8 PASS；`s9/evidence/b4/`；tag `s9.b4` |
| S9.12 整合 | 完成 | 全量门禁 PASS；根 STATUS/报告 §4/§8/§10/§11 回填；tag `s9` |

- 全量门禁（S9.12）：`bash s9/scripts/full-gate.sh 12` → workspace 316 passed / 0 failed、Web 30、desktop 8、tsc/fmt 0、static ok=true checked=14、verify 硬错误 0；日志 `s9/evidence/12/`。
- 迁移当前 `user_version=6`（0004 身份索引、0005 附件六表、0006 性能索引；0005 注册在 0006 之后），全量 down→up 可逆。
- S9.12 修复仓库扫描性能：`scripts/static_check.py` 与 `kit/scripts/verify.py` 改用 `os.walk` 在进入目录前剪枝 `target/node_modules`，避免 `rglob` 遍历 43G target 导致门禁超时；输出不变。
- 未测/残余见报告 §10.2 与 `s9/STATE.md` §5；代码分支 `s9/a1…b4` 已全部并入 master。

## S5 已补齐的实现缺口（详见报告 §6.14）

1. **子树移动只校验节点自身层深**：新增 `rules::validate_subtree_depth`，并同一事务内按 delta 级联后代 `depth` + 补 `change_log`；用例 `test_s5_subtree_depth_guard`。
2. **merged 客户可被普通修改/删除**：`update_account`/`delete_account` 增加 merged 只读拒绝；用例 `test_br02_merged_source_readonly_and_remerge_rejected`。
3. **可手工迁入 merged**：状态机 A 增加「merged 只能由合并产生」全局拒绝；用例 `test_s5_account_transition_matrix`。
4. **合并忽略逐字段裁决**：`merge_accounts` 实现 12 字段默认保留/空值补齐/冲突点选，`target_before/prev_statuses` 入 E22 供撤销；用例 `test_br02_field_decision_fill_and_override`、`test_br02_undo_restores_fields_and_status`。
5. **归属确认任务范围错误**：原按目标名下全部未终结商机建任务；改为只为源商机、发给原 owner；用例 `test_br02_open_opportunity_owner_kept_and_task_only_for_source`。
6. **BR-05 未看合同金额、无 system 来源、重复任务**：补金额 ≤0 不触发、`system:BR-05` 审计原因、复活任务 rule_key 幂等；用例 `test_s5_br05_*`。

## S6 本阶段补齐的实现缺口（详见报告 §6.14）

1. **阶段变更未复位 is_stale**：`transition_opportunity`、`undo_win` 原只更新阶段字段，旧阶段 stale 标记会带入新阶段；改为同时置 `is_stale=0`；用例 `test_s6_br04_stage_change_resets_stale_and_allows_new_stage_task`。
2. **BR-03 提醒未实现**：新增 `core/src/followup.rs::run_due_reminders`，到点任务经 `Notifier` 端口通知并写 `audit(action=notify, reason=system:BR-03 key=...)`；免打扰（UTC+8 20:00–08:00 与周末）顺延、同任务 24h 一次、终态不提醒；3 条用例。
3. **BR-04 停滞未实现**：新增 `followup::mark_stale_opportunities` + `store::mark_stale_and_create_task`；S1/S2/S3 阈值可配，置 stale 并生成 `rule_key=stale:{opp}:{stage}` 任务（写 task `change_log`/epoch），frozen/amount=0 跳过，同阶段幂等；3 条用例。
4. **静态审计分层**：BR-04 的 UPDATE 落在 `store/opps.rs` 而非 `followup.rs`，满足「store 之外无业务表 raw UPDATE」；`python3 scripts/static_check.py --repo .` ok=true。

## S4（历史）补齐的实现缺口（详见报告 §5）

## S7 本阶段补齐的实现缺口（详见报告 §7.9）

1. **服务端搜索缺失**：Web 只过滤已加载的前 200 条；新增 `core/src/search.rs`（BR-11 前缀+包含、权重+`last_activity_at`、50 条、单字符仅前缀、500ms 降级、空结果提示）与 `GET /search`，Web 改走服务端。用例 `test_s7_search_*` 3 条。
2. **视图无 scope/列表/invalid、无权列硬编码**：新增 `store::list_saved_views`/`get_visible_saved_view`/`delete_custom_field`，按 actor 剔除 `internal_note`、无权金额列与 `visible_roles` 不含当前角色的自定义字段；删除字段同事务把引用视图置 `is_invalid=1`。用例 `test_s7_saved_view_scope_columns_and_field_delete_invalid`、`test_s7_custom_values_api_visibility_and_delete_invalidates_view`。
3. **导入 E21 先于 E20 触发 FK 失败**：预检改为先建 E20 再写 E21；判重从只按 norm_name 扩到四类键；提交改外层事务 + 每 5000 行 SAVEPOINT，任一块校验/写入失败回滚全部并置 `rolled_back`；update 补 name 且仍不覆盖 owner/status/created_at。用例 `test_s7_import_*` 5 条。
4. **附件无列表/7 天清理、200MB 判断不可单测**：新增 `list_attachments`/`purge_attachments`（软删 >7 天且 ref_count=0）/`check_attachment_size`；`Files::remove_blob` 默认方法。用例 `test_s7_attachment_*`、`test_s7_blob_api_*`。
5. **导出自定义字段列/过滤为空、确认后仍 LIMIT 50001**：按 E16 类型拼 `value_*` 过滤，逐账户取 `custom_values_for` 填列，admin 确认后全量导出；税号/手机仍服务层掩码。用例 `test_s7_export_custom_filter_and_column`。
6. **BR-16 超限无可用字段清单**：`rules::validate_custom_filters` 增加 `available_fields`（仅 indexed）与 `max/used`；未索引字段单独拒绝。用例 `test_s7_br16_filter_limit_returns_available_fields`。
7. **ref_user/ref_account 只校验 ULID 格式**：补用户必须 active、客户必须存在；另补 `min/max_value_cents`。用例 `test_s7_custom_required_and_ref_existence`。

## S4（历史）补齐的实现缺口（详见报告 §5）

1. **sync push 可盲写不可见字段**：`update_account` 对 `internal_note` 有忽略逻辑，但 `sync::push` 会把 rep 推来的 `internal_note` 直接落库。新增 `rules::hidden_write_fields`，push 时过滤不可见字段，其余字段照常走写入链，并另写 `audit(result=denied)`；只含不可见字段的 push 仍先过 M7，避免被忽略绕过角色校验。
2. **机会/合同详情缺 scope 校验**：`GET /opportunities/{id}`、`GET /contracts/{id}` 只做字段掩码、不校验数据范围，rep_b 可读到别团队记录（名称等）。补 `scope_allows` → 403 `DENIED`；`GET /opportunities` 列表补 scope 过滤。
3. **掩码字段名错误**：商机/合同的币种列是 `currency`，`mask_entity_json` 删的是不存在的 `amount_currency`。改为随金额一起移除，与写路径 `hidden_write_fields` 同口径。
4. **denied 审计缺字段明细**：`audit_denied` 原先覆盖调用方 `reason`；改为「通用原因：字段明细」，denied 行可区分角色拒绝与字段级忽略。
5. **冲突裁决可盲写不可见字段**：`resolve_conflict` 的「保留客户端 / 逐字段选择」直接应用冲突快照，绕过 push 的可见性过滤。补 `hidden_write_fields` 过滤 + denied 审计，并加 `test_s4_conflict_resolution_cannot_write_hidden_fields`；只含不可见字段的裁决仍先过 M7。

## 本次交接复跑结果（2026-12-13，S7 收口）

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace` | **151 passed / 0 failed**（exit 0；S7 新增 18 条：s7_extensions 13 + s7_extensions_api 5） |
| S7 门禁脚本 | `bash scripts/s7_evidence.sh` | **S7 定向 39 条全绿 + Web 13 条 + 静态审计 ok=true + verify 硬错误 0**；`deliverables/evidence/s7-gate.txt` |
| S7 定向用例 | r001 3 / s7_extensions 13 / r011 4 / r017 4 / r015 6 / r008 4 / s7_extensions_api 5 | 39 passed（12 型/BR-16、视图/搜索、附件、导入导出、批量） |
| S6 回归 | `cargo test --workspace` 内 s6 用例 | `s6_followup` 12 passed（S7 改动后仍绿） |
| S5 回归 | `cargo test --workspace` 内 s5 用例 | 7 passed |
| S4 回归 | `bash scripts/s4_evidence.sh`（S7 交接复跑） | 19 PASS / 0 FAIL |
| S3 回归 | `bash scripts/s3_evidence.sh`（S4 交接时复跑） | 68 PASS / 0 FAIL（S7 未改同步层） |
| Web 测试 | `pnpm --dir web test` | **13 passed / 0 failed / 4 个测试文件** |
| Web 类型 | `pnpm --dir web exec tsc --noEmit` | 无输出（通过） |
| 静态审计 | `python3 scripts/static_check.py --repo .` | `ok=true`，`failures=[]` |
| 报告自检 | `python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .` | 报告 44990 字符（12000–45000 内）、§1–§7 已收口、R 矩阵 18 行；**硬错误 0**；警告 1 项：`存在可执行测试`（启发式计数） |
| 脚本自检 | `python3 kit/scripts/verify.py --selftest` | `{"ok": true, "selftest": "good accepted / bad rejected"}` |

收口复核（2026-12-13 03:50）：`cargo test --workspace && python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .` 退出码 0，**151 passed / 0 failed**；verify.py `ok=true`、`hard_failures=[]`（警告 1 项：`存在可执行测试` 启发式计数）。S7 定向 39 条全绿、静态审计 `ok=true`，原始输出见 `deliverables/evidence/s7-gate.txt`。

## 本次交接复跑结果（2026-12-13，S8 收口）

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace` | **164 passed / 0 failed**（S8 新增 13 条：s8_analytics 8 + s8_backup 4 + sync_api 1） |
| S8 门禁脚本 | `bash scripts/s8_evidence.sh` | 全量 164 + S8 定向 24 + 双端 17 PASS + 备份清单一致 + Web 15 + 静态审计 ok=true + verify 硬错误 0；`deliverables/evidence/s8-gate.txt` |
| 六项 P95 | `bash scripts/perf.sh` | 列表 121.5ms / 搜索 110.9ms / 保存 29.2ms / 导入 11.2s / 报表 1384.3ms / 启动 204.6ms，六项全 PASS；`deliverables/perf.json` |
| 双端同步 | `bash scripts/s8_dual_sync.sh` | 17 PASS / 0 FAIL（桌面本地 SQLCipher + Web 会话 + 冲突裁决 rv1→rv5） |
| 备份恢复 | `crm-backup backup/verify/restore` | 清单一致；错误密钥/篡改/覆盖目标均拒绝 |
| Web 测试 | `pnpm --dir web test` | **15 passed / 0 failed / 5 个测试文件** |
| 报告自检 | `python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .` | 11 节完整、R 矩阵 18 行；**硬错误 0**；警告 1 项：`存在可执行测试` |

收口复核（2026-12-13 06:35）：`python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo . && bash scripts/perf.sh` 退出码 0；verify `ok=true`、`hard_failures=[]`（警告 1 项：`存在可执行测试`）；六项 P95 全 PASS：列表 124.0ms、搜索 112.1ms、保存 29.4ms、导入 11.0s、报表 1371.9ms、启动 221.4ms。

## 本次交接复跑结果（2026-12-13，S8.1 收口）

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace` | **169 passed / 0 failed**（S8.1 新增 5 条：s8_1_xlsx 3 + s8_1_xlsx_export 2） |
| S8.1 门禁脚本 | `bash scripts/s8_1_evidence.sh` | 全量 169 + S8.1 定向 5 + Web 16 + 静态审计 ok=true + verify 硬错误 0；`deliverables/evidence/s8.1-gate.txt` |
| XLSX 导入 | `cargo test -p crm-core --test s8_1_xlsx` | 3 passed（预检不写库/提交、坏文件/5 万行、块失败整批回滚） |
| XLSX 导出 | `cargo test -p crm-server --test s8_1_xlsx_export` | 2 passed（视图列/过滤/掩码、viewer 403、失效视图 422） |
| 六项 P95 | `bash scripts/perf.sh` | 列表 138.3ms / 搜索 120.8ms / 保存 7.4ms / 导入 15.3s / 报表 1467.9ms / 启动 182.4ms，六项全 PASS；`deliverables/perf.json` |
| Web 测试 | `pnpm --dir web test` | **16 passed / 0 failed / 5 个测试文件** |
| 静态审计 | `python3 scripts/static_check.py --repo .` | ok=true，failures=[] |
| 报告自检 | `python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .` | `ok=true`、硬错误 0；警告 1 项：`存在可执行测试` |

收口复核（2026-12-13 07:08）：`bash scripts/s8_1_evidence.sh` 退出码 0；全量 **169 passed / 0 failed**；S8.1 定向 5 条；Web 16 条；六项 P95 全 PASS（报表 1467.9ms ≤2000ms）；静态审计 `ok=true`；`verify.py` 硬错误 0。

## 本次交接复跑结果（2026-12-13，S8.2 收口）

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace` | **175 passed / 0 failed**（S8.2 新增 6 条：s8_backup +2、sync_api +1、bootstrap +3） |
| S8.2 门禁脚本 | `bash scripts/s8_2_evidence.sh` | 定向 17 条；真实 Chromium PNG 720×360；0600 key file 可读、0644 拒绝；备份 tick 幂等、restore 481ms；证据 `deliverables/evidence/s8.2-gate.txt` |
| 真实浏览器 PNG | `node scripts/png_export_check.mjs ...` | Chromium 159.0.8154.58，720×360，10,118 bytes；证据 `deliverables/evidence/png/chart-export.png` |
| 备份调度 | `crm-backup tick` + `scripts/systemd` | 每日全量 `daily/crm-20260601.db` + 小时快照 `hourly/crm-20260601T01.db`；S8.4-D 另加 `incremental/` WAL 页级增量链；15 万客户库 restore 481ms；RPO≤15min（增量正常时） |
| Web 测试 | `pnpm --dir web test` | **16 passed / 0 failed / 5 个测试文件** |
| 静态审计 | `python3 scripts/static_check.py --repo .` | `ok=true`，`failures=[]` |
| 报告自检 | `python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .` | 报告 44,674 字符（12000–45000 内）；**硬错误 0**；警告 1 项（`存在可执行测试` 启发式） |
| 桌面构建/启动 | `cd desktop/src-tauri && cargo build` | 成功；KDE Wayland 启动 1280×800 窗口、登录页渲染，截图 `deliverables/evidence/tauri-manual/02-tauri-window.png` |
| rustfmt 现状（S8.2） | `cargo fmt --check` | 已安装（1.11.0）；当时 62 文件/1109 hunk 未格式化；**S8.3 已 `cargo fmt` 清零** |

## 本次交接复跑结果（2026-12-13，S8.3 收口）

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace` | **177 passed / 0 failed**（S8.3 新增 s8_backup slot 1 条 + sync_api 删除冲突 1 条） |
| 桌面离线 6 步 | `CRM_DEV_EVAL=1 ./target/debug/crm-desktop` | 登录/改密/列表搜索/详情编辑/冲突裁决/CSV+XLSX 全部执行；`deliverables/evidence/tauri-manual/S8.3-手测记录.md` |
| 15 分钟备份 | `crm-backup tick ... --slot-minutes 15` | 同一 slot 幂等、保留策略；`slots/crm-YYYYMMDDTHHMM.db` |
| 删除冲突 | `server/tests/sync_api.rs::test_s8_3_stale_delete_conflict_and_resolution` | stale delete → conflict；保留服务端不删、保留本地写墓碑 + 1 条 op=delete |
| 格式 | `cargo fmt --all --check` + desktop fmt | 均 exit 0 |
| Web 测试 | `pnpm --dir web test` | **16 passed / 0 failed / 5 files** |
| 报告自检 | `verify.py --report ... --repo .` | `warnings=[]`、`hard_failures=[]`；报告 ≤45000 字符 |

## 本次交接复跑结果（2026-12-13，S8.4-A/C 收口）

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace` | **182 passed / 0 failed**（S8.4 新增 core 5：`files.rs` 2 单元 + `s8_4_files` 3 集成） |
| S8.4 门禁脚本 | `bash scripts/s8_4_evidence.sh` | **PASS**；全量 182 + S8.4 定向 3 + 桌面 7 + Web 20 + 静态审计 ok=true + verify 硬错误 0；`deliverables/evidence/s8.4-gate.txt` |
| DiskFiles | `cargo test -p crm-core --test s8_4_files` | 3 passed（重启读回、AES-GCM 密文/错误密钥、0600/路径穿越/无临时文件） |
| 桌面壳单测 | `cargo test --manifest-path desktop/src-tauri/Cargo.toml --offline` | 7 passed（safe name、原子写、密钥引导 5 条） |
| Web 测试 | `pnpm --dir web test` | **20 passed / 6 files**（新增 download 4 条：Tauri/浏览器/二进制/取消/错误） |
| Web 类型 | `pnpm --dir web exec tsc --noEmit` | 无输出（通过） |
| 静态审计 | `python3 scripts/static_check.py --repo .` | `ok=true`，`failures=[]` |
| 报告自检 | `python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .` | `ok=true`、`hard_failures=[]`、`warnings=[]` |
| 安装包 | `tauri build --bundles pacman` + `makepkg -f` | `crm-car-bin-0.1.0-1-x86_64.pkg.tar.zst`（7.6 MiB，sha256 `9536da1e…`）；真实 `pacman -U/-R`（隔离 root）见 `s8.4-install.txt` |
| 桌面手测 | 真实 Tauri 窗口 + AT-SPI/DBus | CSV 347B（`EF BB BF`）、XLSX 5728B（`PK`）、附件重启 SHA 一致、首启/托盘通过；`S8.4-手测记录.md` |

## 本次交接复跑结果（2026-12-13，S8.4-B 收口）

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace` | **189 passed / 0 failed**（S8.4-B 新增 `s8_4_sync` 7 条） |
| 同步集成用例 | `cargo test -p crm-core --test s8_4_sync` | 7 passed（双向、字段合并、冲突裁决收敛、丢响应幂等、墓碑、stale-delete、断网可写） |
| 真实 TCP 双实例 | `bash scripts/s8_4_sync.sh` | **15 PASS / 0 FAIL**；两份落盘 SQLCipher + 两个设备 token + 真实 crm-server |
| 真实桌面进程 | `bash scripts/s8_4_desktop_sync.sh` | **8 PASS / 0 FAIL**；手动 `/sync/run`、本地冲突页同接口裁决、`interval=2` 自动推送 |
| 迁移 | `cargo test -p crm-core --test s2_migration` | 0003 up→down→up 可逆（`user_version=3`） |
| Web 测试 | `pnpm --dir web test` | **20 passed / 6 files**（B 未改 Web） |
| 静态审计 | `python3 scripts/static_check.py --repo .` | `ok=true`，`failures=[]` |
| 报告自检 | `python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .` | `ok=true`、`hard_failures=[]`、`warnings=[]`；报告 44,894 字符 |

## S8.4-B 出口核对

| 出口项 | 结果 | 证据 |
|---|---|---|
| 离线改 → 上线同步 | 通过 | `core/tests/s8_4_sync.rs` 双向/字段合并；桌面脚本本地建客户→`/sync/run`→远端可见 |
| 冲突 UI 裁决 | 通过 | 本地 `conflict` 表驱动既有冲突页；桌面脚本经 `/conflicts` + `/conflicts/{id}/resolve` 裁决后三端收敛 |
| 重复 push 幂等 | 通过 | 丢响应重推 `change_log=1`/`rv=1`；脚本同 `change_id` 连发两次 rv 不增 |
| 双实例脚本 | 通过 | `scripts/s8_4_sync.sh` 15 PASS；`scripts/s8_4_desktop_sync.sh` 8 PASS |
| 断网本地 CRUD 不受影响 | 通过 | `test_s8_4_sync_failure_keeps_local_writes`；同步失败只写 `last_error/pending` |
| 墓碑同步 | 通过 | `test_s8_4_tombstone_sync`；脚本 server 404 + 本地列表排除 |
| 设计文档 | 完成 | `docs/S8.4-B-同步协议映射.md` |
| 报告/STATUS | 完成 | 报告 §4.11/§10/§11 增量；本文件 |
| git tag s8.4b | 已打（指向本次提交） | `git tag s8.4b` |

## S8.4-A/C 出口核对

| 出口项 | 结果 | 证据 |
|---|---|---|
| WebKitGTK 导出落盘 | 通过 | GTK 保存对话框（AT-SPI 点“保存”）落盘 CSV/XLSX；浏览器保留 anchor；`S8.4 全部客户.csv` 首 3 字节 BOM |
| 附件持久化 | 通过 | DiskFiles 替换 MemoryFiles；重启后 UI 下载 SHA-256 一致；磁盘密文 90B、明文 0 |
| bundle/Arch 目标/图标 | 通过 | `bundle.active=true`、`targets=["pacman"]`、多尺寸图标、web-dist 资源；包文件清单见 `s8.4-install.txt` |
| 托盘菜单/退出 | 通过 | StatusNotifierItem 注册；3 项菜单 + 分隔符；同步状态实时刷新；退出后端口释放、托盘注销 |
| 首次启动密钥引导 | 通过 | 0600 `master.key`/`recovery.json`；一次性 `/first-run` 页；重启与恢复码换机解锁；错误码拒绝 |
| 安装/卸载实测 | 通过（有边界） | `fakeroot pacman -U -dd --root` 真实事务 + 运行 + `pacman -R`；系统 `/` 需 sudo 密码（已记录） |
| 全量测试 | 通过 | 182 passed / 0 failed |
| 报告/STATUS | 完成 | 报告 ≤45000 字符；本文件更新 |
| git tag s8.4 | 已打（指向本次提交） | `git tag s8.4` |

## S5 出口核对

| 出口项 | 结果 | 证据 |
|---|---|---|
| 客户层级 ≤5：建 6 层第 6 层拒绝 | 通过 | `test_r003_hierarchy_depth_five`；`test_s5_subtree_depth_guard`（子树移动超深拒绝、合法 4/5 层） |
| 禁环：父级指向自身/后代拒绝 | 通过 | `test_r003_hierarchy_cycle_rejected`；`test_s5_subtree_depth_guard`（自环） |
| 删除保护：未终结商机阻断；关闭后软删墓碑 + 引用保护 | 通过 | `test_r003_delete_blocked_by_open_opportunity`、`test_r003_soft_delete_tombstone` |
| 状态机 A 正反例 | 通过 | `r004_account_state` 7 条 + `test_s5_account_transition_matrix`（允许/禁止矩阵、直接迁 merged 拒绝） |
| 状态机 B（S0–S3/W/L）正反例 | 通过 | `r005_opportunity_state` 6 条 + `test_s5_opportunity_forward_skip_and_undo`（全链路、跳级 reason、S0→W 非法、L 撤销） |
| BR-01 去重 | 通过 | `test_br01_four_keys_and_empty_values`、`test_br01_candidates_ranked_by_hit_count`、`test_r009_dedupe_candidates_max10`、`test_r009_override_requires_reason` |
| BR-02 合并 | 通过 | `test_r009_merge_and_undo`、`test_br02_field_decision_fill_and_override`、`test_br02_repoints_all_seven_reference_tables_and_undo`、`test_br02_open_opportunity_owner_kept_and_task_only_for_source`、`test_br02_merged_source_readonly_and_remerge_rejected`、`test_br02_undo_restores_fields_and_status` |
| BR-05 自动转客户 | 通过 | `test_s5_br05_active_promotes_to_customer_with_system_history`、`test_s5_br05_churned_generates_revive_task_only`、`test_s5_br05_zero_amount_no_trigger` |
| BR-06 赢单校验 | 通过 | `r010_win_validation` 5 条 |
| E04 阶段历史只追加 | 通过 | `test_s5_stage_history_append_only`（INSERT 追加；UPDATE/DELETE 被触发器拒绝） |
| 报告 §6（A/B 部分） | 完成 | `deliverables/施工与验收报告.md` §6（6.1–6.10） |
| STATUS 更新 | 完成 | 本文件 |
| git tag s5 | 已打（指向本次提交） | `git tag s5` |

## S6 出口核对

| 出口项 | 结果 | 证据 |
|---|---|---|
| 合同状态机 C 全例 | 通过 | `r006_contract_state` 4 条（跳过审批/逐级生效/终态不可变/终止原因）+ `test_s6_contract_transition_matrix`（6×6=36 对，8 允许/28 拒绝） |
| 任务状态机 D 全例 | 通过 | `test_s6_task_transition_matrix`（4×4=16 对）、`test_s6_task_done_undo_owner_24h`（非本人/23h/>24h）、`test_s6_task_expired_auto_and_immutable`、`test_s6_task_create_validation` |
| 明细行合计差 >0.01 阻断 | 通过 | `test_r018_line_sum_mismatch_blocked`、`test_s6_contract_create_mismatch_does_not_persist`（不落库）、`test_s6_line_sum_one_cent_boundary`（+2 分阻断/−1 分校准） |
| 明细差额 ≤0.01 校准 | 通过 | `test_r018_line_sum_within_tolerance`、`test_s6_line_sum_one_cent_boundary`、`test_s6_line_amount_formula_and_rounding`（行金额四舍五入） |
| BR-03 提醒 | 通过 | `test_s6_br03_due_reminder_notifies_once_per_24h`（notify+audit、24h 去重）、`test_s6_br03_not_before_remind_and_terminal_skip`、`test_s6_br03_quiet_hours_postpone_to_work_start`（周五/周末顺延至周一 08:00） |
| BR-04 停滞 | 通过 | `test_s6_br04_stale_thresholds_and_task_once`（14/21 天边界）、`test_s6_br04_frozen_and_zero_amount_skip`、`test_s6_br04_stage_change_resets_stale_and_allows_new_stage_task` |
| BR-05 自动转客户 | 通过 | `test_s5_br05_*` 3 条 + `test_s6_br05_effective_promotes_only_active_and_is_idempotent`（幂等、仅系统审计 1 条） |
| 报告 §6（C/D 部分） | 完成 | `deliverables/施工与验收报告.md` §6（6.1–6.15） |
| 证据落盘 | 完成 | `deliverables/evidence/s6-gate.txt`（全量 133 passed / S6 定向 36 条 / 静态审计 ok=true） |
| STATUS 更新 | 完成 | 本文件 |
| git tag s6 | 已打（指向本次提交） | `git tag s6` |

## S7 出口核对

| 出口项 | 结果 | 证据 |
|---|---|---|
| 12 种自定义字段可建可用（正反例/按类型校验） | 通过 | `test_s7_custom_field_type_validation_matrix`（12 型合法值 + 12 型非法值）、`test_r001_custom_field_all_types` |
| BR-16：仅 indexed、单次 ≤3、第 4 个给可用字段清单 | 通过 | `test_s7_br16_filter_limit_returns_available_fields`（`details.available_fields` 仅含 indexed） |
| 视图私有/team/all、无权列剔除、字段删除 invalid | 通过 | `test_s7_saved_view_scope_columns_and_field_delete_invalid`、`test_s7_custom_values_api_visibility_and_delete_invalidates_view` |
| 搜索 BR-11：前缀+包含、权重、单字符、50 条、降级、提示 | 通过 | `test_s7_search_*` 3 条 + server `/search` 用例 |
| 附件 blob：hash 去重/引用、200MB、内部 403、7 天清理 | 通过 | `test_s7_attachment_dedupe_size_guard_and_cleanup`、`test_s7_blob_api_dedupe_and_internal_denied` |
| 导入预检不写库 | 通过 | `test_s7_import_preview_writes_no_business_rows`、`test_s7_import_api_preview_commit_and_errors_csv`（预检后 account 计数不变） |
| 导入整批回滚/四键判重/update 保留字段/错误回流 | 通过 | `test_s7_import_chunk_failure_rolls_back_earlier_chunks`（5000 行已写块回滚）、`test_s7_import_dedupe_by_domain_and_update`、`test_s7_import_update_preserves_owner_status_created_at`、`test_s7_import_error_ratio_abort_and_mapping_reuse` |
| 导出 UTF-8 BOM + 服务层掩码（BR-13） | 通过 | `test_r008_csv_bom_and_mask`、`test_s7_export_custom_filter_and_column`（BOM、税号 `********789X`、自定义列/过滤）、`test_r008_large_export_confirmation`、`test_r008_export_no_blob_binary` |
| 批量 200/201/越权/被引用跳过 + 四动作 | 通过 | `test_r011_batch_*` 4 条 + `test_s7_batch_add_tag_and_change_status` |
| Web 接线 | 通过 | `web/src/s7.test.ts` 3 条；搜索走 `/search`、视图自定义过滤、导入/错误行/导出确认参数 |
| 报告 §7 完成 | 完成 | `deliverables/施工与验收报告.md` §7（7.1–7.10） |
| 证据落盘 | 完成 | `deliverables/evidence/s7-gate.txt`（全量 151 passed / S7 定向 39 条 / Web 13 条 / 静态审计 ok=true / verify 硬错误 0） |
| STATUS 更新 | 完成 | 本文件 |
| git tag s7 | 已打（指向本次提交） | `git tag s7` |

## S8.2 出口核对

| 出口项 | 结果 | 证据 |
|---|---|---|
| `sync_status` 走注入时钟 | 通过 | `server/tests/sync_api.rs::test_s8_2_sync_status_uses_injected_clock` |
| 生产密钥路径（0600/0400、systemd 凭据、0644 拒绝） | 通过 | `server/src/bootstrap.rs` 3 条单测；`scripts/s8_2_evidence.sh` 第 4 节 |
| 备份每日全量 + 每小时快照、幂等、保留 | 通过 | `core/tests/s8_backup.rs` 2 条；`scripts/systemd/` |
| RPO/RTO 演练 | 通过（有边界） | 15 万客户库 restore 802ms、清单一致；全量 15 分钟任务 RPO≤15min；S8.4-D WAL 页级增量已实现并演练（396MB 4 段占 base 0.3829%）；异地容灾不做 |
| 真实浏览器 PNG | 通过 | `scripts/png_export_check.mjs` → Chromium 159 720×360 PNG；`s8.2-gate.txt` 第 2 节 |
| Tauri 窗口启动 | 通过（部分） | 1280×800 登录页截图 `tauri-manual/02-tauri-window.png`；6 步交互/本地离线模式未做 |
| 全量测试 | 通过 | `cargo test --workspace` 175 passed / 0 failed |

## S8.3 出口核对

| 出口项 | 结果 | 证据 |
|---|---|---|
| 桌面离线模式 | 通过 | 内嵌 axum + SQLCipher，窗口 `127.0.0.1:18787`；`target/s8_3/desktop.db` strings 0 命中 |
| 6 步手测 | 通过（有边界） | `deliverables/evidence/tauri-manual/S8.3-手测记录.md`（登录/改密/列表搜索/详情编辑/冲突/导出） |
| 15 分钟备份 | 通过 | `scheduled_slot_tick(--slot-minutes 15)`；`s8_backup` 7 条；systemd timer `*:0/15` |
| 删除不静默丢数据 | 通过 | stale delete → conflict；`server/tests/sync_api.rs::test_s8_3_stale_delete_conflict_and_resolution` |
| cargo fmt | 通过 | `cargo fmt --all --check` 与 desktop fmt 均 exit 0 |
| verify.py 警告 | 已修复 | 测试计数改为文件+函数双口径；`warnings=[]` |
| 全量测试 | 通过 | `cargo test --workspace` 177 passed / 0 failed |

## 未完成项（交接清单）

0. **0.2.0 平台客户端与发布已完成（2026-12-17）**：Windows x64 在线客户端 NSIS 与 Android universal APK
   已构建、验证并随发行包发布；`master`、`v0.2.0` tag 与 GitHub Release 已同步。Windows 真实主机运行、
   Android 真实 ARM 设备、Android 导出 UI 全链路文件落盘、Windows/Android 离线本地库/DPAPI 未测或不交付；
   其余历史未完成项见下文。
1. **S9 已完成**：30 人并发、附件分块同步与方案 C、异地容灾 B 档、多用户全部收口（明细见「S9 收口」与 `s9/STATE.md`）。不在范围：Windows/Android、HA 自动切换、deb/rpm/AppImage、自动更新/签名分发。S8.4-B 的边界（多用户身份表同步、附件二进制同步、托盘“立即同步”真实点击）已分别由 S9.A3/B2/B3 与 `deliverables/evidence/tauri-manual/S8.4-B-同步手测记录.md` 关闭；S8.4-D 的边界（小库段可能大于 base、跨大版本不承诺旧链可恢复）仍在。
2. **Tauri 桌面**：S8.4 已补导出落盘、DiskFiles 附件、pacman 包/托盘/首启引导；系统 `/` 的 `pacman -U` 需 sudo 密码（本会话不可输入），真实 `pacman -U/-R` 已在隔离可写 root 完成；真实 `ksecretd --pam-login` keyring 首启写入/重启解锁已复核，PAM 登出重登未重放。
3. **图表 PNG 浏览器导出**：S8.2 已用真实 Chromium 159（headless + CDP）执行 `exportSvgAsPng`，落盘 720×360 PNG（`deliverables/evidence/png/chart-export.png`）——已解决。jsdom 仍无 canvas，单测不覆盖该路径。
4. **旧版 `.xls` / ODS**：本期实现 CSV + XLSX 双向；`.xls`/ODS 未接，错误回流仍为 CSV。
5. **备份调度与容灾**：`crm-backup tick` 仍是全量副本（每日全量 + 15 分钟 slot），作为回退；`incremental-tick` 为 15 分钟 WAL 页级增量，systemd timer 为 `*:0/15` 并改用增量。396MB 库 base 414,224,384B/33.2s，4 段 379–408KB/189–212ms，合计占 base 0.3829%，恢复 42.2s 清单一致；648KB 小库每段约 770KB（段可大于 base）。checkpoint/最后连接关闭/跨日会重建 base。异地容灾在 S9 以独立单元实现（S3/SFTP 加密快照、RPO 15min/RTO 2h；真实后端未测），不改变本条本地增量结论。
6. **Secret Service 生产解锁路径**：生产正常桌面走 PAM 解锁 login collection；服务器/headless 用 `CRM_KEY_FILE`（0600/0400）或 systemd 凭据 `$CREDENTIALS_DIRECTORY/crm_key`（有单测，0644 拒绝）。session collection 只在 `CRM_ALLOW_SESSION_COLLECTION=1` 时降级；不同发行版 PAM/KWallet 仍需现场复核。
7. **`sync_status.server_time`**：已改为注入 `now`（handler/app/desktop 均传 Clock），FixedClock 用例通过；无遗留。
8. **删除不静默丢数据**：S8.3 已收紧——`op=delete` 校验 `base_row_version`；缺失或与库里不一致时写 `conflict`（`conflict_fields=["deleted_at"]`），由 UI 选“保留服务端/保留本地”；已删除的重复删除仍幂等。用例 `test_s8_3_stale_delete_conflict_and_resolution`。
9. **rustfmt**：`cargo fmt --all` 已执行，`cargo fmt --check` 与 desktop fmt 均通过；`/usr/bin/rustfmt` 1.11.0 由 Arch `rust` 包提供。`rustup` 与 Arch `rust` 冲突（同一组 `/usr/bin` 文件），**不要装 rustup**。
10. **verify.py 警告**：已修复——测试计数改为“文件名 + `#[test]`/`it(`/`test(` 函数”双口径；`warnings=[]`，`--selftest` 仍通过。

## S8.4 待办（已完成）

S8.4-A/C/B/D 已收口；S9 已按独立契约完成（见「S9 收口」）。D 的入口与边界见
[`S8.4-D-页级增量设计.md`](S8.4-D-页级增量设计.md)：

| 会话 | 范围 | 关键入口 |
|---|---|---|
| A | WebKitGTK 导出落盘 + 附件持久化 | **已完成**（S8.4-A） |
| B | 本地库 ↔ 远端 server 自动同步 | **已完成**（S8.4-B）：`core/src/sync_client.rs`、`scripts/s8_4_sync.sh` |
| C | Tauri 安装包 + 托盘 | **已完成**（S8.4-C） |
| D | 15 分钟页级增量 | **已完成**（S8.4-D）：`core/src/backup.rs`、`scripts/s8_4d_evidence.sh`、`s8.4d-gate.txt` |

D 的结论不是“SQLCipher 有页级 API”，而是“应用层 WAL 归档”；不要把它扩展解释为逻辑 CDC、跨版本恢复或异地容灾。

## 下次第一条命令

```bash
cd "/mnt/persistent/DSH NEXT/CRM-Car"
bash scripts/release/check-versions.sh
python3 scripts/release/check-release-docs.py
bash scripts/release/assemble-release.sh --verify dist/crm-car-v0.2.0
gh release view v0.2.0 --json tagName,isDraft,assets,url
```

本期交付到 S9 收口（tag `s9`）。后续新需求先更新 `s9/EXECUTION-CONTRACT.md` 与需求基线再立项；Windows/Android、HA 自动切换、deb/rpm/AppImage、自动更新/签名分发不在范围。

## 阶段记录

| 阶段 | 状态 | 门禁命令 | 结果摘要 |
|---|---|---|---|
| S0 立项 | 完成 | 人工核对 R-MATRIX 18/18 | 80 用例登记，无未决 Q |
| S1 骨架 | 完成 | `cargo test --workspace` + `pnpm --dir web test` | 89 + 10 全绿；6 端口可注入 |
| S2 数据 | 完成 | `cargo test -p crm-core --test s2_migration` + `bash scripts/s2_evidence.sh` | 92 全量测试绿；22 表/11 触发器；up→down→up 可逆；SQLCipher 4.5.7；`strings` 明文 0；证据落盘 |
| S3 同步 | 完成 | `bash scripts/s3_evidence.sh` + `cargo test --workspace` | 93 全量测试绿；脚本 68 PASS/0 FAIL；幂等/游标/冲突/墓碑/裁剪有断言；修复 5 处同步缺口；证据落盘 |
| S4 横切 | 完成 | `bash scripts/s4_evidence.sh` + `cargo test --workspace` | 104 全量测试绿；S4 脚本真实 TCP 19 PASS/0 FAIL；审计失败回滚/denied/only-append/401/403/device token 有断言；修复 5 处横切缺口；证据落盘 |
| S5 主数据 | 完成 | `bash scripts/s5_evidence.sh` + `cargo test --workspace` | 118 全量测试绿；S5 定向 40 条全绿；层级/禁环/删除保护、状态机 A/B、BR-01/02/05/06、E04 只追加有断言；修复 6 处守卫缺口；报告 §6 收口；证据落盘 |
| S6 合同跟进 | 完成 | `bash scripts/s6_evidence.sh` + `cargo test --workspace` | 133 全量测试绿；S6 定向 36 条全绿；状态机 C/D、明细行 0.01、BR-03/04/05 有断言；修复 2 处实现缺口 + 1 处分层；报告 §6 收口；证据落盘 |
| S7 扩展治理 | 完成 | `bash scripts/s7_evidence.sh` + `cargo test --workspace` | 151 全量测试绿；S7 定向 39 条全绿；Web 13 条；12 型/BR-16、视图/搜索、附件、导入预检不写库与整批回滚、导出 BOM/掩码、批量四动作有断言；报告 §7 收口；verify.py 硬错误 0；证据落盘 |
| S8 分析验收 | 完成 | `bash scripts/s8_evidence.sh` + `cargo test --workspace` | 164 全量测试绿；S8 定向 24 条；双端真实 TCP 17 PASS；六项 P95 全达标（报表 1371.9ms/导入 11.0s）；备份恢复清单一致；报告 §8–§11 收口；verify.py 硬错误 0；证据落盘 |
| S8.1 收尾修正 | 完成 | `bash scripts/s8_1_evidence.sh` + `cargo test --workspace` | 169 全量测试绿；XLSX 导入 3 条 + 导出 2 条；Web 16 条；报告 §0 修正、§10 未测清单更新；Tauri 手测清单 6 步（未测+原因）；P95 全达标；verify 硬错误 0；证据落盘 |
| S8.2 收尾验证 | 完成 | `bash scripts/s8_2_evidence.sh` + `cargo test --workspace` | 175 全量测试绿；Clock 注入/密钥来源/备份 tick 共 17 条定向；真实 Chromium PNG 720×360；15 万客户库 restore 481ms；Tauri 窗口启动并渲染登录页；报告/STATUS 更新；verify 硬错误 0；证据落盘 |
| S8.3 能力补齐 | 完成 | `cargo test --workspace` + 桌面 6 步 + `cargo fmt --check` | 177 全量测试绿；桌面内嵌本地服务 + SQLCipher 并完成 6 步；15 分钟 slot；stale delete→conflict；verify warnings=[]；fmt 清零；证据落盘 |
| S8.4-A/C 收口 | 完成 | `bash scripts/s8_4_evidence.sh` + `bash scripts/s8_4_install_test.sh` | 182 全量测试绿；导出对话框真实落盘 CSV/XLSX；DiskFiles 附件重启可读；pacman 包 + 舞台安装/卸载；托盘/首启引导；verify warnings=[]；证据落盘 |
| S8.4-B 收口 | 完成 | `bash scripts/s8_4_sync.sh` + `bash scripts/s8_4_desktop_sync.sh` + `cargo test --workspace` | 189 全量测试绿；双向同步/字段合并/冲突裁决/丢响应幂等/墓碑/断网可写 7 条；真实 TCP 双实例 15 PASS；真实桌面进程 8 PASS；verify 硬错误 0；证据落盘 |
| S8.4-D 收口 | 完成 | `bash scripts/s8_4d_evidence.sh` + `cargo test --workspace` | 195 全量测试绿（含 6 条增量定向）；研究探针证明 VACUUM 不可接 WAL、raw base+WAL 可恢复、段可拼接；小库/396MB 库 base+增量恢复清单一致；缺段/损坏拒绝；同槽幂等；checkpoint/连接关闭后重建 base；证据落盘 |
| S9 多用户与运行边界 | 完成 | `bash s9/scripts/full-gate.sh 12` | 设计 0A–0C + A1–A6 + B1–B4 全部收口（tag `s9.a1`…`s9.b4`）；workspace 316 passed、Web 30、desktop 8、static 14 ok、verify 硬错误 0；30 人并发 30min PASS；drill 8/8；S9.12 整合 tag `s9` |

## 可复现命令

```bash
# 依赖
export PATH="$HOME/.cargo/bin:$PATH"
cd web && pnpm install --registry=https://registry.npmmirror.com && cd ..
# 测试
cargo test --workspace
pnpm --dir web test
# S6 门禁
bash scripts/s6_evidence.sh
cargo test -p crm-core --test s6_followup
cargo test -p crm-core --test r006_contract_state
cargo test -p crm-core --test r018_contract_lines
# S7 门禁
bash scripts/s7_evidence.sh
cargo test -p crm-core --test r001_custom_fields
cargo test -p crm-core --test s7_extensions
cargo test -p crm-server --test r008_export
cargo test -p crm-server --test s7_extensions_api
# S5 门禁
bash scripts/s5_evidence.sh
cargo test -p crm-core --test s5_master_data
cargo test -p crm-core --test r009_dedupe_merge
# S4 门禁
bash scripts/s4_evidence.sh
# S3 门禁（回归）
bash scripts/s3_evidence.sh
# S2 门禁（回归）
cargo test -p crm-core --test s2_migration
bash scripts/s2_evidence.sh
# S8.3 门禁（Clock / 密钥来源 / 备份 tick / 15 分钟 / 删除冲突 / PNG）
bash scripts/s8_2_evidence.sh
cargo test -p crm-core --test s8_backup
cargo test -p crm-server --lib --test sync_api
# 15 分钟 slot 备份（同一 slot 幂等）
./target/debug/crm-backup tick data/crm-bench.db target/s8_3/backup --slot-minutes 15 --slots-keep 96
# 静态审计 / 报告自检
python3 scripts/static_check.py --repo .
python3 kit/scripts/verify.py --selftest
python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .
# 造数与性能（需要 CRM_KEY_HEX / CRM_DB）
bash scripts/seed.sh --accounts 100000 --contacts 200000 --opps 300000 --activities 200000
bash scripts/perf.sh
# libsecret 证据
bash scripts/secret_service_test.sh
# 桌面离线模式（S8.3：内嵌本地服务 + SQLCipher；截图用 KWin ScreenShot2）
pnpm --dir web build
(cd desktop/src-tauri && cargo build)
CRM_KEY_HEX=000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f \
CRM_DB=target/s8_3/desktop.db ./desktop/src-tauri/target/debug/crm-desktop
# 6 步自动化（仅 debug 构建 + CRM_DEV_EVAL=1）
curl -s -X POST http://127.0.0.1:18787/dev/eval -H 'Content-Type: application/json' \
  -d '{"script":"document.body.innerText"}'
python3 scripts/kwin_screenshot.py deliverables/evidence/tauri-manual/02-tauri-window.png
# S8.4-A/C 门禁与安装
bash scripts/s8_4_evidence.sh
cargo test -p crm-core --test s8_4_files
cargo test --manifest-path desktop/src-tauri/Cargo.toml
# S8.4-B 门禁（双实例 + 真实桌面）
cargo test -p crm-core --test s8_4_sync
bash scripts/s8_4_sync.sh
bash scripts/s8_4_desktop_sync.sh
# 打包（Arch pacman；makepkg 前按沙箱需要把 PKGBUILD 的 cp -a 改为 --no-preserve=ownership）
cd desktop/src-tauri && XDG_CACHE_HOME="$PWD/../../target/tauri-cache" \
  npx --yes @tauri-apps/cli@2 build --bundles pacman --ci
cd target/release/bundle/pacman && makepkg -f --noconfirm
cd ../../../../../.. && bash scripts/s8_4_install_test.sh
# S9 门禁与复现
bash s9/scripts/full-gate.sh 12
bash scripts/s9_profile.sh
bash scripts/s9_load.sh --minutes 30 --out deliverables/evidence/s9-load.json
bash scripts/s9_dr_drill.sh --local
```

## 风险与缓解

| 风险 | 缓解 |
|---|---|
| SQLCipher 静态编译耗时（首次约数分钟） | 复用 `target/` 缓存；CI 固定 Rust 版本 |
| SQLCipher 版本随 `rusqlite` bundled 依赖变化 | 升级依赖后重跑 `scripts/s2_evidence.sh`，确认 `cipher_version`/`cipher_provider` 与文件头证据 |
| 读掩码与写过滤两处规则可能漂移 | `rules::can_view_field` 与 `rules::hidden_write_fields` 同文件；`test_s4_masking_matrix` 同时断言两边口径 |
| 报表 P95 超标 | 已优化：M-03/M-04 SQL 聚合、M-11 批量读 E19、覆盖索引；实测 1467.9ms ≤2000ms（S8 证据） |
| 桌面窗口/交互/打包 | S8.4 已补导出落盘、附件 DiskFiles、pacman 包/托盘/首启引导；系统 `/` 受 sudo 密码限制，隔离 root 真实 pacman 事务已验；无 deb/rpm/AppImage/自动更新 |
| 远程同步 | S8.4-B 后台循环/托盘手动/本地 `/sync/run`；S9 补身份同步、附件客户端与 30 人并发；断网写 `last_error` 不阻塞 CRUD；真实桌面端到端未测 |
| 多用户 profile 隔离边界 | 同 OS 用户/同 uid 进程可读密钥文件与内存；依赖 Secret Service/0600；GTK 解锁/首登未自动化（S9.A4） |
| 异地容灾未对真实后端验证 | S3/MinIO/SFTP 仅内存契约与编译；200GB 带宽为公式核算；真实 systemd OnFailure 未测（S9.B4，报告 §10.2） |
| 15 分钟备份存储开销 | 全量 `tick` 仍是副本；`incremental-tick` 为 base+WAL 后缀段，396MB 库 4 段占 base 0.3829%，但小库段可大于 base；checkpoint/最后连接关闭/跨日重建 base；96 段/链、7 链保留 |
| 删除冲突 | `op=delete` 已校验 `base_row_version`，不一致进 conflict；重复删除已幂等 |
| 无 PAM 会话时 login keyring 锁定 | 生产走 PAM；服务器/headless 用 0600 key file 或 systemd 凭据（有测试）；session collection 仅显式 opt-in；PAM 路径未在真实发行版复核 |
| 多用户 HTTP 权限未跨进程实测 | S9.A5/A6 有同一 router 的全栈 HTTP 用例；S8 用 `s8_dual_sync.sh` 做桌面↔Web 同步 17 PASS；真实桌面多用户端到端未做 |
| 报告 §7–§11 尚未完成 | 已收口；S9.12 回填报告 §4/§8/§10/§11（多用户/并发/附件/容灾） |
| 提醒/停滞扫描未接调度器 | `App` 已暴露入口，仍由宿主调用；未接系统定时器/托盘，30 万商机压测未做 |
| 提醒去重依赖 audit_log | 先通知后审计，审计失败可能 24h 内重复提醒；S8 评估幂等键或通知日志表 |
| 合并撤销不回收归属确认任务 | 任务可人工关闭；S8 联调时评估是否自动取消，未在 S5 扩大范围 |
| 导入创建判重与新建判重口径不一致 | S5 只宣称 create_account 四类键；S7 与 BR-08 统一导入路径并补用例 |
| 子树移动级联 depth 与 change_log 体量 | 单次移动后代逐条 append change_log；层级≤5 规模有限，S8 压测时观察 |
