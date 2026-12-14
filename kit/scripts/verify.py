#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""CRM-Car 交付自检：报告契约 + 验收矩阵 + 仓库静态审计。

用途：DSH 执行 P* 之后，用本脚本自检《施工与验收报告》是否满足交付契约，
并（可选）扫描仓库里的关键机制是否真的出现。

它检查的是「交付物是否完整可复核」，不是「CRM 是否好用」：
- 报告契约：11 章节、20 项必含事实、3 类禁含、篇幅 12000–45000 字符；
- 验收矩阵：R-001…R-018 每条都要有验收行，结果不得为 FAIL；
- 仓库静态：K1/K3 与同步/加密/指标关键标识是否落地（启发式，缺项列警告）。

用法
  python3 verify.py --report /path/施工与验收报告.md
  python3 verify.py --report ... --repo /path/{workspace} --strict
  python3 verify.py --selftest          # 用内置样例自证脚本可用
退出码  0=全过（允许警告）  1=有硬错误  2=用法错误
"""
from __future__ import annotations

import argparse
import json
import os
import re
import sys
import tempfile
from pathlib import Path

SECTIONS = [
    "需求登记与范围",
    "技术选型与工程结构",
    "数据模型与迁移",
    "同步与冲突",
    "权限、写入链与审计",
    "状态机与业务规则",
    "导入导出与批量",
    "本地存储与加密",
    "分析与指标",
    "验收证据",
    "风险边界与回滚",
]

INCLUDES = [
    ("统一写入链 M7→M10→M11", r"M7[^\n]{0,90}M10|统一写入链", 2),
    ("审计日志只追加", r"audit_log", 2),
    ("公共列与乐观锁", r"row_version", 2),
    ("变更日志只追加", r"change_log", 2),
    ("客户端 ULID 主键", r"ULID", 2),
    ("增量同步游标", r"增量同步|since|游标", 2),
    ("墓碑删除", r"墓碑|op=delete", 2),
    ("冲突裁决 BR-07", r"冲突|BR-07", 3),
    ("Linux 钥匙串托管", r"libsecret|Secret Service|keyring", 2),
    ("Web 主密钥派生", r"WebCrypto|Argon2id|主密钥", 2),
    ("库与附件静态加密", r"AES-256|SQLCipher|DPAPI", 4),
    ("客户去重 norm_name", r"norm_name|BR-01", 3),
    ("商机阶段状态机", r"S0|S1|S2|S3", 6),
    ("字段级掩码", r"掩码", 3),
    ("数据范围 team_tree", r"team_tree", 2),
    ("指标字典 M-01…M-12", r"M-0[1-9]|M-1[0-2]", 6),
    ("导入批次与预检", r"BR-08|预检|5000", 3),
    ("导出裁剪与 BOM", r"BR-13|UTF-8 BOM", 2),
    ("附件内容哈希寻址", r"content_hash|storage_key", 2),
    ("性能目标 P95", r"P95", 2),
]

EXCLUDES = [
    ("禁未完成占位符", r"(?m)^\s*(?:[-*+]\s+)?(?:TODO|TBD|待补充|待定|占位符|XXX)\b"),
    ("禁无据断言", r"据我所知|大概应该|应该可以|肯定可以|理论上都"),
    ("禁空泛承诺", r"保证(?:能|可以|不)"),
]

CHARS_MIN, CHARS_MAX = 12000, 45000
SECTIONS_MIN = 10
REQ_IDS = [f"R-{i:03d}" for i in range(1, 19)]
PASS_WORDS = ("PASS", "pass", "通过", "已通过")
UNMEASURED = ("未测", "未验证", "未覆盖")
REPO_TOKENS = [
    "ULID", "change_log", "row_version", "deleted_at", "audit_log",
    "content_hash", "storage_key", "team_tree", "last_sync_at",
    "libsecret", "Argon2id", "AES-256", "SQLCipher", "storage_kind",
]
SKIP_DIRS = {".git", "node_modules", "target", "dist", "build", ".venv", "vendor", "coverage"}
ABS_PATH_PATTERNS = [
    (r"/mnt/", "绝对路径 /mnt/"),
    (r"/home/", "绝对路径 /home/"),
    (r"[A-Za-z]:\\\\", "Windows 绝对路径"),
]


def add(results, name, ok, detail, hard=True):
    results.append({"name": name, "ok": bool(ok), "detail": detail, "hard": bool(hard)})


def read_text(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="replace")


def count(pattern: str, text: str) -> int:
    return len(re.findall(pattern, text, flags=re.MULTILINE))


def check_report(report: Path, results) -> None:
    text = read_text(report)
    n = len(text)
    add(results, "报告篇幅", CHARS_MIN <= n <= CHARS_MAX, f"{n} 字符，要求 {CHARS_MIN}–{CHARS_MAX}")

    headings = len(re.findall(r"(?m)^#{1,6}\s+\S", text))
    add(results, "章节数", headings >= SECTIONS_MIN, f"{headings} 个标题，要求 ≥{SECTIONS_MIN}")

    for name in SECTIONS:
        hit = re.search(rf"(?m)^\s*(?:#{{1,6}}\s*)?(?:\*\*)?{re.escape(name)}", text)
        add(results, f"章节：{name}", bool(hit), "存在" if hit else "缺失")

    for name, pat, need in INCLUDES:
        c = count(pat, text)
        add(results, f"必含：{name}", c >= need, f"命中 {c} 次，要求 ≥{need}")

    for name, pat in EXCLUDES:
        c = count(pat, text)
        add(results, f"禁含：{name}", c == 0, f"命中 {c} 次，要求 0")

    rows = {}
    for line in text.splitlines():
        if not line.strip().startswith("|"):
            continue
        for rid in REQ_IDS:
            if rid in line:
                rows.setdefault(rid, []).append(line)
    missing = [rid for rid in REQ_IDS if rid not in rows]
    add(results, "验收矩阵覆盖 R-001…R-018", not missing, "缺：" + ",".join(missing) if missing else "18/18")

    bad = []
    for rid, lines in rows.items():
        joined = " ".join(lines)
        if any(w in joined for w in ("FAIL", "失败", "❌")):
            bad.append(rid)
        elif not any(w in joined for w in PASS_WORDS + UNMEASURED):
            bad.append(rid)
    add(results, "验收矩阵结果列", not bad, "结果缺失/失败：" + ",".join(sorted(bad)) if bad else "全部 PASS 或已标未测")


def scan_repo(repo: Path, results) -> None:
    files = []
    for dirpath, dirnames, filenames in os.walk(repo):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        for name in filenames:
            p = Path(dirpath) / name
            try:
                if p.stat().st_size < 2 * 1024 * 1024:
                    files.append(p)
            except OSError:
                continue
    blob = []
    for p in files:
        try:
            blob.append(read_text(p))
        except OSError:
            continue
    text = "\n".join(blob)
    for tok in REPO_TOKENS:
        c = text.count(tok)
        add(results, f"仓库标识：{tok}", c > 0, f"出现 {c} 次", hard=False)

    dirs = {p.name for p in repo.iterdir() if p.is_dir()}
    for d in ("core", "desktop", "web", "server"):
        add(results, f"monorepo 目录：{d}", d in dirs, "存在" if d in dirs else "缺失", hard=False)

    sql_files = [p for p in files if p.suffix.lower() in (".sql", ".ddl") or "migration" in p.name.lower()]
    hits = []
    for p in sql_files:
        body = read_text(p)
        for pat, label in ABS_PATH_PATTERNS:
            if re.search(pat, body):
                hits.append(f"{p.name}: {label}")
    add(results, "K1 业务 SQL 无绝对路径", not hits, "; ".join(hits) if hits else f"扫描 {len(sql_files)} 个 SQL/迁移文件")

    tests = [p for p in files if re.search(r"(^test_|_test\.|\.spec\.|\.test\.)", p.name)]
    # 文件名启发式会漏掉 Rust 集成测试（如 core/tests/r0xx_*.rs、s8_*.rs）。
    # 同时按测试函数/用例标记计数，任一达到阈值即通过，避免误报。
    code_suffixes = {".rs", ".ts", ".tsx", ".js", ".jsx", ".py"}
    test_marks = re.compile(r"#\[(?:tokio::)?test\]|\b(?:it|test)\(")
    test_cases = 0
    for p in files:
        if p.suffix.lower() in code_suffixes:
            test_cases += len(test_marks.findall(read_text(p)))
    add(
        results,
        "存在可执行测试",
        len(tests) >= 8 or test_cases >= 8,
        f"测试文件 {len(tests)} 个、测试函数/用例 {test_cases} 处（任一 ≥8 即可）",
        hard=False,
    )


def run(report: Path | None, repo: Path | None, strict: bool) -> int:
    results = []
    if report is None:
        print(json.dumps({"ok": False, "error": "需要 --report"}, ensure_ascii=False, indent=2))
        return 2
    if not report.exists():
        print(json.dumps({"ok": False, "error": f"报告不存在：{report}"}, ensure_ascii=False, indent=2))
        return 2
    check_report(report, results)
    if repo is not None:
        if repo.exists():
            scan_repo(repo, results)
        else:
            add(results, "仓库路径", False, f"不存在：{repo}")

    hard_fail = [r for r in results if not r["ok"] and r["hard"]]
    soft_fail = [r for r in results if not r["ok"] and not r["hard"]]
    ok = not hard_fail and (not strict or not soft_fail)
    out = {
        "ok": ok,
        "report": str(report),
        "repo": str(repo) if repo else None,
        "checked": len(results),
        "hard_failures": [r["name"] for r in hard_fail],
        "warnings": [r["name"] for r in soft_fail],
        "results": results,
    }
    print(json.dumps(out, ensure_ascii=False, indent=2))
    return 0 if ok else 1


def selftest() -> int:
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        good = root / "good.md"
        parts = ["# 施工与验收报告", ""]
        for name in SECTIONS:
            parts += [f"## {name}", "", "正文。" * 900, ""]
        for _, pat, need in INCLUDES:
            sample = {
                "audit_log": "audit_log ", "row_version": "row_version ", "change_log": "change_log ",
                "ULID": "ULID ", "P95": "P95 ", "team_tree": "team_tree ", "掩码": "掩码 ",
            }.get(pat, "")
            parts.append((sample or "统一写入链 增量同步 墓碑 冲突 libsecret WebCrypto AES-256 SQLCipher norm_name BR-01 S0 S1 S2 S3 M-01 M-05 BR-08 预检 5000 BR-13 UTF-8 BOM content_hash storage_key ") * need)
        for rid in REQ_IDS:
            parts.append(f"| {rid} | 用例 | PASS | 证据 |")
        parts += ["| R-001 | 用例 | PASS | 证据 |", ""]
        good.write_text("\n".join(parts), encoding="utf-8")
        res = run(good, None, False)
        if res != 0:
            print("selftest FAILED: good fixture rejected")
            return 1
        bad = root / "bad.md"
        bad.write_text("# 报告\n\nTODO 写这里\n", encoding="utf-8")
        res2 = run(bad, None, False)
        if res2 != 1:
            print("selftest FAILED: bad fixture accepted")
            return 1
    print(json.dumps({"ok": True, "selftest": "good accepted / bad rejected"}, ensure_ascii=False))
    return 0


def main(argv) -> int:
    ap = argparse.ArgumentParser(add_help=True)
    ap.add_argument("--report")
    ap.add_argument("--repo")
    ap.add_argument("--strict", action="store_true")
    ap.add_argument("--selftest", action="store_true")
    args = ap.parse_args(argv[1:])
    if args.selftest:
        return selftest()
    return run(Path(args.report) if args.report else None, Path(args.repo) if args.repo else None, args.strict)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
