# S9 任务清单与验收口径

> 勾选状态以 `STATE.md` 为准；本文件是“每个单元必须做什么/怎么算过”的详细清单。
> 示例用例名仅为命名约定，实际以实现为准，但必须有正例+反例。

## S9.0A 身份/租户/权限设计

- [ ] 身份权威模型：server 唯一权威；桌面拉取/映射；离线策略。
- [ ] 用户管理 API/UI 契约：字段、权限、审计、临时密码、撤销、last-admin。
- [ ] 桌面 profile 模型：目录、密钥、token、端口/锁、切换/退出、迁移。
- [ ] 权限缓存：role/scope/field visibility/permission epoch；刷新与失效。
- [ ] owner/team 受控同步：哪些角色可改、冲突、审计、服务端校验。
- [ ] 威胁模型：同 OS 用户、同 uid 进程、profile 隔离边界。
- [ ] 迁移：现有单用户库 → admin profile；旧数据/基线。
- [ ] 验收矩阵：每个需求 1 正例 + 1 反例。
- 证据：`s9/design/identity.md` + 独立评审 PASS。

## S9.0B 附件同步设计

- [ ] blob 协议：元数据/内容分离、分块、断点续传、SHA-256、去重。
- [ ] CEK/方案 C：server 解密流式；admin-only；离线不可看；密钥轮换/丢失。
- [ ] 权限：内部附件 403、scope、下载审计。
- [ ] 离线队列、重试、限速、配额、GC/墓碑、引用计数。
- [ ] 备份/容灾一致性；200MB 上限；失败/损坏处理。
- [ ] 验收矩阵（上传/下载/去重/续传/越权/损坏/GC）。
- 证据：`s9/design/attachments.md` + 独立评审 PASS。

## S9.0C 容灾设计

- [ ] 目标：RPO 15min / RTO 2h；B 档。
- [ ] S3 兼容 + SFTP 双后端；MinIO 自建部署。
- [ ] 加密：客户端加密、密钥分离、管理员离线保管/恢复码。
- [ ] 调度/保留：15min 快照、每日全量、保留策略、完整性校验。
- [ ] 恢复演练：干净主机、DB+附件、清单比对、RTO 计时。
- [ ] 监控/告警/失败重试；RPO/RTO 边界与不达标说明。
- 证据：`s9/design/dr.md` + 独立评审 PASS。

## S9.A1 用户管理 API

- [ ] `GET/POST/PATCH/DELETE /admin/users`（或等价），admin-only。
- [ ] 角色/团队分配、临时密码 + 首登改密、禁用/启用、撤销会话/设备。
- [ ] last-admin 保护；越权/自降权/跨 scope 拒绝。
- [ ] 审计：actor、前后值、result；denied。
- [ ] 测试：创建 rep/manager、禁用后 401、角色变更下一次请求生效、last-admin 拒绝、审计行。
- 证据：`s9/evidence/a1/SUMMARY.md` + 全量门禁。

## S9.A2 用户管理 UI

- [ ] admin 可见；非 admin 403/隐藏；列表/新建/编辑/禁用/重置。
- [ ] 错误/加载/空态；i18n（zh/en）；组件测试。
- [ ] 不直连 SQL、不在 UI 做业务判断。
- 证据：`web/src/s9_user_admin.test.tsx` + 全量门禁。

## S9.A3 身份同步

- [ ] 协议扩展 `user/team/role`（或映射表）；顺序：team→role→user。
- [ ] 权限 epoch/字段可见性同步；删除/禁用/团队移动。
- [ ] 冲突策略：server 权威；本地冲突可见。
- [ ] 测试：新用户拉到、角色变更、团队移动、禁用、FK/顺序、重复幂等。
- 证据：`core/tests/s9_identity_sync.rs` + 全量门禁。

## S9.A4 桌面 profile/多用户

- [ ] 目录/密钥/token/端口/锁；一进程一活。
- [ ] 首次登录联网绑定；离线解锁；切换需退出；退出清理会话。
- [ ] 现有单用户库迁移 admin profile；新用户空 profile 拉取。
- [ ] 测试：profile 隔离、锁冲突、切换、迁移、崩溃恢复。
- 证据：`core/tests/s9_profiles.rs` + desktop 手测/脚本。

## S9.A5 权限/掩码对齐

- [ ] 本地 role/scope/field visibility 与 server 同口径。
- [ ] 列表/详情/搜索/冲突页掩码；不可见字段写忽略 + denied。
- [ ] 权限变更刷新；离线缓存边界。
- [ ] 测试：rep/manager/viewer/admin 四视角；金额/税号/手机/内部备注。
- 证据：`core/tests/s9_permissions.rs` + HTTP 对照。

## S9.A6 归属/转交/离线拒绝

- [ ] `owner_id/team_id` 受控同步；目标 active/scope；客户端不自报。
- [ ] 归属冲突进 UI；裁决；审计。
- [ ] 离线拒绝：`rejected(server)` + 原因 + 可见/可导出；不静默回滚。
- [ ] 测试：转交跨端、越权转交、冲突、离线被拒、重试幂等。
- 证据：`core/tests/s9_owner_transfer.rs` + e2e。

## S9.B1 30 人并发

- [ ] 基线：4C/8G/SSD；数据规模按现有 perf 集。
- [ ] 调优：WAL、读连接池、busy_timeout、短事务、索引、同步批量。
- [ ] 30 VU × 30min；P95 列表/搜索/保存/同步；错误率 <0.1%；无 5xx/死锁/丢更新。
- [ ] 报告：`deliverables/evidence/s9-load.json` + 结论；不达标写差距与下一步。
- 证据：`scripts/s9_load.sh` + JSON。

## S9.B2 附件服务端/协议

- [ ] 上传/下载/分块/续传/SHA-256/去重/200MB。
- [ ] CEK/方案 C：server 解密流式；admin-only；403/审计。
- [ ] 元数据同步/权限/GC/墓碑/引用计数。
- [ ] 测试：真实 TCP、越权、损坏、重复内容、断点、容量。
- 证据：`server/tests/s9_attachments.rs` + e2e。

## S9.B3 附件客户端

- [ ] 按需下载、断点续传、离线排队、重试、校验。
- [ ] 内部附件：非 admin 屏蔽；admin 离线不可看；预取。
- [ ] UI 状态/错误；不阻塞本地 CRUD。
- 证据：`core/tests/s9_attachment_client.rs` + 桌面手测。

## S9.B4 容灾实现

- [ ] S3/SFTP 上传、加密、保留、校验、重试。
- [ ] MinIO 自建部署文档；密钥托管；恢复 CLI。
- [ ] 恢复演练：干净主机、DB+附件、清单、RTO 计时。
- [ ] 监控/告警；失败不删除旧快照。
- 证据：`scripts/s9_dr_drill.sh` + 清单/计时。

## S9.12 整合

- [x] 合并所有分支；全量门禁。
- [x] 更新根 `docs/STATUS.md`、`deliverables/施工与验收报告.md` §4/§8/§10/§11。
- [x] 更新 `s9/STATE.md`/`CHAIN`，提交并打 tag `s9`。
- [ ] 修正 S8.4-B 托盘旧口径（3 处）。
- [ ] 打 tag `s9`；交接说明。
