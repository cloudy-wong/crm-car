# R-MATRIX · R-001…R-018 → 验收用例登记表（S0 出口）

> 依据：`requirements/X-brief.md`（R 条目与逐条验收）+ `requirements/需求想法细节.txt`（原件）+ `requirements/端与同步补充.md` + `specs/施工手册.md` §13.8。
> 规则：每个 R 的**每条验收条目**（1) 2) 3)…）各一条用例；happy path 与反例都要有。用例 ID 即测试函数名，可用 `cargo test <id>` / `pnpm vitest -t <id>` 精确复现。
> 状态列：`已登记` → 实现后由主代理跑测试改为 `PASS` 或 `未测（原因）`，最终同步到报告验收矩阵。

> **S2 收口（2026-12-13）**：R-013 的 4 条、R-014 的 4 条已跑绿，报告矩阵标 `PASS`；R-013(3)(4) 的配置扫描/换机恢复在 S8 复核。其余 R 行仍为 `未测（对应阶段收口）`。

> **S3 收口（2026-12-13）**：同步服务由 `scripts/s3_evidence.sh`（68 PASS，证据 `deliverables/evidence/s3-gate.txt`）、`server/tests/sync_api.rs`、`core/tests/sync_protocol.rs` 覆盖（设备注册、push/pull、`change_id` 幂等、`limit=2` 游标、字段级合并、冲突裁决、墓碑、字段裁剪）。S3 对应 `requirements/端与同步补充.md` 与施工手册 §5/§10，不新增 R 编号，也不改变 R-001…R-018 的阶段归属。

> **S4 收口（2026-12-13）**：`bash scripts/s4_evidence.sh`（真实 TCP 19 PASS / 0 FAIL，证据 `deliverables/evidence/s4-gate.txt`）、`core/tests/s4_cross_cutting.rs`（6 条）、`server/tests/s4_auth_scope.rs`（5 条）、`core/tests/r002_write_chain.rs`、`server/tests/r015_auth.rs`、`server/tests/r016_permissions.rs` 覆盖写入链/掩码/只追加/认证。R-002 第 1–3 条与 R-016 第 1–3 条全部跑绿，报告矩阵标 `PASS`；R-015 第 6 条（首登强制改密）跑绿，但 R-015 其余条目属 S5/S6/S7，整行仍为 `未测`。本阶段补的实现缺口：sync push 与冲突裁决对不可见字段静默忽略并记 denied、机会/合同详情补 scope 403 与列表 scope 过滤、掩码币种字段名 `currency` 修正。

> **S5 收口（2026-12-13）**：`bash scripts/s5_evidence.sh`（S5 定向 40 条全绿，证据 `deliverables/evidence/s5-gate.txt`）覆盖层级/禁环/删除保护、状态机 A/B、BR-01/02/05/06、E04 只追加；R-003/R-004/R-005/R-009/R-010 标 `PASS`。

> **S6 收口（2026-12-13）**：`bash scripts/s6_evidence.sh`（全量 133 passed / 0 failed，S6 定向 36 条，静态审计 ok=true，证据 `deliverables/evidence/s6-gate.txt`）覆盖状态机 C/D、明细行合计差、BR-03/04/05。R-006、R-018 标 `PASS`；R-015 第 5 条（sign_date 上限）已过，整行仍因第 7 条（S7 自定义字段）保持 `未测`。本阶段补的实现缺口：阶段变更复位 `is_stale`、BR-03 提醒扫描、BR-04 停滞扫描。

> **S7 收口（2026-12-13）**：`bash scripts/s7_evidence.sh`（全量 151 passed / 0 failed，S7 定向 39 条，Web 13 条，静态审计 ok=true，verify.py 硬错误 0，证据 `deliverables/evidence/s7-gate.txt`）覆盖 12 型自定义字段、BR-16、视图、搜索、附件 blob、导入预检/整批回滚、导出入 BOM/掩码、批量。R-001、R-008、R-011、R-015、R-017 标 `PASS`；R-009 第 4 条导入 update 模式在 S7 复跑。本阶段补的实现缺口：服务端搜索、视图 scope/invalid、导入四键判重与整批回滚、附件清理、导出自定义字段、BR-16 可用字段清单。

