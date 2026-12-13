# S9.A4 CONTEXT（实测计量与命令）

## 环境

- 仓库：`/mnt/persistent/DSH NEXT/CRM-Car`；分支 `s9/a4-profiles`（未切分支、未合并、未打 tag）。
- 基线：`s9.a3`；开工前复跑全部门禁全绿（`baseline-workspace.log` 224 passed、web 30、desktop 7、static ok）。

## 命令与结果（按执行顺序）

```bash
cargo test --workspace
# 基线 224 passed；A4 后 232 passed / 0 failed（s9/evidence/a4/cargo_test.log）
cargo test -p crm-core --test s9_profiles
# 8 passed / 0 failed / 10.16s（7 验收 + s9_a4_lock_child 子分支）
cargo test --manifest-path desktop/src-tauri/Cargo.toml
# 7 passed / 0 failed
pnpm --dir web test
# 30 passed / 0 failed
pnpm --dir web exec tsc --noEmit
# exit 0
cargo fmt --all --check && cargo fmt --manifest-path desktop/src-tauri/Cargo.toml --check
# exit 0（提交前已 cargo fmt）
python3 scripts/static_check.py --repo .
# ok=true, failures=[]
python3 kit/scripts/verify.py --selftest
# {"ok": true, "selftest": "good accepted / bad rejected"}
python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .
# exit 0，hard_failures=[]
bash s9/scripts/full-gate.sh a4
# S9 GATE PASS · a4（exit 0）
```

## 真实进程锁验证方式

- `s9_a4_second_instance`：父测试先 `ProfileLock::acquire(root)` 并计算 `crm.db` SHA-256；
  用 `std::env::current_exe()` 以 `--exact s9_a4_lock_child --nocapture` 重入测试二进制；
  子进程 `flock(LOCK_EX|LOCK_NB)` 失败 → 断言 `reason=E_PROFILE_LOCKED`、`exit_code()==3` → `std::process::exit(3)`。
- 父测试断言子进程退出码 3、库文件哈希不变、哨兵文件不存在；未使用任何桩。

## 关键路径

- 数据根：`<XDG_DATA_HOME or ~/.local/share>/crm-car`
- profile：`profiles/<ulid>/{profile.json(0600),crm.db,master.key?,}`（目录 0700）
- 进程锁：`runtime/active.lock`（0600，进程生命周期持有）
- 当前 profile：`config/active-profile`（只存 ulid）
- 回退日志：`migration.log`（仅迁移失败时创建）

## 计量

- worker（首版）约 30 次工具调用、~35k tokens（略超 25 次/40k 预算；原因：基线全量门禁与 SQLCipher 全量编译 ~6min，另加 1 次失败格式化后重跑）。
- fixer（退回修复）1 轮：`core/src/profile.rs`、`desktop/src-tauri/src/lib.rs` 等 5 文件、+959/−185；core 8→9、desktop 7→8。
- 验收：verifier 2 轮（FAIL→PASS）；主会话独立复跑 full-gate 1 次。
- 提交前复跑：定向测试 + desktop + full-gate 均 PASS。

## 上下文结论

- top_tool_calls≈34（含读 STATE/契约、状态核对、门禁、交接）；top_context_pct=unknown；worker_attempts=2；verifier_rounds=2；files_read≈14。
- 结论：A4 属偏大单元（core+desktop 两模块、1200+ 行新增），触发“跨 2 模块”拆分条件；本轮以一次退回修复收口，后续 A5/A6 仍按单 worker 串行，若 A5 再触发拆分则拆 A5a/A5b。
