# DECISIONS · 关键决策与取舍

> 每条决策都写：选了什么、为什么、代价、怎么回退。与需求原件冲突时以原件为准。

## D1 栈 = A2（Tauri 2 + Rust 领域核 + React/TS）

- 选：`core/`（Rust：领域 + 应用 + 6 端口）→ `desktop/`（Tauri 2，Linux 先行）、`web/`（React PWA）、`server/`（axum + SQLite）。
- 为什么：四端复用率最高（Linux/Windows/Android 复用 core，Web 复用 React）；离线天然；单进程安装；K2 的"领域层不依赖 UI"由 Rust 侧强约束。
- 代价：Rust + TS 双栈；Tauri 依赖 WebKitGTK；编译慢（与"质量 > 效率"一致）。
- 被否：A1（.NET 8 + WPF）只能 Windows、Web 端要重写；A3（C/S + PostgreSQL）单机部署重、离线需缓存层。

## D2 同步 = 自托管 server + 增量协议 v1

- 选：一台 Arch 机器跑 `server/`；`change_log` 增量（`since`/`seq` 游标）、`row_version` 乐观锁、字段级不相交自动合并、冲突表 + 裁决 UI（BR-07）、墓碑 `op=delete`、`change_id` 幂等、设备注册、离线队列。
- 为什么：四端同步必须有中心游标；原件 §8/K3 已经给了 row_version + 墓碑 + change_log 的模型，顺着做不返工。
- 代价：需要运维一台服务；Web 端离线受限（在线为主）。
- 回退：server 可替换为其他实现，协议与表结构不变。

## D3 加密跨端

- 选：库 SQLCipher `AES-256` 页级；附件 `AES-256-GCM`；Arch 用 `libsecret`/Secret Service 托管主密钥；Web 用 `Argon2id` 口令派生 + `WebCrypto` 仅内存；恢复码换机。
- 为什么：R-013 的原方案是 Windows DPAPI，本期不支持 Windows；用平台等价物替换，保留"密钥不落盘明文、换机需恢复码"的验收语义。
- 代价：Web 端口令强度决定安全下限；Arch 无 keyring 时降级要提示。
- 回退：Windows 实现时加 DPAPI 提供者，接口不变。

## D4 本期范围

- 本期：ArchLinux 桌面 + Web PWA + 同步服务；Windows/Android 只留模型位与协议位。
- 非目标 N1–N6 一律不做。
- Q1–Q8 取 B.5 默认：单机优先但多端同步；乐观锁 + 字段级合并；字段级权限；按 name+domain+phone+tax_no 去重；桌面全离线、Web 在线；按赢单时间、金额不含税；项目维度用自定义字段；Android 按外勤录入预留。

## D5 P* 的 4000 字符硬上限

- 事实：RMP 的不变式 i4 要求 canonical ≤4000；P* 最终 3971。
- 取舍：P* 只放"不可协商的流程与约束"，细节压进 `refs/施工手册.md`，P* 第 1 步要求先读它。
- 代价：P* 不能自包含全部规格；执行者必须先读手册。
- 回退：若框架放宽上限，可把手册要点上提。

## D6 判据口径

- 37 条判据全部定义在《施工与验收报告》上（章节 / 必含事实 / 禁含 / 篇幅），rho_C0=1.0。
- 迭代期由评审者判断"P 是否强制报告满足该条"；`kit/verify.py` 是同一契约的可执行版本，交付后用它复核。
- 已知偏差：必含事实的"最小命中次数"是给报告正文定的，P 里只给锚点（如 M-01…M-12、S0–S3）；评审按"报告会展开"判过，`verify.py` 会对报告正文做计数。

## D7 质量优先的排序

- 用户给定：token 消耗 ≈ 产品质量 > 项目效率。已写进 P* 的 Task/Checks（"质量与证据优先于进度与 token；实现可分包并行，验收由主代理亲自跑"）。
- 对本会话的影响：读全量需求、每轮记证据、额外写施工手册与验收套件；不以"省轮次"提前停机（走到 ΔE=0 才停）。