> **S8 收口（2026-12-13）**：`bash scripts/s8_evidence.sh`（全量 164 passed / 0 failed，S8 定向 24 条，双端真实 TCP 17 PASS，备份恢复清单一致，Web 15 条，静态审计 ok=true，verify.py 硬错误 0，证据 `deliverables/evidence/s8-gate.txt`）覆盖 R-012（M-11 的 E19 口径 + 5 条边界）与 R-013 第 3/4 条（配置扫描、恢复码换机），并补 12 指标/10 图表、双端同步、VACUUM INTO 备份。R-012、R-013 标 `PASS`，至此 R-001…R-018 全部 `PASS`。本阶段补的实现缺口：离线商机创建、导入判重四索引查询、M-03/M-04 聚合下推、M-11 批量读 E19、指标覆盖索引、指标缓存。

> **S8.4-A/C 收口（2026-12-13）**：全量 182 passed；R-008 增桌面 GTK 保存对话框真实落盘（CSV 含 BOM/XLSX），R-013 增 `DiskFiles` 附件重启读回与磁盘密文，R-014 增存储键路径穿越/绝对路径拒绝；证据 `deliverables/evidence/s8.4-gate.txt`、`tauri-manual/S8.4-手测记录.md`。
> **S8.4-B 收口（2026-12-13）**：全量 189 passed；本地库 ↔ 远端 server 自动同步（push/pull、字段级合并、冲突本地裁决、墓碑、设备 token、`change_id` 幂等）由 `core/tests/s8_4_sync.rs`（7 条）、`scripts/s8_4_sync.sh`（真实 TCP 15 PASS）、`scripts/s8_4_desktop_sync.sh`（真实桌面 8 PASS）覆盖；不新增 R 编号，R-014 第 4 条补双实例/桌面同步证据。设计与边界见 `docs/S8.4-B-同步协议映射.md`。
> **S8.4-D 收口（2026-12-13）**：全量 195 passed（新增 `core/tests/s8_4_incremental.rs` 6 条）；R-013 补“15 分钟 WAL 页级增量”证据：raw base+WAL 恢复清单一致、段 SHA-256/偏移校验、缺段/损坏拒绝、checkpoint 后重建 base；`scripts/s8_4d_evidence.sh` 实测 396MB 库 4 段占 base 0.3829%、恢复清单一致。设计见 `docs/S8.4-D-页级增量设计.md`；不新增 R 编号。
> **S8.1 收尾修正（2026-12-13）**：`bash scripts/s8_1_evidence.sh`（全量 169 passed / 0 failed，S8.1 定向 5 条，Web 16 条，静态审计 ok=true，verify.py 硬错误 0，证据 `deliverables/evidence/s8.1-gate.txt`）补 XLSX 导入（calamine，复用 BR-08 预检/5000 行块/整批回滚）与 XLSX 导出（rust_xlsxwriter，复用 R-008 视图列/过滤/服务层掩码）；R-008 增 `test_s8_xlsx_export_*` 2 条，导入链路增 `test_s8_xlsx_import_*` 3 条。另修正报告 §0 元信息、新增 `docs/Tauri-手测清单.md`（6 步未测+原因）。

## 0 登记总览

| R | 优先级 | 验收条目数 | 用例数 | 主要落点 | 阶段 |
|---|---|---|---|---|---|
| R-001 | P1 | 3 | 3 | core custom_field + web 表单/视图 | S7 |
| R-002 | P0 | 3 | 3 | core store 写入链 + 静态检查 | S4 |
| R-003 | P0 | 4 | 4 | core account 层级/删除保护 | S5 |
| R-004 | P1 | 7 | 7 | core 状态机 A | S5 |
| R-005 | P1 | 6 | 6 | core 状态机 B | S5 |
| R-006 | P1 | 4 | 4 | core 状态机 C | S6 |
| R-007 | P0 | 5 | 5 | core 转交规则 + 审计 | S4/S5 |
| R-008 | P1 | 4 | 4 | server 导出 API | S7 |
| R-009 | P0 | 4 | 4 | core 去重/合并 | S5 |
| R-010 | P0 | 5 | 5 | core 赢单校验 BR-06 | S5 |
| R-011 | P1 | 4 | 4 | core 批量边界 | S7 |
| R-012 | P2 | 5 | 5 | core 指标 M-11 | S8 |
| R-013 | P0 | 4 | 4 | core 加密 + key provider | S2/S8 |
| R-014 | P1 | 4 | 4 | 全仓 K1–K3 静态检查 | S4 |
| R-015 | P1 | 7 | 7 | core 校验 + server 认证 | S4/S5/S6 |
| R-016 | P1 | 3 | 3 | server 权限即时生效 | S4 |
| R-017 | P2 | 4 | 4 | core i18n + web 资源文件 | S7 |
| R-018 | P1 | 4 | 4 | core 合同明细校验 | S6 |
| **合计** | — | **80** | **80** | — | — |

