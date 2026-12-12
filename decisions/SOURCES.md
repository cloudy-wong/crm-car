# SOURCES · 来源与溯源

## 需求输入

| 文件 | 来源 | sha256 | 核对 |
|---|---|---|---|
| `refs/需求想法细节.txt` | `/mnt/persistent/DSH NEXT/CRM-Car/requirements/需求想法细节.txt`，经 reqfile 只读副本 `.reqcache/需求想法细节/source.txt` | `758112c349ad4cfc50891887949e9f590c67efbf817f675879c7d86ee5f28d11` | 与原件一致；reqfile `verify.json` 回查 18 条引文通过 |
| `refs/X-brief.md` | `/mnt/persistent/DSH NEXT/CRM-Car/X-brief.md`（reqfile 简报） | `c1b952d80d15112d4fad65d8fcc65d4faed4fe34ae3b1b8d34e86826b7f01441` | 逐字复制 |
| `refs/端与同步补充.md` | 用户 2026-12-12 23:35 消息（逐字引用见文件） | `25a67fcbfbe9021000896aa95a92a2837a0150b01f6718e9200e0dba0199b517` | 本会话编写，含原件对应 |

## 本会话编写

| 文件 | 说明 |
|---|---|
| `refs/施工手册.md` | P* 的展开（阶段门禁、同步协议、加密、BR 验收点、坑）；sha256 `eea138f2a5c8e31de3d01c0edcdb6160be3b42e028cf31839ad4e90660f0821b` |
| `kit/scripts/verify.py` | 交付自检；`--selftest` 通过；sha256 `c790454aca75e7db31cf0dff07d96b5607d8fed1e72cc57d8f745603998b48e4` |
| `kit/templates/report-template.md` | 11 节报告骨架 + 18 行验收矩阵 |

## RMP 运行态

- 契约：`run/output-spec.json`（从 `output/crm-car/work/output-spec.json` 经 `spec.py import` 写入）→ `spec.py derive` → `spec.py freeze`（lock `d13a78de02f26981`）。
- 判据 37 条，rho_C0=1.0；P0 经用户确认（`p0_ack`）后开始迭代。
- 轮次：r000…r011；评审记录 131 条（`run/records.jsonl`），score 事件 5 次（第 4/7/8/10/11 轮）。
- 最终 P*：canonical hash `7b911a7cee70bcbe`，3983 字符（≤4000）。
- 成本守卫：最高 payload_ratio 0.8436（<0.9）；`no_improve_streak=2` 触发暂停一次，向用户报告并确认后 `cost.py ack` 放行；未使用 token 预算。

## 独立评审（reviewer-p6）

- 对象：P6（`output/crm-car/work/review-p6.md`）；判据素材 `output/crm-car/work/review-criteria.txt`。
- 结论：37 条中 36 pass、1 fail（`c34` 空泛承诺未禁）；另报 5 处内部矛盾、5 个关键缺口、5 处 overreach（详见 `报告` 与下方处理）。
- 处理：第 9–10 轮在 P* 内修正可容纳项（`c34` 禁令、Q1/Q5 覆盖、只追加表豁免、Web 写经 server、性能按 §8 规模）；其余写入 `refs/施工手册.md` §13（认证/服务端写路径/附件 blob/证书与一键启动/性能表/M-11 用 E19/阶段映射/用例粒度/篇幅单位）。
- 已闭环：E18 编号冲突在 `AGENTS.md` §2 裁定（以 B.1 为准，M-11 用 E19）；`{refs}` 变量取消（工作区改用相对路径）。
- 评审员在返回结论后已结束；不再占用会话。

## 环境

- 工作区：`/mnt/persistent/NewPrompts/RMP-Recursive-Evolver`（RMP-Recursive-Evolver v2 骨架）。
- Python 3.12.14（`bin/py` 解析）；DSH 桌面版会话 `lead`。
- 时间基准：`Asia/Shanghai`；本轮时间为 2026-12-12。
