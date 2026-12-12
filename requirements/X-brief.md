# 需求简报 · 需求想法细节.txt

- 源文件：`/mnt/persistent/DSH NEXT/CRM-Car/requirements/需求想法细节.txt`
- sha256：`758112c349ad4cfc50891887949e9f590c67efbf817f675879c7d86ee5f28d11`
- 规模：33496 字符 / 637 行；原文不复制，按行号回查。
- 用法：把本简报作为需求 X 传给提示词；需要原文时用 `reqfile.py slice --lines Lx-Ly`。

## 需求条目

- **R-002** P0 `L93-L93` · 验收：1) 以 rep 写入一条 account，调用链依次经 M7 鉴权、M10 审计、M11 缓存失效，audit_log 有对应记录；2) 构造跨模块直接 UPDATE 对方表，静态检查/代码评审必须拒绝；3) 无权限写入返回 denied 并写 audit(result=denied)，业务表不变。
  > *统一数据流规则**：所有写入必须经 M7 鉴权 → M10 记审计 → 触发 M11 缓存失效；跨模块引用只允许「id 外键 + 端口接口」，禁止跨模块直接改对方表。
- **R-003** P0 `L132-L133` · 验收：1) 建 6 层客户层级，第 6 层保存被拒并提示深度≤5；2) 父级指向自身后代，保存被拒并提示禁止环；3) 客户存在 stage∉{W,L} 的商机时删除，阻断；4) 关闭全部商机后删除，仅置 deleted_at 软删且引用保护生效。
  > | account–contact | 1:N | 删除客户前必须无未终结商机 |
- **R-007** P0 `L208-L208` · 验收：1) rep 转给同团队用户，成功；2) rep 转给其他团队用户，拒绝；3) scope=team_tree 的 manager 跨团队转交，成功；4) rep 跨团队转交，拒绝，仅 director/admin 可执行；5) 转交后 owner_id/team_id 同步更新并写审计。
  > | 转交条件 | 目标用户须与转交人同团队，或转交人 scope ≥ team_tree；跨团队转交仅 director/admin |
- **R-009** P0 `L242-L242` · 验收：1) 新建/导入 account 命中 norm_name、domain、tax_no、phone+相似度任一，不直接落库，进入疑似重复队列，候选按命中键数降序且≤10；2) 选「合并到已有」，引用重指向目标、源置 merged、写 E22，7 天内可撤销，超期撤销被拒；3) 选「新建并 override」，admin 必填 reason，合并前强制展示候选差异；4) 导入重复按 BR-08 update 模式更新而非新建。
  > | BR-01 客户去重 | 新建或导入 account，且满足任一：norm_name 完全相等／domain 非空且相等／tax_no 非空且相等／(phone 相等 且 name 相似度≥0.85) | 阻止直接落库，进入「疑似重复」队列，返回候选（按命中键数降序，最多 10 条），用户三选一：合并到已有／新建并标记 override／取消 |
- **R-010** P0 `L247-L247` · 验收：1) stage→W 且 amount≤0，阻断；2) stage→W 且 expected_close_date 为空，阻断；3) 条件满足放行，actual_close_date=now、写 E04、M11 缓存重算；4) admin 豁免 amount 校验，必填 reason 并写审计；5) 赢/输原因未填置「未填写」并计入缺失率，不阻断。
  > | BR-06 赢单校验 | stage→W | 阻断条件：amount≤0 或 expected_close_date 为空；放行后 actual_close_date=now，写 E04，重算 M11 缓存 |
- **R-013** P0 `L318-L318` · 验收：1) 直接打开库文件无可读明文，确认 AES-256 页级加密；2) 附件为 AES-256-GCM，密钥由 Windows DPAPI 保护；3) 全盘搜索与配置文件中无明文密钥；4) 更换机器未导出恢复码无法解密，导入恢复码后可解密。
  > | 加密 | 静态数据 | 库文件 AES-256 页级加密；附件 AES-256-GCM；密钥由 Windows DPAPI 保护 | 密钥不落盘明文；更换机器需导出恢复码 |
- **R-001** P1 `L17-L17` · 验收：1) admin 在 account/opportunity 建自定义字段，覆盖 E16 全部 data_type，保存后表单按类型校验、列表可显示；2) 保存含 filter/sort/columns 的私有视图，重登后仍可复现；3) 单次过滤第 4 个自定义字段时提示「请减少自定义字段条件」，indexed=false 字段不可作为过滤项。
  > | G3 | 管理员可扩展字段与视图，不需改代码 | 12 种自定义字段类型 + 保存视图持久化 |
- **R-018** P1 `L136-L137` · 验收：1) 同一合同再关联第 2 个商机，拒绝（合同最多对应 1 个商机）；2) 同一商机挂多份合同（补充协议），允许；3) 合同明细行金额合计与合同金额相差 >0.01，阻断保存；4) 差额 ≤0.01，允许保存并按明细行合计校准。
  > | contract–contract_line | 1:N | 明细行金额合计须等于合同金额（差异 >0.01 阻断保存） |
- **R-004** P1 `L144-L153` · 验收：1) lead→customer 直接迁移，拒绝；2) active→customer 但无 effective 合同，拒绝；3) active→customer 且有 effective 合同，成功并写状态历史；4) lead→churned 未填 loss_reason 或 customer→churned 未填 churn_reason，拒绝；5) merged 状态尝试任意迁移，拒绝；6) dormant→active 未填 reason，拒绝，12 个月无活动自动置 archived_at；7) churned→active 未填 reason 或未生成「复活确认」任务，拒绝。
  > | active 跟进中 | customer, dormant, churned | lead | →customer 需存在 effective 及以上合同（BR-05） |