## 1 逐条登记

### R-002 统一写入链（P0）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | rep 写入 account，依次经 M7 鉴权、M10 审计、M11 失效，audit_log 有记录 | `test_r002_write_chain_audit` | `core/tests/r002_write_chain.rs` | S4 |
| 2 | 跨模块直接 UPDATE 对方表，静态检查/代码评审拒绝 | `test_r002_cross_module_update_rejected` | `core/tests/r002_write_chain.rs` | S4 |
| 3 | 无权限写入返回 denied 并写 audit(result=denied)，业务表不变 | `test_r002_denied_write_audited` | `core/tests/r002_write_chain.rs` | S4 |

### R-003 客户层级与删除保护（P0）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | 建 6 层，第 6 层保存被拒并提示深度≤5 | `test_r003_hierarchy_depth_five` | `core/tests/r003_hierarchy.rs` | S5 |
| 2 | 父级指向自身后代，保存被拒并提示禁止环 | `test_r003_hierarchy_cycle_rejected` | `core/tests/r003_hierarchy.rs` | S5 |
| 3 | 存在 stage∉{W,L} 的商机时删除客户，阻断 | `test_r003_delete_blocked_by_open_opportunity` | `core/tests/r003_hierarchy.rs` | S5 |
| 4 | 关闭全部商机后删除，仅置 deleted_at 软删且引用保护生效 | `test_r003_soft_delete_tombstone` | `core/tests/r003_hierarchy.rs` | S5 |

### R-007 转交（P0）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | rep 转给同团队用户，成功 | `test_r007_same_team_transfer` | `core/tests/r007_transfer.rs` | S4 |
| 2 | rep 转给其他团队用户，拒绝 | `test_r007_cross_team_rep_rejected` | `core/tests/r007_transfer.rs` | S4 |
| 3 | scope=team_tree 的 manager 跨团队转交，成功 | `test_r007_manager_team_tree_transfer` | `core/tests/r007_transfer.rs` | S4 |
| 4 | rep 跨团队转交拒绝，仅 director/admin 可执行 | `test_r007_cross_team_director_allowed` | `core/tests/r007_transfer.rs` | S4 |
| 5 | 转交后 owner_id/team_id 同步更新并写审计 | `test_r007_transfer_updates_owner_team_audit` | `core/tests/r007_transfer.rs` | S4 |

### R-009 去重与合并（P0）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | 命中四类键任一不进库，进疑似重复队列；候选按命中键数降序且≤10 | `test_r009_dedupe_candidates_max10` | `core/tests/r009_dedupe_merge.rs` | S5 |
| 2 | 合并：引用重指向、源置 merged、写 E22、7 天内可撤销、超期拒绝 | `test_r009_merge_and_undo` | `core/tests/r009_dedupe_merge.rs` | S5 |
| 3 | override：admin 必填 reason，合并前强制展示候选差异 | `test_r009_override_requires_reason` | `core/tests/r009_dedupe_merge.rs` | S5 |
| 4 | 导入重复按 BR-08 update 模式更新而非新建 | `test_r009_import_update_mode` | `core/tests/r009_dedupe_merge.rs` | S7 |

### R-010 赢单校验（P0）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | stage→W 且 amount≤0，阻断 | `test_r010_win_amount_zero_blocked` | `core/tests/r010_win_validation.rs` | S5 |
| 2 | stage→W 且 expected_close_date 为空，阻断 | `test_r010_win_expected_close_required` | `core/tests/r010_win_validation.rs` | S5 |
| 3 | 条件满足放行，actual_close_date=now、写 E04、M11 缓存重算 | `test_r010_win_success_effects` | `core/tests/r010_win_validation.rs` | S5 |
| 4 | admin 豁免 amount 校验，必填 reason 并写审计 | `test_r010_admin_waiver` | `core/tests/r010_win_validation.rs` | S5 |
| 5 | 赢/输原因未填置「未填写」并计入缺失率，不阻断 | `test_r010_missing_reason_default` | `core/tests/r010_win_validation.rs` | S5 |

### R-013 加密（P0）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | 直接打开库文件无可读明文，AES-256 页级 | `test_r013_sqlcipher_ciphertext` | `core/tests/r013_encryption.rs` | S2 |
| 2 | 附件 AES-256-GCM，密钥由平台密钥库保护（Arch=libsecret） | `test_r013_attachment_encrypted_key_provider` | `core/tests/r013_encryption.rs` | S2 |
| 3 | 全盘搜索与配置文件中无明文密钥 | `test_r013_no_plaintext_key` | `core/tests/r013_encryption.rs` | S8 |
| 4 | 换机未导出恢复码无法解密，导入恢复码后可解密 | `test_r013_recovery_code_required` | `core/tests/r013_encryption.rs` | S8 |

