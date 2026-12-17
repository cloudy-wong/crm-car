#!/usr/bin/env bash
# 版本一致性断言：根 Cargo.toml、desktop/windows/android 的 Cargo.toml 与
# tauri.conf.json、web/package.json 八处版本必须一致。
# 用法：bash scripts/release/check-versions.sh [repo-root] [expected-version]
# 退出码：0=一致；1=不一致/缺失/无法解析。只读，不修改任何文件。
set -uo pipefail
ROOT="${1:-$(cd "$(dirname "$0")/../.." && pwd)}"
EXPECTED="${2:-}"
exec python3 - "$ROOT" "$EXPECTED" <<'PY'
import json
import pathlib
import sys
import tomllib

root = pathlib.Path(sys.argv[1]).resolve()
expected = sys.argv[2].strip()

sources = [
    ("Cargo.toml", "toml", ("workspace", "package", "version")),
    ("desktop/src-tauri/Cargo.toml", "toml", ("package", "version")),
    ("desktop/src-tauri/tauri.conf.json", "json", ("version",)),
    ("windows/src-tauri/Cargo.toml", "toml", ("package", "version")),
    ("windows/src-tauri/tauri.conf.json", "json", ("version",)),
    ("android/src-tauri/Cargo.toml", "toml", ("package", "version")),
    ("android/src-tauri/tauri.conf.json", "json", ("version",)),
    ("web/package.json", "json", ("version",)),
]

versions = {}
errors = []
for rel, kind, keys in sources:
    path = root / rel
    if not path.is_file():
        errors.append(f"{rel}: missing file")
        continue
    try:
        raw = path.read_bytes()
        data = tomllib.loads(raw.decode("utf-8")) if kind == "toml" else json.loads(raw.decode("utf-8"))
    except Exception as exc:  # noqa: BLE001 - report parse failure as assertion failure
        errors.append(f"{rel}: cannot parse ({type(exc).__name__}: {exc})")
        continue
    value = data
    try:
        for key in keys:
            value = value[key]
    except (KeyError, TypeError):
        errors.append(f"{rel}: missing version field {'/'.join(keys)}")
        continue
    if not isinstance(value, str) or not value.strip():
        errors.append(f"{rel}: version is empty or not a string")
        continue
    versions[rel] = value.strip()
    print(f"{rel}: {versions[rel]}")

if errors:
    print("FAIL: version assertion could not read all version sources")
    for err in errors:
        print(f"  - {err}")
    sys.exit(1)

distinct = sorted(set(versions.values()))
if len(distinct) != 1:
    print("FAIL: version mismatch across the version sources")
    majority = max(distinct, key=lambda v: list(versions.values()).count(v))
    for rel, value in versions.items():
        mark = "" if value == majority else "  <-- mismatch"
        print(f"  {rel} = {value}{mark}")
    print(f"mismatched files: {', '.join(rel for rel, v in versions.items() if v != majority)}")
    sys.exit(1)

actual = distinct[0]
if expected and actual != expected:
    print(f"FAIL: expected version {expected!r} but all four sources declare {actual!r}")
    sys.exit(1)

print(f"PASS: all {len(versions)} version fields agree: {actual}")
PY
