#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""按阶段生成「开始/结束」会话提示词。

用途：任何新会话都可以直接跑这个脚本，把提示词打出来复制，不用记模板。

用法
  python3 kit/scripts/stage_prompt.py --list          # 阶段与进度
  python3 kit/scripts/stage_prompt.py --next          # 下一个未收口阶段（看 git tag）
  python3 kit/scripts/stage_prompt.py --stage S4      # 指定阶段
  python3 kit/scripts/stage_prompt.py --all           # 全部阶段
  python3 kit/scripts/stage_prompt.py --from S5       # 从某阶段起往后全部
  python3 kit/scripts/stage_prompt.py --stage S4 --plain   # 不带代码围栏

判定规则：git tag `s<n>` 表示 S<n> 已收口；`s0-s1` 视为 S1 已收口。
退出码 0=正常 2=用法错误
"""
from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

VERSION = "1.1"

STAGES = {
    "S0": {
        "name": "立项",
        "entry": "（无）",
        "scope": ["读 requirements/ 三份 + specs/施工手册.md", "建 docs/R-MATRIX.md：18 条 R 的每条验收条目各一条用例", "非目标 N1–N6、Q1–Q8、冲突裁定记录"],
        "gate": "人工核对 R-MATRIX 18/18，80 条用例",
        "exit": ["R-001…R-018 每条的验收条目都有用例", "非目标、Q 取值、冲突裁定记录在 docs/STATUS.md"],
        "report": "§1",
        "evidence": "docs/R-MATRIX.md",
    },
    "S1": {
        "name": "骨架",
        "entry": "docs/R-MATRIX.md 18/18",
        "scope": ["monorepo core/desktop/web/server、6 端口、ULID/金额/时间基础类型、错误码、日志、迁移框架", "cargo test + pnpm test 可复跑"],
        "gate": "cargo test --workspace && pnpm --dir web test",
        "exit": ["测试全绿", "6 端口可注入 mock", "CI 可复现命令"],
        "report": "§2",
        "evidence": "deliverables/evidence/s1-gate.txt",
    },
    "S2": {
        "name": "数据",
        "entry": "cargo test --workspace && pnpm --dir web test",
        "scope": ["22 表 DDL、公共列、条件唯一 WHERE deleted_at IS NULL", "只追加触发器（E04/E18/E19/E22/change_log）", "change_log、SQLCipher、迁移 up→down→up"],
        "gate": "cargo test -p crm-core --test s2_migration && bash scripts/s2_evidence.sh",
        "exit": ["迁移可逆", "strings 无明文", "SQLCipher 证据", "条件唯一与只追加边界测试"],
        "report": "§3",
        "evidence": "deliverables/evidence/s2-gate.txt",
    },
    "S3": {
        "name": "同步",
        "entry": "cargo test -p crm-core --test s2_migration",
        "scope": ["双客户端脚本：设备注册 → A 推 → B 拉 → 不相交字段合并 → 同字段冲突 → 墓碑 → 字段裁剪", "change_id 幂等；since/seq 分页不重不漏", "认证边界：无 token 401、跨用户 403"],
        "gate": "bash scripts/s3_evidence.sh",
        "exit": ["门禁脚本断言全 PASS", "幂等、游标、冲突、墓碑、裁剪都有证据", "报告 §4 含命令与输出摘要"],
        "report": "§4",
        "evidence": "deliverables/evidence/s3-gate.txt",
    },
    "S4": {
        "name": "横切",
        "entry": "bash scripts/s3_evidence.sh",
        "scope": ["统一写入链 M7→M10→M11（同事务，审计失败回滚）", "RBAC/scope 与字段掩码服务端裁剪", "审计/阶段历史/change_log 只追加触发器", "登录/会话/设备 token 绑定 user"],
        "gate": "cargo test --workspace && bash scripts/s3_evidence.sh",
        "exit": ["无权限写入 denied + 审计", "只追加触发器测试通过", "viewer/rep 掩码证据", "报告 §5 完成"],
        "report": "§5",
        "evidence": "deliverables/evidence/s4-gate.txt",
    },
    "S5": {
        "name": "主数据",
        "entry": "cargo test --workspace",
        "scope": ["客户层级 ≤5 禁环、状态机 A/B（S0–S3/W/L）", "BR-01 去重、BR-02 合并、BR-05 自动转客户、BR-06 赢单", "阶段历史只追加"],
        "gate": "cargo test --workspace",
        "exit": ["每个守卫正反例全绿", "BR-01/02/05/06 有用例与证据", "报告 §6（A/B 部分）"],
        "report": "§6",
        "evidence": "deliverables/evidence/s5-gate.txt",
    },
    "S6": {
        "name": "合同跟进",
        "entry": "cargo test --workspace",
        "scope": ["合同状态机 C、任务状态机 D", "明细行合计差 >0.01 阻断", "BR-03/04/05 提醒、停滞、自动转客户"],
        "gate": "cargo test --workspace",
        "exit": ["合同金额校验通过", "任务迁移全例通过", "报告 §6（C/D 部分）"],
        "report": "§6",
        "evidence": "deliverables/evidence/s6-gate.txt",
    },
    "S7": {
        "name": "扩展治理",
        "entry": "cargo test --workspace",
        "scope": ["12 类型自定义字段与 BR-16 过滤上限", "视图/搜索/附件 blob/导入导出/批量", "导出 UTF-8 BOM + 服务层掩码（BR-13）"],
        "gate": "cargo test --workspace && python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .",
        "exit": ["12 类型可用", "导入预检不写库", "导出掩码与 BOM 有证据", "报告 §7 完成"],
        "report": "§7",
        "evidence": "deliverables/evidence/s7-gate.txt",
    },
    "S8": {
        "name": "分析验收",
        "entry": "cargo test --workspace",
        "scope": ["12 指标 + 10 图表；M-11 按 E19 实现", "双端同步端到端、加密、P95、备份恢复演练", "报告 §8–§11 与验收矩阵收口"],
        "gate": "python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo . && bash scripts/perf.sh",
        "exit": ["R-001…R-018 全 PASS 或标未测+原因", "verify.py 硬错误 0", "P95 达标或写差距", "报告 11 节完整"],
        "report": "§8–§11",
        "evidence": "deliverables/evidence/s8-gate.txt",
    },
}


def sh(cmd, cwd=None):
    try:
        return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, timeout=10).stdout.strip()
    except Exception:
        return ""


def tags_done(root: str) -> set:
    out = sh(["git", "tag"], root)
    done = set()
    for t in out.splitlines():
        t = t.strip()
        if t == "s0-s1":
            done.update({"S0", "S1"})
        elif t.startswith("s") and t[1:].isdigit():
            done.add(f"S{int(t[1:])}")
    return done


def status_stage(root: str) -> str | None:
    p = Path(root) / "docs" / "STATUS.md"
    if not p.exists():
        return None
    text = p.read_text(encoding="utf-8", errors="replace")
    for line in text.splitlines():
        line = line.strip()
        if "当前阶段" in line:
            continue
        for stage in STAGES:
            if stage in line and ("进行中" in line or "出口" in line or "暂停" in line):
                return stage
    return None


def render(stage: str, plain: bool) -> str:
    d = STAGES[stage]
    entry = d["entry"] if d["entry"] != "（无）" else "无（首个阶段）"
    gate = d["gate"].split(" && ")[0]
    start = f"""用 AGENTS.md 工作。当前阶段 {stage}（{d["name"]}）。

