#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""R4 发行文档一致性校验（只读，可复用与 R5/R6）。

校验项：
1. 版本：根 Cargo.toml、desktop/windows/android 的 Cargo.toml 与 tauri.conf.json、
   web/package.json 八处版本一致且等于 --expected-version（默认 0.2.0）；
2. 文档引用的仓库路径/脚本/文件名存在（扫描 docs/release/*.md、CHANGELOG.md、
   README.md、README.zh-CN.md 中的路径样式引用）；被 git 忽略的构建产物根
   （dist/、web/dist/、web/node_modules/、target/、desktop/src-tauri/target/）
   不存在时跳过对应引用并计入 skipped，存在时仍校验具体路径；
3. 文档 Markdown 互链可解析（相对链接目标存在，忽略 http(s)/mailto/锚点/绝对路径）；
4. 文档中的 CRM_* 环境变量名在代码中出现（server/src、desktop/src-tauri/src、
   core/src、web/src、scripts 的 .rs/.ts/.tsx/.sh/.py 源码）；
5. 文档代码块/行内代码中的 crm-dr 子命令与 flag 对照 server/src/bin/crm-dr.rs 做轻量比对
   （子命令存在、flag 被解析、verify/restore 不接受位置参数归档）；
6. 文档无占位符（TODO/待补充/XXX/TBD）、无「保证能/保证不」、无绝对路径 /mnt/persistent。

用法：
  python3 scripts/release/check-release-docs.py [--root DIR] [--expected-version 0.2.0]
退出码：0=全部通过；1=存在失败项；2=参数/根目录错误。只读，不修改任何文件。
"""
from __future__ import annotations

import argparse
import json
import re
import tomllib
from pathlib import Path

SCAN_GLOBS = ["docs/release/*.md"]
SCAN_FILES = ["CHANGELOG.md", "README.md", "README.zh-CN.md"]

ROOT_FILE_NAMES = (
    "CHANGELOG.md",
    "LICENSE",
    "Cargo.toml",
    "Cargo.lock",
    "README.md",
    "README.zh-CN.md",
    "AGENTS.md",
    ".gitignore",
)
REPO_PREFIXES = (
    "docs",
    "scripts",
    "server",
    "desktop",
    "windows",
    "android",
    "core",
    "migrations",
    "release",
    "dist",
    "web",
    "deliverables",
    "s9",
    "kit",
    "requirements",
    "specs",
)
PATH_RE = re.compile(
    r"(?<![\w./-])(?:\./)?("
    r"(?:" + "|".join(REPO_PREFIXES) + r")/[A-Za-z0-9_./\-\u4e00-\u9fff]+"
    r"|(?:" + "|".join(re.escape(name) for name in ROOT_FILE_NAMES) + r")"
    r")"
)
CSS_OR_FRAGMENT_RE = re.compile(r"[*{}<>…]")
LINK_RE = re.compile(r"!?\[[^\]]*\]\(([^)\s]+)(?:\s+[^)]*)?\)")
ENV_RE = re.compile(r"CRM_[A-Z0-9_]+")
PLACEHOLDER_RE = re.compile(r"TO[D]O|待[补]充|X[X]X|TB[D]")
PROMISE_RE = re.compile(r"保证[能]|保证[不]")
ABSOLUTE_PATH = "/mnt/persistent"
VERSION_SOURCES = (
    ("Cargo.toml", "toml", ("workspace", "package", "version")),
    ("desktop/src-tauri/Cargo.toml", "toml", ("package", "version")),
    ("desktop/src-tauri/tauri.conf.json", "json", ("version",)),
    ("windows/src-tauri/Cargo.toml", "toml", ("package", "version")),
    ("windows/src-tauri/tauri.conf.json", "json", ("version",)),
    ("android/src-tauri/Cargo.toml", "toml", ("package", "version")),
    ("android/src-tauri/tauri.conf.json", "json", ("version",)),
    ("web/package.json", "json", ("version",)),
)
IGNORED_BUILD_ROOTS = (
    "dist/",
    "web/dist/",
    "web/node_modules/",
    "target/",
    "desktop/src-tauri/target/",
    "windows/src-tauri/target/",
    "android/src-tauri/target/",
    "android/src-tauri/gen/android/app/build/",
    "android/src-tauri/gen/android/.gradle/",
)
DR_SOURCE = "server/src/bin/crm-dr.rs"
CMD_TOKEN_RE = re.compile(r"<[^>]*>|\"[^\"]*\"|'[^']*'|\S+")
DR_SUBCOMMAND_RE = re.compile(r"^[a-z][a-z0-9-]*$")


def read_versions(root: Path, failures: list[str]) -> list[tuple[str, str]]:
    out: list[tuple[str, str]] = []
    for rel, kind, keys in VERSION_SOURCES:
        path = root / rel
        if not path.is_file():
            failures.append(f"[version] {rel}: 文件不存在")
            continue
        try:
            raw = path.read_bytes()
            data = tomllib.loads(raw.decode("utf-8")) if kind == "toml" else json.loads(
                raw.decode("utf-8")
            )
            value = data
            for key in keys:
                value = value[key]
            if not isinstance(value, str) or not value.strip():
                raise ValueError("version 为空或不是字符串")
            out.append((rel, value.strip()))
        except Exception as exc:  # noqa: BLE001 - any parse problem is a failure
            failures.append(f"[version] {rel}: 无法解析版本（{type(exc).__name__}: {exc}）")
    return out


def collect_code_env(root: Path) -> set[str]:
    envs: set[str] = set()
    roots = [
        root / "server" / "src",
        root / "desktop" / "src-tauri" / "src",
        root / "windows" / "src-tauri" / "src",
        root / "android" / "src-tauri" / "src",
        root / "core" / "src",
        root / "web" / "src",
        root / "scripts",
    ]
    exts = {".rs", ".ts", ".tsx", ".sh", ".py"}
    for base in roots:
        if not base.is_dir():
            continue
        for path in base.rglob("*"):
            if not path.is_file() or path.suffix not in exts:
                continue
            if "node_modules" in path.parts or "target" in path.parts:
                continue
            try:
                text = path.read_text(encoding="utf-8", errors="replace")
            except OSError:
                continue
            for match in ENV_RE.findall(text):
                envs.add(match)
    return envs


def ignored_build_root(token: str) -> str | None:
    for build_root in IGNORED_BUILD_ROOTS:
        base = build_root.rstrip("/")
        if token == base or token.startswith(build_root):
            return build_root
    return None


def collect_dr_cli(root: Path):
    """从 crm-dr.rs 提取子命令、flag 值与布尔 flag（轻量静态对照）。"""
    path = root / DR_SOURCE
    if not path.is_file():
        return None
    text = path.read_text(encoding="utf-8", errors="replace")
    flags = set(re.findall(r'"(--[a-z0-9-]+)"', text))
    value_flags = set(re.findall(r'arg_value\(args,\s*"(--[a-z0-9-]+)"\)', text))
    subcommands = set(re.findall(r'Some\("([a-z][a-z0-9-]*)"\)\s*=>', text))
    return flags, value_flags, subcommands


def dr_command_lines(line: str, in_fence: bool) -> list[str]:
    out: list[str] = []
    if in_fence:
        stripped = line.split("#", 1)[0].strip()
        match = re.search(r"(?:^|\s)(?:sudo\s+)?crm-dr(?=\s|$)", stripped)
        if match:
            out.append(stripped[match.start():].strip())
    else:
        for span in re.findall(r"`([^`]+)`", line):
            candidate = span.strip()
            if candidate.startswith("crm-dr ") or candidate.startswith("sudo crm-dr "):
                out.append(candidate)
    return out


def check_crm_dr_command(
    command: str, rel: str, lineno: int, cli, failures: list[str], stats: dict
):
    flags, value_flags, subcommands = cli
    tokens = CMD_TOKEN_RE.findall(command)
    if tokens and tokens[0] == "sudo":
        tokens = tokens[1:]
    if not tokens or tokens[0] != "crm-dr" or len(tokens) < 2:
        return
    sub = tokens[1]
    if sub.startswith("--") or not DR_SUBCOMMAND_RE.match(sub):
        return
    stats["cli_commands"] += 1
    if sub not in subcommands:
        failures.append(f"[crm-dr-subcommand] {rel}:{lineno}: {sub}（{DR_SOURCE} 未解析）")
        return
    idx = 2
    while idx < len(tokens):
        tok = tokens[idx]
        if tok in (";", "&&", "||", "|", ">", "2>&1"):
            break
        if tok.startswith("--"):
            stats["cli_flags"] += 1
            if "=" in tok:
                name = tok.partition("=")[0]
                if name not in flags:
                    failures.append(f"[crm-dr-flag] {rel}:{lineno}: {name}（{DR_SOURCE} 未解析）")
                idx += 1
                continue
            if tok not in flags:
                failures.append(f"[crm-dr-flag] {rel}:{lineno}: {tok}（{DR_SOURCE} 未解析）")
                idx += 1
                continue
            if tok in value_flags:
                if idx + 1 >= len(tokens) or tokens[idx + 1].startswith("--"):
                    failures.append(f"[crm-dr-value] {rel}:{lineno}: {tok} 缺少取值")
                    idx += 1
                else:
                    idx += 2
                continue
            if (
                tok == "--bandwidth"
                and idx + 1 < len(tokens)
                and not tokens[idx + 1].startswith("--")
            ):
                idx += 2
                continue
            idx += 1
            continue
        if tok.startswith("-"):
            stats["cli_flags"] += 1
            failures.append(f"[crm-dr-flag] {rel}:{lineno}: {tok}（{DR_SOURCE} 未解析）")
            idx += 1
            continue
        failures.append(
            f"[crm-dr-positional] {rel}:{lineno}: {tok}（crm-dr 实现忽略位置参数；"
            f"verify/restore 归档必须用 --archive <路径>）"
        )
        idx += 1


def scan_files(root: Path) -> list[Path]:
    files: list[Path] = []
    for pattern in SCAN_GLOBS:
        files.extend(sorted(root.glob(pattern)))
    for rel in SCAN_FILES:
        path = root / rel
        if path.is_file():
            files.append(path)
    return files


def main() -> int:
    parser = argparse.ArgumentParser(description="R4 发行文档一致性校验")
    parser.add_argument("--root", default=None, help="仓库根（默认脚本所在仓库）")
    parser.add_argument(
        "--expected-version", default="0.2.0", help="期望统一版本（默认 0.2.0）"
    )
    args = parser.parse_args()

    root = (
        Path(args.root).resolve()
        if args.root
        else Path(__file__).resolve().parent.parent.parent
    )
    if not root.is_dir():
        print(f"ERROR: 根目录不存在：{root}")
        return 2

    failures: list[str] = []
    expected = args.expected_version.strip()

    versions = read_versions(root, failures)
    for rel, value in versions:
        if value != expected:
            failures.append(f"[version] {rel}: {value} != 期望 {expected}")
    if versions and len({value for _, value in versions}) > 1:
        failures.append("[version] 版本不一致: " + ", ".join(f"{r}={v}" for r, v in versions))

    files = scan_files(root)
    if not files:
        failures.append("[scan] 未找到任何待校验文档")

    code_envs = collect_code_env(root)
    dr_cli = collect_dr_cli(root)
    doc_envs: dict[str, tuple[str, int]] = {}
    path_refs = 0
    skipped_build_refs = 0
    links = 0
    cli_stats = {"cli_commands": 0, "cli_flags": 0}

    for path in files:
        rel = path.relative_to(root).as_posix()
        try:
            lines = path.read_text(encoding="utf-8").splitlines()
        except OSError as exc:
            failures.append(f"[read] {rel}: {exc}")
            continue
        in_fence = False
        for lineno, line in enumerate(lines, start=1):
            if line.strip().startswith("```"):
                in_fence = not in_fence
                continue
            if ABSOLUTE_PATH in line:
                failures.append(f"[absolute-path] {rel}:{lineno}: {ABSOLUTE_PATH}")
            if PLACEHOLDER_RE.search(line):
                failures.append(f"[placeholder] {rel}:{lineno}: {line.strip()[:120]}")
            if PROMISE_RE.search(line):
                failures.append(f"[promise] {rel}:{lineno}: {line.strip()[:120]}")

            for match in LINK_RE.finditer(line):
                target = match.group(1).strip().strip("<>")
                if (
                    not target
                    or target.startswith(("#", "http://", "https://", "mailto:", "data:"))
                    or target.startswith("/")
                ):
                    continue
                target_path = target.split("#", 1)[0]
                if not target_path:
                    continue
                links += 1
                resolved = (path.parent / target_path).resolve()
                if not resolved.exists():
                    failures.append(
                        f"[broken-link] {rel}:{lineno}: {target}（解析为 {resolved} 不存在）"
                    )

            for match in PATH_RE.finditer(line):
                token = match.group(1).rstrip(".,;:")
                if not token or CSS_OR_FRAGMENT_RE.search(token):
                    continue
                # 跳过以 . 或 .. 结尾的目录相对记法，以及明显是代码/占位符的片段
                if token.endswith("/") and token.count("/") == 0:
                    continue
                build_root = ignored_build_root(token)
                if build_root is not None and not (root / build_root.rstrip("/")).is_dir():
                    skipped_build_refs += 1
                    continue
                path_refs += 1
                candidate = root / token
                if not candidate.exists():
                    failures.append(f"[missing-path] {rel}:{lineno}: {token}")

            for match in ENV_RE.finditer(line):
                token = match.group(0)
                if token.endswith("_"):
                    continue
                doc_envs.setdefault(token, (rel, lineno))
                if token not in code_envs:
                    failures.append(
                        f"[unknown-env] {rel}:{lineno}: {token}（源码中未出现）"
                    )
            if dr_cli is not None:
                for command in dr_command_lines(line, in_fence):
                    check_crm_dr_command(command, rel, lineno, dr_cli, failures, cli_stats)

    for rel in ("docs/release/RELEASE-NOTES.md", "CHANGELOG.md"):
        path = root / rel
        if path.is_file():
            text = path.read_text(encoding="utf-8", errors="replace")
            if expected not in text:
                failures.append(f"[version] {rel}: 未出现当前版本 {expected}")

    if failures:
        print("FAIL: release documentation consistency check")
        for item in failures:
            print(f"  - {item}")
        print(f"failures={len(failures)}")
        return 1

    print("PASS: release documentation consistency check")
    print(
        f"files={len(files)} versions={len(versions)} expected_version={expected} "
        f"path_refs={path_refs} links={links} doc_env_vars={len(doc_envs)} "
        f"code_env_vars={len(code_envs)} skipped_build_refs={skipped_build_refs} "
        f"crm_dr_commands={cli_stats['cli_commands']} crm_dr_flags={cli_stats['cli_flags']} "
        f"placeholders=0 promises=0 absolute_paths=0"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