### R-001 自定义字段与视图（P1）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | 建自定义字段覆盖 12 data_type，按类型校验、列表可显示 | `test_r001_custom_field_all_types` | `core/tests/r001_custom_fields.rs` | S7 |
| 2 | 保存含 filter/sort/columns 的私有视图，重登后仍可复现 | `test_r001_saved_view_persists` | `core/tests/r001_custom_fields.rs` | S7 |
| 3 | 第 4 个自定义过滤条件提示减少；indexed=false 不可过滤 | `test_r001_custom_filter_limit_and_index` | `core/tests/r001_custom_fields.rs` | S7 |

### R-018 合同与明细行（P1）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | 同一合同再关联第 2 个商机，拒绝 | `test_r018_contract_single_opportunity` | `core/tests/r018_contract_lines.rs` | S6 |
| 2 | 同一商机挂多份合同（补充协议），允许 | `test_r018_multiple_contracts_per_opp` | `core/tests/r018_contract_lines.rs` | S6 |
| 3 | 明细行合计与合同金额差 >0.01，阻断保存 | `test_r018_line_sum_mismatch_blocked` | `core/tests/r018_contract_lines.rs` | S6 |
| 4 | 差额 ≤0.01，允许保存并按明细行合计校准 | `test_r018_line_sum_within_tolerance` | `core/tests/r018_contract_lines.rs` | S6 |

### R-004 客户状态机（P1）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | lead→customer 直接迁移，拒绝 | `test_r004_lead_to_customer_rejected` | `core/tests/r004_account_state.rs` | S5 |
| 2 | active→customer 但无 effective 合同，拒绝 | `test_r004_active_customer_needs_contract` | `core/tests/r004_account_state.rs` | S5 |
| 3 | active→customer 且有 effective 合同，成功并写状态历史 | `test_r004_active_customer_with_contract` | `core/tests/r004_account_state.rs` | S5 |
| 4 | lead→churned 无 loss_reason / customer→churned 无 churn_reason，拒绝 | `test_r004_churn_reason_required` | `core/tests/r004_account_state.rs` | S5 |
| 5 | merged 状态尝试任意迁移，拒绝 | `test_r004_merged_immutable` | `core/tests/r004_account_state.rs` | S5 |
| 6 | dormant→active 未填 reason 拒绝；12 个月无活动自动 archived_at | `test_r004_dormant_wake_and_archive` | `core/tests/r004_account_state.rs` | S5 |
| 7 | churned→active 未填 reason 或无「复活确认」任务，拒绝 | `test_r004_churned_revive_requires_task` | `core/tests/r004_account_state.rs` | S5 |

### R-005 商机状态机（P1）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | S2→W 且 amount=0，阻断 | `test_r005_s2_win_requires_amount` | `core/tests/r005_opportunity_state.rs` | S5 |
| 2 | S3→W 且 expected_close_date 为空，阻断 | `test_r005_win_requires_expected_close` | `core/tests/r005_opportunity_state.rs` | S5 |
| 3 | →L 未填 win_loss_reason，阻断 | `test_r005_lose_requires_reason` | `core/tests/r005_opportunity_state.rs` | S5 |
| 4 | 跨级后退未填 reason，阻断 | `test_r005_cross_level_back_requires_reason` | `core/tests/r005_opportunity_state.rs` | S5 |
| 5 | 管理员 W 后≤24h 撤销回 S3 并写审计；超 24h 或非管理员拒绝 | `test_r005_win_undo_admin_24h` | `core/tests/r005_opportunity_state.rs` | S5 |
| 6 | 每次迁移写 E04；S1 后退未填 reason 或未清 actual_close_date 拒绝 | `test_r005_stage_history_and_back_reset` | `core/tests/r005_opportunity_state.rs` | S5 |

### R-006 合同状态机（P1）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | draft→performing、pending_approval→performing，拒绝 | `test_r006_skip_transition_rejected` | `core/tests/r006_contract_state.rs` | S6 |
| 2 | draft→pending_approval→effective→performing 逐级成功 | `test_r006_contract_lifecycle` | `core/tests/r006_contract_state.rs` | S6 |
| 3 | completed/terminated 再迁任意状态，拒绝 | `test_r006_terminal_immutable` | `core/tests/r006_contract_state.rs` | S6 |
| 4 | terminated 仅可自 effective/performing 进入且必填 reason | `test_r006_terminate_reason_and_origin` | `core/tests/r006_contract_state.rs` | S6 |

