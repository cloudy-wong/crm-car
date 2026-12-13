# 顺序会话链（A 完成 → 自动开 B）

> 目标：A 会话做完一个单元后，程序化地开 B 的**新顶层会话**，按 `ROADMAP.md` 顺序推进；不并发、不同步。
> 前提：用户在启用链时明确授权创建一次性 schedule。
> **注意**：链只负责“换新会话”；新会话内部仍必须遵守 [SESSION-PROTOCOL.md](SESSION-PROTOCOL.md) 的硬预算，否则单会话内部照样会爆。

## 结论

- DSH **没有**“shell 命令立刻新开 GUI 顶层会话”的官方接口；`desktop` profile 由 Electron 独占，CLI 不能直接开它。
- 原生可用的顺序链是 **`schedule_create` + `target:new`**：每个单元完成并通过门禁后，由当前会话创建“下一个单元”的一次性定时任务；到点 DSH 新开一个顶层会话并投递提示词。
- 真正的 shell 脚本方案是 `dsh headless` 循环（见 `scripts/headless-chain.sh`），但它是独立进程/一次性运行，不是 GUI 顶层会话，质量与可纠偏性较差。

## 推荐：自链式 schedule

### 上下文预算（关键）

方案 A **不是**“一个顶层会话连续做 14 个单元”，而是“**一个单元一个顶层会话**”：

- 每个新会话只做 `ROADMAP.md` 的一个单元，做完立即结束；不在同一会话里做下一个。
- 跨单元记忆只来自 `STATE.md` / `design/` / `evidence/`，不来自上一个会话的历史。
- 因此上下文不会跨单元累加；每个会话的固定输入约 5–10k（契约 + STATE + 当前设计节 + 目标文件），worker/verifier 摘要约 2–4k。
- 单会话硬停：上下文约 **40–50%** 或 **30 次工具调用**；写 `handoff` 后停，不硬撑。
- 单单元上限：最多 **2 次 worker 尝试 + 1 次 verifier 退回**；仍失败就停链。
- 触发拆单元：预计改动 >8 个文件、跨 2 个模块、含 2 个迁移、或预计 >20 次工具调用。预先拆：
  - `S9.A4` → `A4a profile/密钥/锁` + `A4b 登录/切换/迁移`
  - `S9.B2` → `B2a 上传/下载/校验` + `B2b CEK/方案 C/GC`
  - `S9.B4` → `B4a S3/SFTP/保留` + `B4b 恢复演练/监控`

### 文件

- `s9/queue/CHAIN`：链开关与下一个单元（运行时可写，git 忽略）。
  ```text
  enabled=1
  next=S9.0A
  max_units=14
  ```
- `s9/queue/<unit>.lock`：防重复调度。
- `s9/STATE.md`：唯一进度源；调度前必须更新。

### 每个会话的固定动作

1. 读 `STATE.md`，确认 `当前单元` 与 `queue/CHAIN.next` 一致；不一致就停，不调度。
2. 执行当前单元，按契约跑门禁 + 独立 verifier。
3. **只有 PASS 才继续**；FAIL 则写 `STATE.md` 阻塞原因，删除/禁用 `queue/CHAIN`，不调度下一单元。
4. PASS 后：
   - 更新 `STATE.md`（当前单元、证据、下一单元、下次第一条命令）；
   - 提交 + 打 tag；
   - 计算下一单元（`ROADMAP.md` 顺序，跳过已 done）；
   - 写 `queue/CHAIN.next=<next>`；
   - 调 `schedule_create`：
     - `title`: `S9 下一单元 <next>`
     - `target`: `new`
     - `rrule`: 当前时间 + 60 秒，`Asia/Shanghai`，一次性：
       ```text
       DTSTART;TZID=Asia/Shanghai:<YYYYMMDD>T<HHMMSS>
       RRULE:FREQ=DAILY;COUNT=1
       ```
     - `prompt`: 见下。
   - 当前会话结束（不要再开下一个；避免同步/双开）。
5. 新会话到点启动，读 `STATE.md`，重复。

### 新会话提示词（由当前会话生成）

```text
用 s9/ 工作区继续 S9 顺序链。当前单元：<NEXT>。
先读 s9/STATE.md、s9/EXECUTION-CONTRACT.md、s9/ROADMAP.md 的该单元。
只做该单元；按 s9/prompts/phase-worker.md 起 fresh 子代理，完成后起独立 verifier。
只有门禁+verifier PASS 才提交/tag，并按 s9/CHAIN.md 调度下一个单元；FAIL 则停链并写 STATE。
不要并发开下一个会话；不要读 crm-car-design/。
```

### 防重复/防跑飞

- 调度前检查：`queue/CHAIN.enabled=1`、`next` 匹配、没有 `<unit>.lock`。
- 调度后写 `queue/<unit>.lock`；新会话启动先读 lock/STATE，若该单元已完成则直接跳到下一个或停。
- 最多 14 个单元；`max_units` 用尽后停链，等待用户确认。
- 用户可随时把 `enabled=0` 或删除 schedule 暂停。
- 如果 DSH 在到点前退出，一次性 schedule 可能错过；恢复后只投递最近一次错过的 occurrence；不确定时手动开新会话。
- 当前会话创建 schedule 后必须停止；不要边等边做下一单元。

## 备选：headless shell 循环

见 `scripts/headless-chain.sh`。适合“无人值守跑设计/审计/报告”的批处理，不适合需要人工裁决的代码单元：
- 每个 `dsh headless` 是独立进程，不进入 GUI 顶层会话；
- 没有人工批准/纠偏；
- 失败即 `break`，不会自动重试；
- 会用同一工作区文件，必须串行。

## 不推荐

- 直接 curl 内部 `/api/session/create`：未公开、认证/信任复杂、随版本变化。
- 自写 Electron/插件去点“新建会话”：维护成本高，S9 不值得。
- 预创建 14 个定时任务：无法保证前一个 PASS，可能并发/跑飞。
