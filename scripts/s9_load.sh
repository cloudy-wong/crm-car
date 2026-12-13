#!/usr/bin/env bash
# S9.B1 30 人并发压测：30 VU 混合 列表/搜索/保存/push/pull，产出可判定 JSON。
# 用法：
#   bash scripts/s9_load.sh --minutes 30 [--out deliverables/evidence/s9-load.json]
#   bash scripts/s9_load.sh --self-test-failure --out /tmp/s9-load-selftest.json   # 反例：注入假指标，必须 exit 非 0
# 依赖：python3 stdlib（urllib/concurrent.futures）与 release 版 crm-server/crm-seed。
set -euo pipefail
cd "$(dirname "$0")/.."

MINUTES=30
OUT="deliverables/evidence/s9-load.json"
SELF_TEST=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --minutes) MINUTES="${2:?--minutes 需要值}"; shift 2 ;;
    --out) OUT="${2:?--out 需要值}"; shift 2 ;;
    --self-test-failure) SELF_TEST=1; shift ;;
    -h|--help) sed -n '2,8p' "$0"; exit 0 ;;
    *) echo "未知参数：$1" >&2; exit 2 ;;
  esac
done

export PATH="$HOME/.cargo/bin:$PATH"
mkdir -p "$(dirname "$OUT")"

python3 - "$MINUTES" "$OUT" "$SELF_TEST" <<'PY'
import concurrent.futures
import json
import os
import random
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime, timezone

MINUTES = float(sys.argv[1])
OUT = sys.argv[2]
SELF_TEST = sys.argv[3] == "1"
ROOT = os.getcwd()
N_USERS = 29
ADMIN_LOGIN = "admin"
ADMIN_PWD = os.environ.get("CRM_ADMIN_PASSWORD", "AdminPassw0rd!")
ADMIN_NEW_PWD = "AdminPassw0rd!S9"
VU_PWD = "VuPassw0rd!2026"
KEY_HEX = os.environ.get(
    "CRM_KEY_HEX",
    "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
)
THRESHOLDS = {"list_p95_ms": 1500, "search_p95_ms": 500, "save_p95_ms": 300,
              "error_rate": 0.001, "http_5xx": 0, "sqlite_busy": 0,
              "deadlocks": 0, "lost_updates": 0}


def now_iso():
    return datetime.now(timezone.utc).isoformat()


def write_report(report):
    with open(OUT, "w", encoding="utf-8") as fh:
        json.dump(report, fh, ensure_ascii=False, indent=2)
        fh.write("\n")


def evaluate(report):
    """同一判定函数：真实压测与 --self-test-failure 都走这里。"""
    failures = []
    eps = report.get("endpoints", {})
    for name, key, limit in [
        ("list", "list_p95_ms", THRESHOLDS["list_p95_ms"]),
        ("search", "search_p95_ms", THRESHOLDS["search_p95_ms"]),
        ("save", "save_p95_ms", THRESHOLDS["save_p95_ms"]),
    ]:
        ep = eps.get(name) or {}
        if not ep.get("count"):
            failures.append(f"{name}: 无样本")
        elif ep.get("p95_ms", 1e18) > limit:
            failures.append(f"{name} P95 {ep['p95_ms']:.1f}ms > {limit}ms")
    if report.get("error_rate", 1.0) >= THRESHOLDS["error_rate"]:
        failures.append(f"error_rate {report.get('error_rate')} >= {THRESHOLDS['error_rate']}")
    if report.get("http_5xx", 1) > 0:
        failures.append(f"http_5xx {report.get('http_5xx')} > 0")
    if report.get("sqlite_busy", 1) > 0:
        failures.append(f"sqlite_busy {report.get('sqlite_busy')} > 0")
    if report.get("deadlocks", 1) > 0:
        failures.append(f"deadlocks {report.get('deadlocks')} > 0")
    if report.get("lost_updates", 1) > 0:
        failures.append(f"lost_updates {report.get('lost_updates')} > 0")
    return failures


