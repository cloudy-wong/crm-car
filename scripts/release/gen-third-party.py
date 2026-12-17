#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""离线生成第三方依赖声明与 SBOM。

数据源（同一批输入）：
  - Cargo.lock（根 workspace）
  - desktop/src-tauri/Cargo.lock（桌面 Tauri crate）
  - windows/src-tauri/Cargo.lock（Windows 在线客户端）
  - android/src-tauri/Cargo.lock（Android 在线客户端）
  - web/pnpm-lock.yaml（Web 依赖）
许可证元数据只读本机已有文件，不联网：
  - cargo registry src/<crate>-<ver>/Cargo.toml 或 cache/<crate>-<ver>.crate 内的 Cargo.toml
  - web/node_modules 下已安装包的 package.json
缺失时如实标记 UNKNOWN（本地无 license 元数据），不猜测、不编造。

用法：
  python3 scripts/release/gen-third-party.py
  python3 scripts/release/gen-third-party.py --out-dir docs/release --timestamp 2026-12-15T00:00:00Z

退出码：0=生成成功；非 0=输入缺失/解析失败。
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sys
import tarfile
import tomllib
import uuid
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import quote

REPO_ROOT = Path(__file__).resolve().parent.parent.parent
UNKNOWN = "UNKNOWN（本地无 license 元数据）"
LOCK_FILES = [
    "Cargo.lock",
    "desktop/src-tauri/Cargo.lock",
    "windows/src-tauri/Cargo.lock",
    "android/src-tauri/Cargo.lock",
    "web/pnpm-lock.yaml",
]


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def parse_license_toml(data: bytes | str) -> str | None:
    if isinstance(data, bytes):
        data = data.decode("utf-8", errors="replace")
    try:
        parsed = tomllib.loads(data)
    except Exception:  # noqa: BLE001 - malformed manifest is treated as missing metadata
        return None
    package = parsed.get("package", {})
    license_value = package.get("license")
    if isinstance(license_value, str) and license_value.strip():
        return license_value.strip()
    license_file = package.get("license-file")
    if isinstance(license_file, str) and license_file.strip():
        return f"license-file:{license_file.strip()}"
    return None


class CargoLicenseIndex:
    """本地 cargo registry 缓存索引（只读，不联网）。"""

    def __init__(self, cargo_home: Path):
        self.src: dict[str, Path] = {}
        self.cache: dict[str, Path] = {}
        registry = cargo_home / "registry"
        for root in sorted((registry / "src").glob("*")) if (registry / "src").is_dir() else []:
            for entry in sorted(root.iterdir()):
                if entry.is_dir():
                    self.src.setdefault(entry.name, entry)
        for root in sorted((registry / "cache").glob("*")) if (registry / "cache").is_dir() else []:
            for entry in sorted(root.glob("*.crate")):
                self.cache.setdefault(entry.stem, entry)
        self._memo: dict[str, tuple[str, str]] = {}

    def lookup(self, name: str, version: str) -> tuple[str, str]:
        key = f"{name}-{version}"
        if key in self._memo:
            return self._memo[key]
        result = (UNKNOWN, "missing")
        src_dir = self.src.get(key)
        if src_dir is not None:
            manifest = src_dir / "Cargo.toml"
            if manifest.is_file():
                lic = parse_license_toml(manifest.read_bytes())
                if lic:
                    result = (lic, "registry-src")
        if result[0] == UNKNOWN:
            crate = self.cache.get(key)
            if crate is not None:
                try:
                    with tarfile.open(crate, "r:gz") as archive:
                        for member in archive.getmembers():
                            if member.name.count("/") == 1 and member.name.endswith("/Cargo.toml"):
                                handle = archive.extractfile(member)
                                if handle is not None:
                                    lic = parse_license_toml(handle.read())
                                    if lic:
                                        result = (lic, "registry-cache")
                                break
                except Exception:  # noqa: BLE001 - unreadable cache is treated as missing metadata
                    pass
        self._memo[key] = result
        return result


def parse_cargo_lock(path: Path) -> tuple[int, list[tuple[str, str]]]:
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    packages = data.get("package", [])
    third_party = [
        (str(p["name"]), str(p["version"]))
        for p in packages
        if p.get("source")
    ]
    return len(packages), third_party