### R-008 导出（P1）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | viewer 触发导出，入口不可用或接口拒绝 | `test_r008_viewer_export_denied` | `server/tests/r008_export.rs` | S7 |
| 2 | rep 导出 CSV 为 UTF-8 BOM，仅当前视图列与过滤，税号/手机服务层掩码 | `test_r008_csv_bom_and_mask` | `server/tests/r008_export.rs` | S7 |
| 3 | 单次 >5 万行，admin 二次确认并写 audit | `test_r008_large_export_confirmation` | `server/tests/r008_export.rs` | S7 |
| 4 | 导出包不含附件二进制，仅含 storage_key | `test_r008_export_no_blob_binary` | `server/tests/r008_export.rs` | S7 |

### R-011 批量边界（P1）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | 勾选 200 条改 owner/加标签/改状态/软删，同步执行并返回逐条结果 | `test_r011_batch_200_sync` | `core/tests/r011_batch.rs` | S7 |
| 2 | 勾选 201 条，转后台作业并显示进度与失败清单 | `test_r011_batch_201_background` | `core/tests/r011_batch.rs` | S7 |
| 3 | 勾选含数据范围外记录，整批拒绝并列出越权 id | `test_r011_batch_scope_rejected` | `core/tests/r011_batch.rs` | S7 |
| 4 | 批量软删遇被引用记录，跳过并报告原因 | `test_r011_batch_soft_delete_skipped` | `core/tests/r011_batch.rs` | S7 |

### R-014 K1–K3（P1）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | 业务表无绝对路径，附件仅 content_hash/storage_key/storage_kind | `test_r014_no_absolute_paths` | `core/tests/r014_k1_k3.rs` | S4 |
| 2 | 领域层不引用 UI 类型、UI 事件无 SQL/业务判断、6 端口宿主注入 | `test_r014_layering_and_ports` | `core/tests/r014_k1_k3.rs` | S4 |
| 3 | 业务表含 updated_at/row_version/origin_device_id/deleted_at，主键客户端 ULID，change_log 只追加 | `test_r014_common_columns_and_append_only` | `core/tests/r014_k1_k3.rs` | S4 |
| 4 | 跨端增量包只含实体字段值与 row_version/时间戳 | `test_r014_sync_payload_shape` | `core/tests/r014_k1_k3.rs` | S4 |

### R-015 字段与校验（P1）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | owner_id 指向 disabled/locked 用户，拒绝 | `test_r015_owner_must_be_active` | `core/tests/r015_validation.rs` | S5 |
| 2 | 同一客户保存第 2 个 is_primary=true 联系人，拒绝 | `test_r015_single_primary_contact` | `core/tests/r015_validation.rs` | S5 |
| 3 | 活动未挂客户或跨客户引用，拒绝 | `test_r015_activity_account_consistency` | `core/tests/r015_validation.rs` | S5 |
| 4 | opportunity.amount<0 或 →W 时=0，拒绝 | `test_r015_opportunity_amount_rules` | `core/tests/r015_validation.rs` | S5 |
| 5 | sign_date 晚于 today+1 年，拒绝 | `test_r015_sign_date_limit` | `core/tests/r015_validation.rs` | S6 |
| 6 | 首登/重置后 must_change_pwd=true，未改密只能进改密页 | `test_r015_must_change_pwd` | `server/tests/r015_auth.rs` | S4 |
| 7 | custom_field_value 只写对应 value_* 列，其余为 null | `test_r015_custom_value_column` | `core/tests/r015_validation.rs` | S7 |

### R-016 权限变更即时生效（P1）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | 改角色/scope/字段可见性，下一次请求即按新权限裁剪 | `test_r016_permission_change_next_request` | `server/tests/r016_permissions.rs` | S4 |
| 2 | 已登录会话本地缓存仍为旧值，重新登录后刷新 | `test_r016_cache_stale_until_relogin` | `server/tests/r016_permissions.rs` | S4 |
| 3 | 被降权用户未重登访问原可见字段，服务端拒绝或掩码 | `test_r016_demoted_field_masked` | `server/tests/r016_permissions.rs` | S4 |