def self_test_failure():
    """注入假指标 → 同一 evaluate 必须判定 failed；绝不启动服务、绝不伪造真实数据。"""
    eps = {}
    for name, p95 in [("list", 1600), ("search", 600), ("save", 400), ("push", 120), ("pull", 120)]:
        eps[name] = {"count": 100, "p50_ms": p95 * 0.5, "p95_ms": p95, "p99_ms": p95 * 1.4,
                     "rps": 1.0, "error_rate": 0.0}
    report = {
        "status": "failed",
        "mode": "self-test-failure",
        "generated_at": now_iso(),
        "duration_secs": 0,
        "users": 0,
        "endpoints": eps,
        "error_rate": 0.02,
        "http_5xx": 2,
        "sqlite_busy": 3,
        "deadlocks": 1,
        "lost_updates": 1,
        "thresholds": THRESHOLDS,
        "note": "注入假指标运行同一判定函数；用于反例门禁，不是压测结果。",
    }
    report["failures"] = evaluate(report)
    if not report["failures"]:
        raise SystemExit("自检失败：注入的坏指标未被判定函数识别")
    write_report(report)
    print(json.dumps({"status": report["status"], "failures": report["failures"]}, ensure_ascii=False))
    sys.exit(1)


def http(base, method, path, token=None, body=None, timeout=20):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(base + path, data=data, method=method)
    req.add_header("content-type", "application/json")
    if token:
        req.add_header("authorization", "Bearer " + token)
    started = time.perf_counter()
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read()
            status = resp.status
    except urllib.error.HTTPError as err:
        raw = err.read()
        status = err.code
    except Exception as err:  # 传输层错误：status=0，计入错误率
        return 0, None, (time.perf_counter() - started) * 1000.0, str(err)
    elapsed = (time.perf_counter() - started) * 1000.0
    try:
        parsed = json.loads(raw.decode("utf-8")) if raw else None
    except Exception:
        parsed = raw.decode("utf-8", "replace")
    return status, parsed, elapsed, None


def parse_args_minutes(seconds):
    return max(1.0, seconds)


def pct(values, p):
    if not values:
        return None
    ordered = sorted(values)
    idx = min(len(ordered) - 1, max(0, int(round((p / 100.0) * (len(ordered) - 1)))))
    return round(ordered[idx], 2)


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def wait_health(base, proc, log_path, timeout=60):
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc.poll() is not None:
            tail = open(log_path, encoding="utf-8", errors="replace").read()[-2000:] if os.path.exists(log_path) else ""
            raise RuntimeError("crm-server 提前退出：\n" + tail)
        try:
            status, _, _, _ = http(base, "GET", "/health", timeout=2)
            if status == 200:
                return
        except Exception:
            pass
        time.sleep(0.3)
    raise RuntimeError("crm-server 启动超时")