def parse_pnpm_lock(path: Path) -> list[str]:
    keys: list[str] = []
    in_packages = False
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("packages:"):
            in_packages = True
            continue
        if not in_packages:
            continue
        if line and not line.startswith(" "):
            break
        if not line.startswith("  ") or line.startswith("   "):
            continue
        match = re.match(r"^  '?([^':]+)'?:\s*$", line)
        if match:
            key = match.group(1).strip()
            if "@" in key:
                keys.append(key)
    return keys


def normalize_npm_license(manifest: dict) -> str | None:
    value = manifest.get("license")
    if isinstance(value, str) and value.strip():
        return value.strip()
    if isinstance(value, dict):
        for field in ("type", "name"):
            item = value.get(field)
            if isinstance(item, str) and item.strip():
                return item.strip()
    if isinstance(value, list):
        names = []
        for item in value:
            if isinstance(item, str) and item.strip():
                names.append(item.strip())
            elif isinstance(item, dict):
                name = item.get("type") or item.get("name")
                if isinstance(name, str) and name.strip():
                    names.append(name.strip())
        if names:
            return " OR ".join(names)
    legacy = manifest.get("licenses")
    if isinstance(legacy, str) and legacy.strip():
        return legacy.strip()
    if isinstance(legacy, list):
        names = []
        for item in legacy:
            if isinstance(item, str) and item.strip():
                names.append(item.strip())
            elif isinstance(item, dict):
                name = item.get("type") or item.get("name")
                if isinstance(name, str) and name.strip():
                    names.append(name.strip())
        if names:
            return " OR ".join(names)
    return None


def scan_npm_licenses(web_dir: Path) -> dict[tuple[str, str], str]:
    found: dict[tuple[str, str], str] = {}
    patterns = [
        "node_modules/.pnpm/*/node_modules/*/package.json",
        "node_modules/.pnpm/*/node_modules/@*/*/package.json",
        "node_modules/*/package.json",
        "node_modules/@*/*/package.json",
    ]
    for pattern in patterns:
        for manifest_path in sorted(web_dir.glob(pattern)):
            try:
                manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            except Exception:  # noqa: BLE001 - skip unreadable manifests
                continue
            name = manifest.get("name")
            version = manifest.get("version")
            if not isinstance(name, str) or not isinstance(version, str):
                continue
            key = (name, version)
            if key in found and found[key] != UNKNOWN:
                continue
            license_value = normalize_npm_license(manifest)
            found[key] = license_value or UNKNOWN
    return found


def split_npm_key(key: str) -> tuple[str, str]:
    name, version = key.rsplit("@", 1)
    return name, version


def normalize_text(value: str) -> str:
    return " ".join(value.split())