- **R-005** P1 `L155-L165` · 验收：1) S2→W 且 amount=0，阻断；2) S3→W 且 expected_close_date 为空，阻断；3) →L 未填 win_loss_reason，阻断；4) 跨级后退未填 reason，阻断；5) 管理员在 W 后≤24h 撤销，回 S3 并写审计，超 24h 或非管理员撤销被拒；6) 每次迁移写 E04，S1 后退未填 reason 或未清空 actual_close_date，拒绝。
  > | W 赢单 | —（撤销除外） | 任意阶段, L | 撤销限管理员且距变更 ≤24h，撤销后回 S3 并留审计 |
- **R-006** P1 `L167-L167` · 验收：1) draft→performing、pending_approval→performing，拒绝；2) draft→pending_approval→effective→performing，逐级成功；3) completed/terminated 再迁任意状态，拒绝；4) terminated 仅可自 effective/performing 进入，且必填 terminate_reason。
  > **状态机 C：合同（E05.status）**：draft → pending_approval →（驳回回 draft | effective）→ performing →（completed | terminated）。
- **R-008** P1 `L224-L254` · 验收：1) viewer 触发导出，入口不可用或接口拒绝；2) rep 导出 CSV 为 UTF-8 BOM，仅当前视图列与过滤，tax_no/mobile 由服务层裁剪掩码，前端只收裁剪后数据；3) 单次>5 万行，提示 admin 二次确认并写 audit；4) 导出包不含附件二进制，仅含 storage_key。
  > | BR-13 导出 | 触发导出 | 按当前视图列+过滤导出 CSV(UTF-8 BOM)/XLSX；字段级掩码在服务层裁剪 | 单次 >5 万行需 admin 二次确认并写 audit；viewer 不可导出；导出文件不含附件二进制，只含 storage_key |
- **R-011** P1 `L251-L251` · 验收：1) 勾选 200 条改 owner/加标签/改状态/软删，同步执行并返回逐条结果；2) 勾选 201 条，转后台作业并显示进度与失败清单；3) 勾选含数据范围外记录，整批拒绝并列出越权 id；4) 批量软删遇被引用记录，跳过并报告原因。
  > | BR-10 批量边界 | 列表勾选 N 条执行改 owner／加标签／改状态／软删 | N≤200 同步执行并返回逐条结果；N>200 转后台作业，显示进度与失败清单 |
- **R-014** P1 `L335-L337` · 验收：1) 扫描业务表，无绝对路径字段，附件仅 content_hash/storage_key/storage_kind；2) 静态检查领域层不引用 UI 类型、UI 事件内无 SQL/业务判断、6 个端口由宿主注入；3) 业务表含 updated_at/row_version/origin_device_id/deleted_at，主键为客户端 ULID，change_log 只追加；4) 跨端增量包只含实体字段值与 row_version/时间戳，不传 UI 结构。
  > | K1 | 文件与路径 | 业务表禁止出现任何绝对路径。附件只存 `content_hash` + `storage_key`（逻辑键，如 `blob/ab/cd/abcd…`）+ `storage_kind ∈ {local_blob, remote_blob}`；导出模板只存模板定义 JSON，不存文件路径；备份只存相对根 + 清单 |
- **R-015** P1 `L428-L574` · 验收：1) owner_id 指向 disabled/locked 用户，拒绝；2) 同一客户保存第 2 个 is_primary=true 联系人，拒绝；3) 活动未挂客户（account_id 为空）或挂 contact/opportunity/contract 但属其他客户，拒绝；4) opportunity.amount<0 或 →W 时=0，拒绝；5) sign_date 晚于 today+1 年，拒绝；6) 首登/重置后 must_change_pwd=true，未改密只能进改密页；7) custom_field_value 只写对应 value_* 列，其余列为 null。
  > | owner_id | ref(E12) | 是 | 否 | 当前用户 | 必须 active |
- **R-016** P1 `L592-L592` · 验收：1) 修改用户角色/scope/字段可见性，保存后下一次请求即按新权限裁剪；2) 已登录会话本地缓存仍为旧值，重新登录后刷新；3) 被降权用户未重登时访问原可见字段，服务端拒绝或掩码，不依赖本地缓存。
  > | 权限变更生效 | 立即生效，需重新登录才刷新本地缓存 |
- **R-012** P2 `L277-L277` · 验收：1) 构造 100 个期初 active/customer 客户，窗内 5 个转 churned，流失率=5%；2) 合并产生的 churned 不计入分子；3) 期初取窗口首日 00:00 状态快照；4) 分母为 0 显示「—」；5) 同参数重算结果可复现。
  > | M-11 | 客户流失率 | count(窗内 status→churned) ÷ 期初活跃客户数 | 窗起点状态快照 | E01 + E18(状态历史需扩展) | 期初=窗口首日 00:00 时 status∈{active,customer}；合并导致的 churned 不计 |
- **R-017** P2 `L321-L321` · 验收：1) 切换 locale=zh-CN/en-US，界面文案来自资源文件，代码中无硬编码文案；2) 日期按 ISO-8601 存储、按 locale 显示；3) 金额以 dec(18,2)+currency 分离存储，切换币种不丢精度；4) 同一数据在两种 locale 下显示不同但存储值一致。
  > | 国际化 | 范围 | zh-CN 首发，en-US 预留；日期存 ISO-8601，显示按 locale；金额 dec(18,2)+currency 分离存储 | 文案外置资源文件，禁止硬编码 |
