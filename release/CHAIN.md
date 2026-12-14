# 顺序会话链（可选：完成一个单元后自动开下一个）

> 目标：R0 完成 → 程序化地开 R1 的新顶层会话，按 `ROADMAP.md` 顺序推进；不并发、不跳单元。
> 前提：用户明确授权创建一次性 schedule。默认 `queue/CHAIN` 为 `enabled=0`，不自动开。

## 结论

- 原生可用的顺序链是 **`schedule_create` + `target:new`**：每个单元完成并通过门禁后，由当前会话创建"下一个单元"的一次性定时任务；到点 DSH 新开一个顶层会话并投递提示词。
- 备选：用户手动开新会话并说「用 release/README.md 工作」。
- 不建议直接调内部 API 或自写脚本点 GUI 按钮。

## 队列

- `release/queue/CHAIN`：链开关与下一个单元。
  ```text
  enabled=0
  next=R0
  max_units=7
  ```
- `release/queue/<unit>.lock`：防重复调度（git 忽略）。
- `release/STATE.md`：唯一进度源；调度前必须更新。

## 每次结束会话的固定动作

1. 读 `STATE.md`，确认当前单元与 `queue/CHAIN.next` 一致；不一致就停，不调度。
2. 执行当前单元，按契约跑门禁 + 独立 verifier。
3. **只有 PASS 才继续**；FAIL 则写 `STATE.md` 阻塞原因，删除/禁用 `queue/CHAIN`，不调度下一单元。
4. PASS 后：
   - 更新 `STATE.md`（当前单元、证据、下一单元、下次第一条命令）；
   - 提交 +（如需）tag；
   - 计算下一单元（`ROADMAP.md` 顺序，跳过已 done）；
   - 写 `queue/CHAIN.next=<next>`；
   - 调 `schedule_create`（仅当用户已授权）：
     - `title`: `发行下一单元 <next>`
     - `target`: `new`
     - `rrule`: 当前时间 + 60 秒，`Asia/Shanghai`，一次性（`FREQ=DAILY;COUNT=1`）
     - `prompt`: 见下。
   - 当前会话结束（不要边等边做下一单元）。
5. 新会话到点启动，读 `STATE.md`，重复。

## 新会话提示词（模板）

```text
用 release/README.md 工作（CRM-Car 发行工作区）。当前单元：<NEXT>。
先读 release/STATE.md、release/EXECUTION-CONTRACT.md、release/ROADMAP.md 的该单元、release/TASKS.md 的该单元、release/prompts/units/<next>.md。
只做该单元；按 release/prompts/phase-worker.md 起 fresh 子代理，完成后起独立 verifier（release/prompts/verifier.md）。
只有门禁+verifier PASS 才提交/tag，并按 release/CHAIN.md 调度下一个单元；FAIL 则停链并写 STATE。
不要并发开下一个会话；不要读 requirements/specs 全文；不改 s9* tag。
```

## 防重复/防跑飞

- 调度前检查：`queue/CHAIN.enabled=1`、`next` 匹配、没有 `<unit>.lock`。
- 调度后写 `queue/<unit>.lock`；新会话启动先读 lock/STATE，若该单元已完成则跳到下一个或停。
- 最多 7 个单元；`max_units` 用尽后停链，等待用户确认。
- 用户可随时把 `enabled=0` 或删除 schedule 暂停。
- 如果 DSH 在到点前退出，一次性 schedule 可能错过；恢复后只投递最近一次错过的 occurrence；不确定时手动开新会话。