def build_data(root: Path) -> dict:
    for rel in LOCK_FILES + ["Cargo.toml"]:
        if not (root / rel).is_file():
            raise SystemExit(f"missing input file: {rel}")

    version = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    input_hashes = {rel: sha256_file(root / rel) for rel in LOCK_FILES + ["Cargo.toml"]}

    cargo_home = Path(os.environ.get("CARGO_HOME") or (Path.home() / ".cargo"))
    cargo_index = CargoLicenseIndex(cargo_home)

    cargo_entries: dict[tuple[str, str], set[str]] = {}
    cargo_lock_totals: dict[str, int] = {}
    cargo_lock_third_party: dict[str, int] = {}
    for rel in ["Cargo.lock", "desktop/src-tauri/Cargo.lock"]:
        total, packages = parse_cargo_lock(root / rel)
        cargo_lock_totals[rel] = total
        cargo_lock_third_party[rel] = len(packages)
        for name, ver in packages:
            cargo_entries.setdefault((name, ver), set()).add(rel)

    cargo_rows = []
    for (name, ver), locks in cargo_entries.items():
        license_value, source = cargo_index.lookup(name, ver)
        cargo_rows.append(
            {
                "name": name,
                "version": ver,
                "license": normalize_text(license_value),
                "license_source": source,
                "locks": sorted(locks),
            }
        )
    cargo_rows.sort(key=lambda row: (row["name"].lower(), row["name"], row["version"]))

    npm_keys = parse_pnpm_lock(root / "web/pnpm-lock.yaml")
    npm_licenses = scan_npm_licenses(root / "web")
    npm_rows = []
    for key in npm_keys:
        name, ver = split_npm_key(key)
        license_value = npm_licenses.get((name, ver), UNKNOWN)
        npm_rows.append(
            {
                "name": name,
                "version": ver,
                "license": normalize_text(license_value),
                "license_source": "node_modules" if license_value != UNKNOWN else "missing",
            }
        )
    npm_rows.sort(key=lambda row: (row["name"].lower(), row["name"], row["version"]))

    def count_unknown(rows: list[dict]) -> int:
        return sum(1 for row in rows if row["license"] == UNKNOWN)

    counts = {
        "cargo_lock_totals": cargo_lock_totals,
        "cargo_lock_third_party": cargo_lock_third_party,
        "cargo_unique": len(cargo_rows),
        "cargo_known": len(cargo_rows) - count_unknown(cargo_rows),
        "cargo_unknown": count_unknown(cargo_rows),
        "npm_entries": len(npm_rows),
        "npm_known": len(npm_rows) - count_unknown(npm_rows),
        "npm_unknown": count_unknown(npm_rows),
        "components": len(cargo_rows) + len(npm_rows),
        "total_unknown": count_unknown(cargo_rows) + count_unknown(npm_rows),
    }
    return {
        "version": version,
        "input_hashes": input_hashes,
        "cargo_rows": cargo_rows,
        "npm_rows": npm_rows,
        "counts": counts,
    }


def render_notices(data: dict, timestamp: str, command: str) -> str:
    counts = data["counts"]
    lines: list[str] = []
    lines.append("# Third-Party Notices")
    lines.append("")
    lines.append("> 本文件由 `scripts/release/gen-third-party.py` 离线生成，与同目录 `SBOM.json` 使用同一数据源、"
                 "同一许可证判定规则。生成过程不联网，只读取锁文件与本机已有许可证元数据。")
    lines.append(f"> 生成时间（UTC）：`{timestamp}`；项目版本：`{data['version']}`。")
    lines.append(f"> 复现命令：`{command}`。")
    lines.append("")
    lines.append("## 1. 数据源与计数")
    lines.append("")
    lines.append("| 输入文件 | SHA-256 |")
    lines.append("|---|---|")
    for rel, digest in data["input_hashes"].items():
        lines.append(f"| `{rel}` | `{digest}` |")
    lines.append("")
    lines.append("| 生态 | 锁文件 | 锁文件内包条目 | 第三方条目 | 去重后第三方包 | 许可证已知 | UNKNOWN |")
    lines.append("|---|---|---:|---:|---:|---:|---:|")
    lines.append(
        "| Rust | `Cargo.lock` | {t} | {p} | {u} | {k} | {x} |".format(
            t=counts["cargo_lock_totals"]["Cargo.lock"],
            p=counts["cargo_lock_third_party"]["Cargo.lock"],
            u=counts["cargo_unique"],
            k=counts["cargo_known"],
            x=counts["cargo_unknown"],
        )
    )
    lines.append(
        "| Rust | `desktop/src-tauri/Cargo.lock` | {t} | {p} | （与上行合并去重） | （同左） | （同左） |".format(
            t=counts["cargo_lock_totals"]["desktop/src-tauri/Cargo.lock"],
            p=counts["cargo_lock_third_party"]["desktop/src-tauri/Cargo.lock"],
        )
    )
    lines.append(
        "| npm | `web/pnpm-lock.yaml` | {e} | {e} | {e} | {k} | {x} |".format(
            e=counts["npm_entries"], k=counts["npm_known"], x=counts["npm_unknown"]
        )
    )
    lines.append("")
    lines.append(
        f"SBOM 组件数：**{counts['components']}**（Rust 去重后 {counts['cargo_unique']} + npm {counts['npm_entries']}）；"
        f"许可证 UNKNOWN 合计：**{counts['total_unknown']}**"
        f"（Rust {counts['cargo_unknown']}，npm {counts['npm_unknown']}）。"
    )
    lines.append("")
    lines.append("说明：")
    lines.append(f"- 许可证元数据来源：本机 cargo registry 的 `registry/src/<crate>-<ver>/Cargo.toml` 或 "
                 f"`registry/cache/<crate>-<ver>.crate` 内 `Cargo.toml`；npm 为 `web/node_modules` 下已安装包的 `package.json`。")
    lines.append(f"- 标记 `{UNKNOWN}` 的条目，是本机缓存/已安装目录中找不到对应许可证元数据的依赖"
                 "（多为其他平台的可选二进制包或未下载到本机的平台相关 crate）。本清单不猜测、不编造其许可证；"
                 "如需补齐，在有网络/完整缓存的环境重跑本脚本即可。")
    lines.append("- 工作区自有 crate（`crm-core`、`crm-server`、`crm-desktop`，MIT）不属于第三方依赖，未列入本清单；"
                 "项目自身许可见根 `LICENSE`。")
    lines.append("- 本文件是依赖清单与许可元数据汇总，不替代各依赖自带的完整许可文本；分发时以各依赖原始许可为准。")
    lines.append("")
    lines.append(f"## 2. Rust crates（去重后 {counts['cargo_unique']} 个）")
    lines.append("")
    lines.append("| 包名 | 版本 | 许可证 | 来源锁文件 |")
    lines.append("|---|---|---|---|")
    for row in data["cargo_rows"]:
        locks = ", ".join(f"`{item}`" for item in row["locks"])
        lines.append(f"| `{row['name']}` | `{row['version']}` | {row['license']} | {locks} |")
    lines.append("")
    lines.append(f"## 3. npm packages（{counts['npm_entries']} 个）")
    lines.append("")
    lines.append("| 包名 | 版本 | 许可证 |")
    lines.append("|---|---|---|")
    for row in data["npm_rows"]:
        lines.append(f"| `{row['name']}` | `{row['version']}` | {row['license']} |")
    lines.append("")
    return "\n".join(lines)


