# S9 B1→B4 会话链规则（用户 2026-12-14 明确授权）

> 用户要求“安排 B1-B4 的会话链，每个阶段一个会话，下一分钟开始 B1”。
> 本文件是链上每个顶层会话的收口依据：一个单元一个 fresh 会话、严格串行、PASS 才排下一单元；
> **禁止预创建多个 schedule、禁止并行、禁止跳过失败单元**。该授权只覆盖 B1→B4；B4 之后停，S9.12 及以后仍等待用户确认。

## 单元顺序

`S9.B1 30 人并发 → S9.B2 附件服务端/协议 → S9.B3 附件客户端 → S9.B4 容灾实现`

依赖：B1 只依赖 A5（已收口）；B2 依赖 0B/A5；B3 依赖 B2；B4 依赖 0C/B2。**必须串行**。

## 每个单元 PASS 后（B1–B3）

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
   - `prompt`：`用 s9/ 工作区执行 S9.<NEXT>：读 s9/prompts/units/<next>.md 与 s9/prompts/units/chain-b1-b4.md 并严格照做。只做 S9.<NEXT>；PASS 后按链规则继续；B4 后停。`
6. 更新 `STATE.md`：本单元完成、下一单元已排期、链 `enabled=1,next=S9.<NEXT>`；写 `handoff/<unit>.md`。
7. 当前会话停止，不在此会话执行下一单元。

## 失败处理

- 同一单元 FAIL 最多退回 1 次；第 2 次失败：不合并、不打 tag，`STATE.md` 写阻塞原因/证据/下次第一条命令；
  `CHAIN` 置 `enabled=0`，删除本单元锁，**不排下一单元**，向用户报告。
- 发现需求冲突/需要用户决策（如 B4 外部 S3/SFTP 无凭据、B2 方案 C 授权口径）：停链，写 STATE，不擅自扩范围。

## B4 收口（链终点）

- B4 PASS 后：merge/commit/tag `s9.b4`；删除 `S9.B4.lock`；`CHAIN` 置 `enabled=0, next=S9.12`；
  更新 `STATE.md`（B4 完成、S9.12 整合等待用户确认）；**不排期 S9.12**；停止。