入口：先复跑上一阶段门禁 `{gate}`，绿了再开工；红就先修并写进 docs/STATUS.md。

本会话只做：
1) {d["scope"][0]}
2) {d["scope"][1]}
{f'3) {d["scope"][2]}' if len(d["scope"]) > 2 else ''}

不做：S{int(stage[1:]) + 1} 及以后的内容（悬挂项：报表 P95、Tauri 手测、导出 BOM 归各自阶段）。

出口：{('；'.join(d["exit"]))}；证据落 {d["evidence"]}；报告 {d["report"]} 完成。
交接：STATUS + 报告 + git tag {stage.lower()}，然后停。"""

    end = f"""收口 {stage}，不进 S{int(stage[1:]) + 1}：
1) 跑 `{d["gate"]}`，结果写进 docs/STATUS.md
2) 完成报告 {d["report"]}（命令 + 输出摘要 + 证据路径）
3) STATUS 留「下次第一条命令」
4) git add -A && git commit -m "{stage}: {d["name"]}门禁收口" && git tag {stage.lower()}
5) 证据落 {d["evidence"]}，然后停，不写下一阶段代码。"""

    if plain:
        return f"### {stage}（{d['name']}）开始\n\n{start}\n\n### {stage}（{d['name']}）结束\n\n{end}\n"
    return f"### {stage}（{d['name']}）开始\n\n```text\n{start}\n```\n\n### {stage}（{d['name']}）结束\n\n```text\n{end}\n```\n"


def main(argv):
    ap = argparse.ArgumentParser(add_help=True)
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--next", action="store_true")
    ap.add_argument("--all", action="store_true")
    ap.add_argument("--from", dest="from_stage")
    ap.add_argument("--stage")
    ap.add_argument("--plain", action="store_true")
    ap.add_argument("--root", default=".")
    ap.add_argument("--version", action="version", version=f"stage_prompt {VERSION}")
    args = ap.parse_args(argv[1:])

    done = tags_done(args.root)
    if args.list:
        cur = status_stage(args.root)
        print(f"stage_prompt v{VERSION}")
        print(f"git 已收口：{sorted(done) or '无'}；STATUS 当前：{cur or '未知'}")
        for s in STAGES:
            print(f"  {s} {STAGES[s]['name']:4s} {'✔ 已收口' if s in done else '… 未收口'}  {STAGES[s]['report']}")
        return 0

    if args.stage:
        st = args.stage.upper()
        if st not in STAGES:
            print(f"未知阶段 {st}；可选 {list(STAGES)}", file=sys.stderr)
            return 2
        print(render(st, args.plain))
        return 0

    if args.next:
        for s in STAGES:
            if s not in done:
                print(render(s, args.plain))
                return 0
        print("全部阶段已收口（S0–S8 都有 tag）。")
        return 0

    if args.all:
        for s in STAGES:
            print(render(s, args.plain))
        return 0

    if args.from_stage:
        f = args.from_stage.upper()
        if f not in STAGES:
            print(f"未知阶段 {f}；可选 {list(STAGES)}", file=sys.stderr)
            return 2
        order = list(STAGES)
        for s in order[order.index(f):]:
            print(render(s, args.plain))
        return 0

    ap.print_help()
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