### R-012 流失率 M-11（P2）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | 100 期初 active/customer，窗内 5 个转 churned，流失率=5% | `test_r012_churn_rate_five_percent` | `core/tests/r012_metrics.rs` | S8 |
| 2 | 合并产生的 churned 不计入分子 | `test_r012_merged_churn_excluded` | `core/tests/r012_metrics.rs` | S8 |
| 3 | 期初取窗口首日 00:00 状态快照 | `test_r012_window_start_snapshot` | `core/tests/r012_metrics.rs` | S8 |
| 4 | 分母为 0 显示「—」 | `test_r012_zero_denominator_dash` | `core/tests/r012_metrics.rs` | S8 |
| 5 | 同参数重算结果可复现 | `test_r012_reproducible` | `core/tests/r012_metrics.rs` | S8 |

### R-017 国际化（P2）

| # | 验收条目 | 用例 ID | 文件 | 阶段 |
|---|---|---|---|---|
| 1 | 切换 locale=zh-CN/en-US，文案来自资源文件，代码无硬编码 | `test_r017_locale_resources` | `core/tests/r017_i18n.rs` + `web/src/i18n.test.ts` | S7 |
| 2 | 日期按 ISO-8601 存储、按 locale 显示 | `test_r017_date_storage_display` | `core/tests/r017_i18n.rs` | S7 |
| 3 | 金额 dec(18,2)+currency 分离存储，切币种不丢精度 | `test_r017_money_precision` | `core/tests/r017_i18n.rs` | S7 |
| 4 | 同一数据两种 locale 显示不同但存储值一致 | `test_r017_same_data_two_locales` | `core/tests/r017_i18n.rs` | S7 |

## 2 非目标（S0 排除结论）

| 编号 | 非目标 | 结论 |
|---|---|---|
| N1 | 邮件网关 / CTI 外呼 | 不做；通知只留 `Notifier` 端口 |
| N2 | 财务记账 / 发票 / 回款核销 | 不做；合同只到状态机与金额校验 |
| N3 | 通用流程引擎 / BPMN | 不做；状态机硬编码 5 套，可配置阈值走 settings |
| N4 | BI 自助拖拽 / 自定义 SQL | 不做；只做 M-01…M-12 与 C-01…C-10 |
| N5 | ERP 实时双向集成 | 不做；导入导出为文件级 |
| N6 | Windows / Android 客户端 | 本期不实现；仅留 core 模型位与同步协议位 |

## 3 Q 取值（S0 确认，不阻塞）

| Q | 取值 | 依据 |
|---|---|---|
| Q1 部署 | 自托管 server + 桌面全离线 / Web 在线为主 | `端与同步补充.md`、AGENTS §2 |
| Q2 并发 | 记录级乐观锁 `row_version` + 字段级不相交自动合并 | 原件 §8 |
| Q3 权限 | 字段级可见性 + scope（self/team/team_tree/all），服务端裁剪 | 原件 §5 |
| Q4 去重 | name(norm)+domain+phone(+相似度)+tax_no | 原件 BR-01 |
| Q5 离线 | 桌面全部业务离线；Web 在线为主 | 补充文档 |
| Q6 统计 | 按赢单时间，金额不含税 | 原件 §7 |
| Q7 项目维度 | 用自定义字段承载，不新增项目实体 | 原件假设-3 |
| Q8 Android | 按外勤录入预留（模型 + 协议位） | 原件 §9 |

## 4 冲突裁定（S0）

| # | 冲突 | 裁定 | 记录位置 |
|---|---|---|---|
| C1 | 实体总数一处写 21、一处写 22 | 按 E01–E22 共 22 张 | 报告 §1、`docs/STATUS.md` |
| C2 | 原件 §7 把 M-11 数据来源写成 E18 审计日志 | E18=saved_view；M-11 用 E19 的 status 变更 + 窗口首日快照，不新增表 | 报告 §1/§9 |
| C3 | R-013 要求 Windows DPAPI | 本期 Arch 用 libsecret / Secret Service；DPAPI 仅留接口 | 报告 §1/§8 |
| C4 | 只追加表清单与公共列冲突 | E04/E18/E19/E22/change_log 无 row_version/deleted_at；E18 允许改 filter/sort/columns 并记审计 | 报告 §3 |
| C5 | 性能口径曾统一按 1 万客户 | 按 §13.5 六项各自规模 | 报告 §10 |

## 5 S5 补充守卫用例（R-003/004/005/009 的额外证据）