def license_object(value: str) -> list[dict]:
    return [{"license": {"name": value}}]


def render_sbom(data: dict, timestamp: str, command: str) -> dict:
    counts = data["counts"]
    fingerprint = "|".join(f"{rel}:{digest}" for rel, digest in sorted(data["input_hashes"].items()))
    serial = uuid.uuid5(uuid.NAMESPACE_URL, f"crm-car:{data['version']}:{fingerprint}")
    components = []
    for row in data["cargo_rows"]:
        components.append(
            {
                "type": "library",
                "bom-ref": f"cargo:{row['name']}@{row['version']}",
                "name": row["name"],
                "version": row["version"],
                "purl": f"pkg:cargo/{quote(row['name'], safe='')}@{quote(row['version'], safe='')}",
                "licenses": license_object(row["license"]),
                "properties": [
                    {"name": "crm-car:ecosystem", "value": "cargo"},
                    {"name": "crm-car:license-source", "value": row["license_source"]},
                    {"name": "crm-car:lockfiles", "value": ",".join(row["locks"])},
                    {
                        "name": "crm-car:license-status",
                        "value": "unknown" if row["license"] == UNKNOWN else "known",
                    },
                ],
            }
        )
    for row in data["npm_rows"]:
        components.append(
            {
                "type": "library",
                "bom-ref": f"npm:{row['name']}@{row['version']}",
                "name": row["name"],
                "version": row["version"],
                "purl": f"pkg:npm/{quote(row['name'], safe='/')}@{quote(row['version'], safe='')}",
                "licenses": license_object(row["license"]),
                "properties": [
                    {"name": "crm-car:ecosystem", "value": "npm"},
                    {"name": "crm-car:license-source", "value": row["license_source"]},
                    {"name": "crm-car:lockfiles", "value": "web/pnpm-lock.yaml"},
                    {
                        "name": "crm-car:license-status",
                        "value": "unknown" if row["license"] == UNKNOWN else "known",
                    },
                ],
            }
        )
    properties = [
        {"name": "crm-car:generator", "value": "scripts/release/gen-third-party.py"},
        {"name": "crm-car:generation-command", "value": command},
        {"name": "crm-car:generated-at", "value": timestamp},
        {
            "name": "crm-car:license-metadata-source",
            "value": "cargo registry src/cache Cargo.toml + web/node_modules package.json (offline, no network)",
        },
        {"name": "crm-car:unknown-license-count", "value": str(counts["total_unknown"])},
    ]
    for rel, digest in data["input_hashes"].items():
        properties.append({"name": f"crm-car:input-sha256:{rel}", "value": digest})
    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": f"urn:uuid:{serial}",
        "version": 1,
        "metadata": {
            "timestamp": timestamp,
            "tools": [
                {
                    "vendor": "CRM-Car",
                    "name": "scripts/release/gen-third-party.py",
                    "version": data["version"],
                }
            ],
            "component": {
                "type": "application",
                "bom-ref": f"crm-car@{data['version']}",
                "name": "CRM-Car",
                "version": data["version"],
                "licenses": license_object("MIT"),
            },
            "properties": properties,
        },
        "components": components,
    }