def run_load(seed_info=None):
    db_path = os.path.join(ROOT, "data", f"s9-load-{os.getpid()}.db")
    log_path = os.path.join(ROOT, "data", f"s9-load-{os.getpid()}.log")
    os.makedirs(os.path.dirname(db_path), exist_ok=True)
    env = dict(os.environ)
    env.update({
        "CRM_DB": db_path,
        "CRM_KEY_HEX": KEY_HEX,
        "CRM_ADMIN_PASSWORD": ADMIN_PWD,
        "CRM_READ_POOL": env.get("CRM_READ_POOL", "4"),
        "CRM_BUSY_TIMEOUT_MS": env.get("CRM_BUSY_TIMEOUT_MS", "5000"),
        "CRM_BUSY_RETRIES": env.get("CRM_BUSY_RETRIES", "7"),
        "CRM_BUSY_BACKOFF_MS": env.get("CRM_BUSY_BACKOFF_MS", "20"),
        # A/B 实测（同一二进制、同一脚本）：1000 页检查点会被读池长读反复打断，1 分钟 smoke 的
        # save P95 稳定 ~400ms（>300ms 门槛）；10000 页时通过。压测默认 10000，可用 env 覆盖。
        "CRM_WAL_AUTOCHECKPOINT": env.get("CRM_WAL_AUTOCHECKPOINT", "10000"),
    })
    server = None
    log_fh = None
    started_wall = now_iso()
    duration = MINUTES * 60.0
    seed_started = time.time()
    try:
        # 每次先做增量 release 构建，避免用旧二进制跑出伪证据（构建缓存命中时只需数秒）。
        subprocess.run(["cargo", "build", "--release", "-p", "crm-server", "--bins"],
                       cwd=ROOT, check=True)
        seed_cmd = [os.path.join(ROOT, "target", "release", "crm-seed"),
                    "--accounts", "10000", "--contacts", "30000",
                    "--opps", "30000", "--activities", "200000"]
        seed_out = subprocess.run(seed_cmd, cwd=ROOT, env=env, capture_output=True, text=True, timeout=1800)
        if seed_out.returncode != 0:
            raise RuntimeError("造数失败：" + seed_out.stdout[-2000:] + seed_out.stderr[-2000:])
        seed_secs = time.time() - seed_started

        port = free_port()
        base = f"http://127.0.0.1:{port}"
        log_fh = open(log_path, "w", encoding="utf-8")
        server = subprocess.Popen(
            [os.path.join(ROOT, "target", "release", "crm-server")],
            cwd=ROOT, env={**env, "CRM_BIND": f"127.0.0.1:{port}"},
            stdout=subprocess.DEVNULL, stderr=log_fh,
        )
        wait_health(base, server, log_path)

        # 1 admin：首登强制改密（seed 的 admin 带 must_change_pwd=1）。
        status, body, _, err = http(base, "POST", "/auth/login", body={"login": ADMIN_LOGIN, "password": ADMIN_PWD})
        if status != 200:
            raise RuntimeError(f"admin 登录失败 status={status} err={err} body={body}")
        admin_token, admin_refresh = body["access_token"], body["refresh_token"]
        if body.get("must_change_pwd"):
            status, body, _, err = http(base, "POST", "/auth/change-password", admin_token,
                                        {"old_password": ADMIN_PWD, "new_password": ADMIN_NEW_PWD})
            if status != 200:
                raise RuntimeError(f"admin 改密失败 status={status} body={body}")

        roles = http(base, "GET", "/admin/roles", admin_token)[1]["items"]
        teams = http(base, "GET", "/admin/teams", admin_token)[1]["items"]
        manager_role = next(r["id"] for r in roles if r["code"] == "manager")
        root_team = next(t["id"] for t in teams if t.get("parent_id") is None)

        created, runtimes = [], []
        for i in range(1, N_USERS + 1):
            response = http(base, "POST", "/admin/users", admin_token, {
                "login": f"vu{i:02d}", "display_name": f"压测用户{i:02d}",
                "email": f"vu{i:02d}@example.com", "role_id": manager_role, "team_id": root_team,
            })
            if response[0] != 201:
                raise RuntimeError(f"建用户 vu{i:02d} 失败 status={response[0]} body={response[1]}")
            created.append((f"vu{i:02d}", response[1]["temp_password"]))

        # 29 个真实独立 token：登录临时密码 → 改密 → 保留本次 access/refresh。
        def user_setup(item):
            login_name, temp = item
            status, body, _, _ = http(base, "POST", "/auth/login", body={"login": login_name, "password": temp})
            if status != 200:
                raise RuntimeError(f"{login_name} 登录失败 {status} {body}")
            token, refresh = body["access_token"], body["refresh_token"]
            status, body, _, _ = http(base, "POST", "/auth/change-password", token,
                                      {"old_password": temp, "new_password": VU_PWD})
            if status != 200:
                raise RuntimeError(f"{login_name} 改密失败 {status} {body}")
            return {"name": login_name, "token": token, "refresh": refresh, "at": time.time()}

        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
            runtimes = list(pool.map(user_setup, created))
        runtimes.insert(0, {"name": "admin", "token": admin_token, "refresh": admin_refresh,
                            "at": time.time(), "is_admin": True})

        status, accounts_body, _, _ = http(base, "GET", "/accounts", runtimes[0]["token"])
        items = (accounts_body or {}).get("items", [])
        if status != 200 or len(items) < N_USERS * 2:
            raise RuntimeError(f"预分配客户不足：status={status} items={len(items)}")
        for i, vu in enumerate(runtimes[1:]):
            vu["save_id"], vu["save_ver"] = items[i]["id"], int(items[i]["row_version"])
            vu["push_id"], vu["push_ver"] = items[N_USERS + i]["id"], int(items[N_USERS + i]["row_version"])
            vu["save_ok"] = 0
            vu["start_ver"] = vu["save_ver"]

        def ulid(rng):
            alphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
            value = (int(time.time() * 1000) << 80) | rng.getrandbits(80)
            chars = []
            for _ in range(26):
                chars.append(alphabet[value & 31])
                value >>= 5
            return "".join(reversed(chars))

        def refresh_token(vu):
            if time.time() - vu["at"] < 600:
                return
            status, body, _, _ = http(base, "POST", "/auth/refresh", body={"refresh_token": vu["refresh"]})
            if status == 200:
                vu["token"], vu["refresh"], vu["at"] = body["access_token"], body["refresh_token"], time.time()
            else:
                status, body, _, _ = http(base, "POST", "/auth/login",
                                          body={"login": vu["name"], "password": ADMIN_NEW_PWD if vu.get("is_admin") else VU_PWD})
                if status != 200:
                    raise RuntimeError(f"{vu['name']} 续期失败 {status} {body}")
                vu["token"], vu["refresh"], vu["at"] = body["access_token"], body["refresh_token"], time.time()

        stats = {}

        def record(vu, endpoint, status, elapsed_ms):
            local = vu["stats"]
            local.setdefault(endpoint, {"lat": [], "count": 0, "err": 0, "5xx": 0, "busy": 0, "codes": {}})
            entry = local[endpoint]
            entry["lat"].append(elapsed_ms)
            entry["codes"][str(status)] = entry["codes"].get(str(status), 0) + 1
            if status >= 400 and len(entry.setdefault("samples", [])) < 2:
                entry["samples"].append({"status": status, "body": vu.get("last_body")})
            entry["count"] += 1
            if status == 0 or status >= 400:
                entry["err"] += 1
            if status >= 500:
                entry["5xx"] += 1
            if status == 503 and isinstance(vu.get("last_body"), (dict, str)):
                text = json.dumps(vu["last_body"], ensure_ascii=False) if isinstance(vu["last_body"], dict) else vu["last_body"]
                if "db_busy" in text or "DB_BUSY" in text:
                    entry["busy"] += 1

        def worker(vu, deadline):
            rng = random.Random(hash(vu["name"]) & 0xFFFFFFFF)
            vu["stats"] = {}
            ops = [("list", 30), ("search", 25), ("save", 20), ("push", 15), ("pull", 10)] if not vu.get("is_admin") \
                else [("list", 45), ("search", 40), ("pull", 15)]
            while time.time() < deadline:
                refresh_token(vu)
                op = rng.choices([o[0] for o in ops], weights=[o[1] for o in ops], k=1)[0]
                token = vu["token"]
                try:
                    if op == "list":
                        status, body, ms, _ = http(base, "GET", "/accounts", token)
                    elif op == "search":
                        status, body, ms, _ = http(base, "GET", "/search?q=" + urllib.parse.quote("性能客户") + "&limit=50", token)
                    elif op == "save":
                        status, body, ms, _ = http(base, "PATCH", f"/accounts/{vu['save_id']}", token,
                                                   {"expected_row_version": vu["save_ver"],
                                                    "patch": {"name": f"压测客户{vu['name']}{vu['save_ok']}"}})
                        if status == 200 and isinstance(body, dict):
                            vu["save_ver"] = int(body["row_version"])
                            vu["save_ok"] += 1
                    elif op == "push":
                        change = {"change_id": ulid(rng), "entity": "account", "entity_id": vu["push_id"],
                                  "op": "upsert", "base_row_version": vu["push_ver"],
                                  "fields": {"name": f"推送{vu['name']}{rng.randrange(1<<30)}"}}
                        status, body, ms, _ = http(base, "POST", "/sync/changes", token, {"changes": [change]})
                        if status == 200 and isinstance(body, dict):
                            result = (body.get("results") or [{}])[0]
                            if result.get("status") in ("applied", "merged"):
                                vu["push_ver"] += 1
                    else:
                        status, body, ms, _ = http(base, "GET", "/sync/changes?since=0&limit=100", token)
                except Exception as err:
                    status, body, ms = 0, str(err), 0.0
                vu["last_body"] = body
                record(vu, op, status, ms)
                time.sleep(rng.uniform(0.2, 0.5))  # 闭环负载模型：模拟真实销售操作节奏（思考时间不计入端点延迟）

        load_started = time.time()
        deadline = load_started + duration
        with concurrent.futures.ThreadPoolExecutor(max_workers=len(runtimes)) as pool:
            futures = [pool.submit(worker, vu, deadline) for vu in runtimes]
            for future in futures:
                future.result()
        elapsed = time.time() - load_started

        endpoints = {}
        total = 0
        errors = 0
        http_5xx = 0
        sqlite_busy = 0
        for vu in runtimes:
            for name, entry in vu["stats"].items():
                bucket = endpoints.setdefault(name, {"lat": [], "count": 0, "err": 0, "5xx": 0, "busy": 0, "codes": {}, "samples": []})
                bucket["lat"].extend(entry["lat"])
                for code, n in entry["codes"].items():
                    bucket["codes"][code] = bucket["codes"].get(code, 0) + n
                bucket["samples"].extend(entry.get("samples", [])[:2])
                bucket["count"] += entry["count"]
                bucket["err"] += entry["err"]
                bucket["5xx"] += entry["5xx"]
                bucket["busy"] += entry["busy"]
                total += entry["count"]
                errors += entry["err"]
                http_5xx += entry["5xx"]
                sqlite_busy += entry["busy"]
        summary_eps = {}
        for name, entry in endpoints.items():
            summary_eps[name] = {
                "count": entry["count"],
                "p50_ms": pct(entry["lat"], 50),
                "p95_ms": pct(entry["lat"], 95),
                "p99_ms": pct(entry["lat"], 99),
                "rps": round(entry["count"] / elapsed, 2),
                "error_rate": round(entry["err"] / entry["count"], 5) if entry["count"] else 0.0,
                "status_codes": entry["codes"],
                "samples": entry["samples"][:3],
            }

        lost_updates, lost_details = 0, []
        for vu in runtimes[1:]:
            status, body, _, _ = http(base, "GET", f"/accounts/{vu['save_id']}", vu["token"])
            if status != 200 or not isinstance(body, dict):
                lost_updates += 1
                lost_details.append(f"{vu['name']}: 无法核验 row_version status={status}")
                continue
            expected = vu["start_ver"] + vu["save_ok"]
            if int(body["row_version"]) != expected:
                lost_updates += 1
                lost_details.append(f"{vu['name']}: row_version={body['row_version']} expected={expected} saves={vu['save_ok']}")

        log_text = ""
        if log_fh:
            log_fh.flush()
        if os.path.exists(log_path):
            log_text = open(log_path, encoding="utf-8", errors="replace").read()
        sqlite_busy += log_text.lower().count("sqlite_busy") + log_text.lower().count("database is locked")
        deadlocks = log_text.lower().count("deadlock")

        report = {
            "status": "pending",
            "mode": "load",
            "generated_at": now_iso(),
            "started_at": started_wall,
            "duration_secs": round(elapsed, 2),
            "minutes_requested": MINUTES,
            "users": len(runtimes),
            "admin": 1,
            "business_users": N_USERS,
            "seed": seed_info or {"accounts": 10000, "contacts": 30000, "opportunities": 30000,
                                  "activities": 200000, "elapsed_secs": round(seed_secs, 2)},
            "environment": {"host": socket.gethostname(), "cpus": os.cpu_count(),
                            "python": sys.version.split()[0], "read_pool": env["CRM_READ_POOL"],
                            "busy_timeout_ms": env["CRM_BUSY_TIMEOUT_MS"],
                            "busy_retries": env["CRM_BUSY_RETRIES"],
                            "busy_backoff_ms": env["CRM_BUSY_BACKOFF_MS"],
                            "wal_autocheckpoint": env["CRM_WAL_AUTOCHECKPOINT"]},
            "endpoints": summary_eps,
            "requests": total,
            "rps": round(total / elapsed, 2),
            "error_rate": round(errors / total, 5) if total else 1.0,
            "http_5xx": http_5xx,
            "sqlite_busy": sqlite_busy,
            "deadlocks": deadlocks,
            "lost_updates": lost_updates,
            "lost_update_details": lost_details,
            "thresholds": THRESHOLDS,
        }
        report["failures"] = evaluate(report)
        report["status"] = "failed" if report["failures"] else "passed"
        write_report(report)
        print(json.dumps({"status": report["status"], "requests": total, "rps": report["rps"],
                          "error_rate": report["error_rate"], "failures": report["failures"]},
                         ensure_ascii=False))
        return 0 if report["status"] == "passed" else 1
    finally:
        if server is not None:
            server.terminate()
            try:
                server.wait(timeout=10)
            except subprocess.TimeoutExpired:
                server.kill()
        if log_fh is not None:
            log_fh.close()
        for suffix in ("", "-wal", "-shm", ".log"):
            path = db_path + suffix if suffix != ".log" else log_path
            try:
                os.remove(path)
            except FileNotFoundError:
                pass


if SELF_TEST:
    self_test_failure()

sys.exit(run_load())
PY
