# S9 A2→A6 会话链规则（用户 2026-12-13 明确授权）

> 用户要求“安排从 A2 到 A6 的会话链”。本文件是链上每个顶层会话的收口依据：
> 一个单元一个 fresh 会话、严格串行、PASS 才排下一单元；**禁止预创建多个 schedule、禁止并行、禁止跳过失败单元**。
> 该授权只覆盖 A2→A6；A6 之后停，B1 及以后仍等待用户确认。

## 单元顺序

`S9.A2 用户管理 UI → S9.A3 身份同步 → S9.A4 桌面 profile/多用户 → S9.A5 权限/掩码对齐 → S9.A6 归属/转交/离线拒绝`

## 每个单元 PASS 后（A2–A5）

1. 按该单元门禁跑绿；证据落 `s9/evidence/<unit>/`；更新 `STATE.md`。
2. `git switch master && git merge --no-ff s9/<unit>`；commit `S9.<UNIT>: <标题>`；tag `s9.<unit>`。
3. 删除本单元锁 `s9/queue/S9.<UNIT>.lock`；写 `s9/queue/CHAIN`：
   ```text
   enabled=1
   next=S9.<NEXT>
   max_units=14
   ```
4. 创建下一单元锁 `s9/queue/S9.<NEXT>.lock`。
5. 用 `schedule_create` 排下一单元（一次性、新会话）：
   - `title`：`S9.<NEXT> <标题>`
   - `target`：`new`
   - `rrule`：`DTSTART:<当前 UTC+2 分钟，YYYYMMDDTHHMMSSZ>` 换行 `RRULE:FREQ=DAILY;COUNT=1`
   - `prompt`：`用 s9/ 工作区执行 S9.<NEXT>：读 s9/prompts/units/<next>.md 与 s9/prompts/units/chain-a2-a6.md 并严格照做。只做 S9.<NEXT>；PASS 后按链规则继续；A6 后停。`
6. 更新 `STATE.md`：本单元完成、下一单元已排期、链 `enabled=1,next=S9.<NEXT>`；写 `CONTEXT.md`。
7. 当前会话停止，不在此会话执行下一单元。

## 失败处理

- 同一单元 FAIL 最多退回 1 次；第 2 次失败：不合并、不打 tag，`STATE.md` 写阻塞原因/证据/下次第一条命令；
  `CHAIN` 置 `enabled=0`，删除本单元锁，**不排下一单元**，向用户报告。
- 发现需求冲突/需要用户决策：同样停链，写 STATE，不擅自扩范围。

## A6 收口

- A6 PASS 后：merge/commit/tag `s9.a6`；删除 `S9.A6.lock`；`CHAIN` 置 `enabled=0, next=S9.B1`；
  更新 `STATE.md`（A6 完成、B1 等待用户确认）；**不排期 B1**；停止。