def resolve_timestamp(raw: str | None) -> str:
    if raw:
        text = raw.strip()
        if text.isdigit():
            moment = datetime.fromtimestamp(int(text), tz=timezone.utc)
        else:
            moment = datetime.fromisoformat(text.replace("Z", "+00:00")).astimezone(timezone.utc)
        return moment.strftime("%Y-%m-%dT%H:%M:%SZ")
    epoch = os.environ.get("SOURCE_DATE_EPOCH", "").strip()
    if epoch:
        return datetime.fromtimestamp(int(epoch), tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def main() -> int:
    parser = argparse.ArgumentParser(description="离线生成 THIRD-PARTY-NOTICES.md 与 SBOM.json")
    parser.add_argument("--out-dir", default=str(REPO_ROOT / "docs/release"))
    parser.add_argument("--timestamp", default=None, help="UTC 时间（ISO8601 或 epoch 秒）；省略时用当前时间或 SOURCE_DATE_EPOCH")
    args = parser.parse_args()

    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    timestamp = resolve_timestamp(args.timestamp)
    command = "python3 scripts/release/gen-third-party.py"

    data = build_data(REPO_ROOT)
    notices = render_notices(data, timestamp, command)
    sbom = render_sbom(data, timestamp, command)

    notices_path = out_dir / "THIRD-PARTY-NOTICES.md"
    sbom_path = out_dir / "SBOM.json"
    notices_path.write_text(notices, encoding="utf-8")
    sbom_path.write_text(json.dumps(sbom, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    counts = data["counts"]
    print(f"project version: {data['version']}")
    for rel, digest in data["input_hashes"].items():
        print(f"input sha256 {rel}: {digest}")
    print(
        "Cargo.lock entries: {t} (third-party {p})".format(
            t=counts["cargo_lock_totals"]["Cargo.lock"],
            p=counts["cargo_lock_third_party"]["Cargo.lock"],
        )
    )
    print(
        "desktop/src-tauri/Cargo.lock entries: {t} (third-party {p})".format(
            t=counts["cargo_lock_totals"]["desktop/src-tauri/Cargo.lock"],
            p=counts["cargo_lock_third_party"]["desktop/src-tauri/Cargo.lock"],
        )
    )
    print(
        "rust unique third-party: {u} (license known {k}, UNKNOWN {x})".format(
            u=counts["cargo_unique"], k=counts["cargo_known"], x=counts["cargo_unknown"]
        )
    )
    print(
        "pnpm entries: {e} (license known {k}, UNKNOWN {x})".format(
            e=counts["npm_entries"], k=counts["npm_known"], x=counts["npm_unknown"]
        )
    )
    print(f"SBOM components: {counts['components']} (UNKNOWN total {counts['total_unknown']})")
    print(f"wrote {notices_path.relative_to(REPO_ROOT) if notices_path.is_relative_to(REPO_ROOT) else notices_path}")
    print(f"wrote {sbom_path.relative_to(REPO_ROOT) if sbom_path.is_relative_to(REPO_ROOT) else sbom_path}")
    print(f"timestamp: {timestamp}")
    print(f"notices sha256: {sha256_file(notices_path)}")
    print(f"sbom sha256: {sha256_file(sbom_path)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