| 守卫 | 用例 | 文件 |
|---|---|---|
| 子树移动后最深后代 ≤5、自环拒绝 | `test_s5_subtree_depth_guard` | `core/tests/s5_master_data.rs` |
| 状态机 A 允许/禁止迁移矩阵、禁止手工迁入 merged | `test_s5_account_transition_matrix` | `core/tests/s5_master_data.rs` |
| 状态机 B S0→S1→S2→S3→W、跳级 reason、S0→W 拒绝、L 撤销 | `test_s5_opportunity_forward_skip_and_undo` | `core/tests/s5_master_data.rs` |
| E04 阶段历史 INSERT 可、UPDATE/DELETE 拒绝 | `test_s5_stage_history_append_only` | `core/tests/s5_master_data.rs` |
| BR-01 四类命中键、空值反例、候选排序 | `test_br01_four_keys_and_empty_values`、`test_br01_candidates_ranked_by_hit_count` | `core/tests/r009_dedupe_merge.rs` |
| BR-02 逐字段裁决、七类引用、归属任务、只读/重复源、撤销恢复 | `test_br02_*` 5 条 | `core/tests/r009_dedupe_merge.rs` |
| BR-05 active→customer、churned 复活任务、金额 0 不触发 | `test_s5_br05_*` 3 条 | `core/tests/s5_master_data.rs` |

## 6 S6 补充守卫用例（R-006/018 与 BR-03/04/05 的额外证据）

| 守卫 | 用例 | 文件 |
|---|---|---|
| 合同 C 6×6 迁移矩阵（8 允许 / 28 拒绝）、terminated 必填 reason | `test_s6_contract_transition_matrix` | `core/tests/s6_followup.rs` |
| 合同 C 跳过审批、逐级生效、终态不可变、终止来源 | `test_r006_*` 4 条 | `core/tests/r006_contract_state.rs` |
| 任务 D 4×4 矩阵、done→open 本人 24h、expired 自动且不可回 | `test_s6_task_transition_matrix`、`test_s6_task_done_undo_owner_24h`、`test_s6_task_expired_auto_and_immutable` | `core/tests/s6_followup.rs` |
| 明细行 >0.01 阻断且不落库、≤0.01 校准、行金额四舍五入 | `test_r018_*` 4 条、`test_s6_line_*` 2 条、`test_s6_contract_create_mismatch_does_not_persist` | `core/tests/r018_contract_lines.rs` |
| BR-03 到点通知+audit(notify)、24h 一次、终态不提醒、免打扰顺延 | `test_s6_br03_*` 3 条 | `core/tests/s6_followup.rs` |
| BR-04 S1/S2/S3 阈值、同阶段一次、frozen/amount=0 跳过、阶段复位 | `test_s6_br04_*` 3 条 | `core/tests/s6_followup.rs` |
| BR-05 effective 自动转客户、幂等、churned 复活任务 | `test_s6_br05_effective_promotes_only_active_and_is_idempotent`、`test_s5_br05_*` 3 条 | `core/tests/s6_followup.rs`、`core/tests/s5_master_data.rs` |
| sign_date 晚于 today+1 年拒绝 | `test_r015_sign_date_limit` | `core/tests/r015_validation.rs` |

## 7 S7 补充守卫用例（R-001/008/011/017 与 BR-08/09/10/11/12/13/14/16 的额外证据）

| 守卫 | 用例 | 文件 |
|---|---|---|
| 12 型自定义字段正反例、必填、ref 存在性 | `test_s7_custom_field_type_validation_matrix`、`test_s7_custom_required_and_ref_existence` | `core/tests/s7_extensions.rs` |
| BR-16 第 4 个条件 + available_fields + 未索引拒绝 | `test_s7_br16_filter_limit_returns_available_fields` | `core/tests/s7_extensions.rs` |
| 视图私有/team/all、无权列剔除、字段删除 invalid | `test_s7_saved_view_scope_columns_and_field_delete_invalid` | `core/tests/s7_extensions.rs` |
| HTTP 自定义字段可见性 + 视图 invalid | `test_s7_custom_values_api_visibility_and_delete_invalidates_view` | `server/tests/s7_extensions_api.rs` |
| BR-11 前缀+包含、权重、单字符、50 条、降级、提示 | `test_s7_search_prefix_contains_rank_and_limit`、`test_s7_search_degrade_empty_and_no_result_hint`、`test_s7_search_api_masks_and_filters_scope` | `core/tests/s7_extensions.rs`、`server/tests/s7_extensions_api.rs` |
| BR-14 去重/200MB/7 天清理、内部附件 403 | `test_s7_attachment_dedupe_size_guard_and_cleanup`、`test_s7_blob_api_dedupe_and_internal_denied` | `core/tests/s7_extensions.rs`、`server/tests/s7_extensions_api.rs` |
| BR-08 预检不写库/四键/整批回滚/update 保留字段 | `test_s7_import_preview_writes_no_business_rows`、`test_s7_import_dedupe_by_domain_and_update`、`test_s7_import_chunk_failure_rolls_back_earlier_chunks`、`test_s7_import_update_preserves_owner_status_created_at` | `core/tests/s7_extensions.rs` |
| BR-09 错误回流/50% 中止/24h 映射复用 | `test_s7_import_error_ratio_abort_and_mapping_reuse`、`test_s7_import_api_preview_commit_and_errors_csv` | `core/tests/s7_extensions.rs`、`server/tests/s7_extensions_api.rs` |
| BR-13 自定义字段列/过滤 + BOM + 掩码 | `test_s7_export_custom_filter_and_column` | `server/tests/s7_extensions_api.rs` |
| BR-10 加标签/改状态逐条结果 | `test_s7_batch_add_tag_and_change_status` | `core/tests/s7_extensions.rs` |
| Web 服务端搜索/视图过滤/导入导出接线 | `test_s7_web_search_uses_server_endpoint`、`test_s7_web_view_scope_and_custom_filter`、`test_s7_web_import_and_export_endpoints` | `web/src/s7.test.ts` |

