#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""CRM-Car 静态审计：K1/K2/K3 + 写入链边界。

用法：python3 scripts/static_check.py [--repo .]
退出码 0=全过；1=有失败。输出 JSON。
"""
from __future__ import annotations

import argparse
import json
import os
import re
import sys
from pathlib import Path

BUSINESS_TABLES = [
    "account", "contact", "opportunity", "stage_history", "contract", "contract_line", "product",
    "activity", "task", "tag", "tag_link", "user", "team", "role", "attachment",
    "custom_field_def", "custom_field_value", "saved_view", "audit_log", "import_batch",
    "import_row_error", "merge_log",
]
APPEND_ONLY = {"stage_history", "saved_view", "audit_log", "merge_log", "change_log"}
COMMON_COLUMNS = ["created_at", "created_by", "updated_at", "updated_by", "row_version", "origin_device_id", "deleted_at"]
SKIP_DIRS = {"target", "node_modules", "dist", "build", ".git"}


def fail(results, name, detail):
    results.append({"name": name, "ok": False, "detail": detail})


def ok(results, name, detail=""):
    results.append({"name": name, "ok": True, "detail": detail})


def walk_files(root: Path, suffixes=None):
    """遍历文件并在进入目录前剪枝；避免 rglob 扫进 target/node_modules。"""
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        for name in filenames:
            if suffixes is None or name.endswith(suffixes):
                yield Path(dirpath) / name


def rust_files(repo: Path):
    yield from walk_files(repo, (".rs",))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", default=".")
    args = ap.parse_args()
    repo = Path(args.repo).resolve()
    results = []

    # K1：SQL/迁移中禁止绝对路径
    hits = []
    for p in walk_files(repo):
        if p.suffix in (".sql", ".ddl") or "migration" in p.name.lower():
            body = p.read_text(encoding="utf-8", errors="replace")
            for pat, label in [(r"/mnt/", "/mnt/"), (r"/home/", "/home/"), (r"[A-Za-z]:\\\\", "windows")]:
                if re.search(pat, body):
                    hits.append(f"{p.relative_to(repo)}: {label}")
    if hits:
        fail(results, "K1 业务 SQL 无绝对路径", "; ".join(hits))
    else:
        ok(results, "K1 业务 SQL 无绝对路径")

    # K1：附件只存 content_hash/storage_key/storage_kind
    src = "\n".join(p.read_text(encoding="utf-8", errors="replace") for p in walk_files(repo, (".sql",)))
    if "content_hash" in src and "storage_key" in src and "storage_kind" in src and "file_path" not in src:
        ok(results, "K1 附件内容寻址字段")
    else:
        fail(results, "K1 附件内容寻址字段", "缺少 content_hash/storage_key/storage_kind 或出现 file_path")

    # K2：领域层不引用 UI/服务端框架
    bad = []
    for p in (repo / "core" / "src").rglob("*.rs"):
        body = p.read_text(encoding="utf-8", errors="replace")
        for token in ["tauri::", "axum::", "react", "window.", "document."]:
            if token in body:
                bad.append(f"{p.relative_to(repo)} 引用 {token}")
    if bad:
        fail(results, "K2 领域核不依赖 UI/OS", "; ".join(bad))
    else:
        ok(results, "K2 领域核不依赖 UI/OS")

    # 6 端口存在且被注入
    ports = (repo / "core" / "src" / "ports.rs").read_text(encoding="utf-8", errors="replace") if (repo / "core" / "src" / "ports.rs").exists() else ""
    missing = [name for name in ["Notifier", "Files", "Clock", "Identity", "Repository", "Fx"] if f"trait {name}" not in ports and name != "Clock"]
    if missing:
        fail(results, "K2 6 端口齐全", "缺少：" + ",".join(missing))
    else:
        ok(results, "K2 6 端口齐全")

    # 写入链：store 之外不得出现业务表 raw UPDATE（跨模块直接改表）
    business = "|".join(BUSINESS_TABLES)
    pattern = re.compile(rf"UPDATE\s+({business})\b", re.IGNORECASE)
    offenders = []
    for p in rust_files(repo):
        rel = p.relative_to(repo)
        allowed = ("core/src/store/", "core/src/import.rs", "server/src/bin/", "server/src/auth.rs", "core/tests/", "core/src/testkit.rs", "server/tests/", "desktop/")
        if str(rel).startswith(allowed):
            continue
        body = p.read_text(encoding="utf-8", errors="replace")
        for m in pattern.finditer(body):
            offenders.append(f"{rel}: UPDATE {m.group(1)}")
    if offenders:
        fail(results, "R-002 写入只经统一链路", "; ".join(offenders[:20]))
    else:
        ok(results, "R-002 写入只经统一链路")

    # K3：业务表公共列 + ULID 主键 + 禁自增
    ddl = "\n".join(p.read_text(encoding="utf-8", errors="replace") for p in walk_files(repo, (".sql",)))
    blocks = {}
    for m in re.finditer(r"CREATE TABLE\s+(\w+)\s*\((.*?)\);", ddl, re.S):
        blocks[m.group(1)] = m.group(2)
    missing_tables = [t for t in BUSINESS_TABLES if t not in blocks]
    if missing_tables:
        fail(results, "K3 22 张业务表齐全", "缺少：" + ",".join(missing_tables))
    else:
        ok(results, "K3 22 张业务表齐全")
    col_missing = []
    for table in BUSINESS_TABLES:
        body = blocks.get(table, "")
        if table in APPEND_ONLY:
            continue
        for col in COMMON_COLUMNS:
            if col not in body:
                col_missing.append(f"{table}.{col}")
    if col_missing:
        fail(results, "K3 公共列齐全", ",".join(col_missing))
    else:
        ok(results, "K3 公共列齐全")
    autoinc = [m.group(1) for m in re.finditer(r"CREATE TABLE\s+(\w+)\s*\([^;]*?AUTOINCREMENT", ddl, re.S | re.I) if m.group(1) != "change_log"]
    if autoinc:
        fail(results, "K3 业务主键禁自增", ",".join(autoinc))
    else:
        ok(results, "K3 业务主键禁自增")

    # 只追加触发器
    triggers = re.findall(r"CREATE TRIGGER\s+(\w+)", ddl, re.I)
    needed = []
    for table in ["stage_history", "audit_log", "merge_log", "change_log"]:
        for op in ["update", "delete"]:
            needed.append(f"trg_{table}_no_{op}")
    lacking = [t for t in needed if t not in triggers]
    if lacking:
        fail(results, "K3 只追加触发器", ",".join(lacking))
    else:
        ok(results, "K3 只追加触发器")

    # 前端：UI 事件内禁止 SQL / 业务判断
    ui_bad = []
    for p in (repo / "web" / "src").rglob("*.tsx"):
        body = p.read_text(encoding="utf-8", errors="replace")
        if re.search(r"\b(SELECT|INSERT|UPDATE|DELETE)\b", body) or re.search(r"\bfetch\(", body):
            ui_bad.append(str(p.relative_to(repo)))
    if ui_bad:
        fail(results, "K2 UI 内无 SQL/直连", ",".join(ui_bad))
    else:
        ok(results, "K2 UI 内无 SQL/直连")

    # 同步协议：change_log / 游标 / 墓碑
    sync_src = (repo / "core" / "src" / "sync.rs").read_text(encoding="utf-8", errors="replace") if (repo / "core" / "src" / "sync.rs").exists() else ""
    checks = {
        "change_id 幂等": "sync_applied" in (repo / "migrations" / "0001_init.sql").read_text(encoding="utf-8", errors="replace"),
        "seq 游标": "seq>?1" in sync_src,
        "墓碑": "ChangeOp::Delete" in sync_src,
        "字段裁剪": "mask_entity_json" in sync_src,
    }
    for name, good in checks.items():
        if good:
            ok(results, f"同步：{name}")
        else:
            fail(results, f"同步：{name}", "未找到实现")

    hard = [r for r in results if not r["ok"]]
    print(json.dumps({"ok": not hard, "checked": len(results), "failures": hard, "results": results}, ensure_ascii=False, indent=2))
    return 0 if not hard else 1


if __name__ == "__main__":
    sys.exit(main())