## 8 2026-12-17 UI 质量修复增补（真实浏览器）

> 本节为修复分支 `fix/ui-quality-remediation` 的增补记录，不改写上文历史条款；逐项命令、截图、AX/console/network 与产品库哈希见 `crm-car-ui-remediation/remediation-output/evidence/`。

| 项 | 结论 | 本次实测证据 |
|---|---|---|
| F1–F11 | PASS | `scripts/run_ui_acceptance.sh`（真实 Chromium 159/CDP，1440×900、1024×768、390×844）退出码 0，15/15 自动断言通过；`FIX3/ui-acceptance-result.json` 与 14 张截图 |
| R-001(1) | PASS | 真实 UI 以 admin 建 account/opportunity 自定义字段（number/enum/bool/date/url/text），表单按类型校验、创建后列表与视图列显示；`FIX2/r001-custom-fields.json` |
| R-008(1) | PASS | viewer 真实账号：客户页导出按钮禁用，`GET /export/accounts.csv` 返回 403；`FIX2/r008-viewer.json` |
| R-009(3) | PASS | 真实重复候选差异展示；override 空 reason 被拦截，填写后可创建；`FIX2/r009-duplicates.json` |
| R-011(2) | PASS | 临时库 201 条全选，转后台作业并显示 201/201 进度、作业 ID 与 30 条失败清单；`FIX2/r011-batch.json` |
| BR-07 | PASS | 真实 sync 冲突；Web 冲突页显示字段级 diff，逐字段选择后提交 `fields`，冲突解除、`row_version` 递增；`FIX2/br07-conflict.json` |
| R-017(1) | PASS | 硬编码测试扩展至生产 `.ts`/`.tsx`（排除测试与 `i18n.ts`）；用户文案迁入资源；`pnpm --dir web test` 41 passed；`FIX1/web-test.log` |

## 9 2026-12-17 平台客户端增补（0.2.0）

> 本节只更新平台范围与新增客户端的验收证据，不改写 R-001…R-018 的历史结论。

| 项 | 0.2.0 结论 | 证据 |
|---|---|---|
| N6 Windows/Android 客户端 | **在线客户端已交付**：Windows x64 NSIS、Android universal APK（arm64-v8a + x86_64），复用 Web 界面并连接自托管 `crm-server`；无离线本地库/DPAPI | `deliverables/evidence/platform-clients/`、`docs/release/PLATFORM-CLIENTS.md` |
| Q8 Android | 采用**在线 Web 界面复用**实现，而不是仅外勤录入页；离线移动端仍不在范围 | 同上 |
| C3 Windows DPAPI | Windows 客户端为在线客户端，未实现 DPAPI；完整本机加密仍只在 Arch 桌面端 | `docs/release/KNOWN-LIMITATIONS.md` §5 |
| 版本与构建 | 八处版本统一为 `0.2.0`；`scripts/release.sh` 产出 Windows/Android 产物；`scripts/release-clients.sh` 可单独重建 | `target/logs/` 与发行包 `MANIFEST.md`/`SHA256SUMS` |
| Android 运行验证 | API 37 x86_64 模拟器：安装、本地网络权限弹窗、服务器地址输入、登录、强制改密、账户页加载 | `deliverables/evidence/platform-clients/` |
| Windows 运行验证 | 交叉编译与 NSIS 打包成功；未在真实 Windows 主机运行（原因见已知限制） | 同上 |
