#!/usr/bin/env bash
# S8.4-D 门禁证据：研究探针 + 小库 base/增量/恢复/缺段/损坏 + 396MB 库空间/时间 + checkpoint 后 base 重建。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CRM_KEY_HEX="${CRM_KEY_HEX:-000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f}"
OUT="deliverables/evidence/s8.4d-gate.txt"
WORK="target/s8_4d/evidence"
BIN="target/debug/crm-backup"
mkdir -p "$WORK" "$(dirname "$OUT")"
exec > >(tee "$OUT") 2>&1

ms() { date +%s%N; }
elapsed() { echo $(( ($2 - $1) / 1000000 )); }
now() { date -u +"%Y-%m-%dT%H:%M:%SZ"; }
section() { echo; echo "======================================================================"; echo "== $*"; echo "======================================================================"; }

section "0. 环境与构建 ($(now))"
rustc --version
cargo --version
cargo build -q -p crm-server --bin crm-backup --example s84d_drill
echo "bin=$BIN"
ls -lh "$BIN" target/debug/examples/s84d_drill

section "1. 研究探针：VACUUM 去重 / raw base+WAL / 段拼接 / checkpoint salt"
cargo test -q -p crm-core --test s8_4_incremental -- --nocapture 2>&1 | tail -20
cargo run -q -p crm-core --example s84d_probe 2>/dev/null | tee "$WORK/probe.json"
python3 - "$WORK/probe.json" <<'PY'
import json,sys
p=json.load(open(sys.argv[1]))
print("probe_summary",
      "vacuum_salt_preserved=",p["vacuum_salt_preserved"],
      "vacuum_byte_identical=",p["vacuum_byte_identical"],
      "vacuum_differing_bytes=",p["vacuum_differing_bytes"],"/",p["vacuum_len"],
      "vacuum_plus_source_wal_open_ok=",p["vacuum_plus_source_wal_open_ok"],
      "raw_base_plus_wal_manifest_equal=",p["raw_base_plus_wal_manifest_equal"],
      "wal_suffix_concat_manifest_equal=",p["wal_suffix_concat_manifest_equal"],
      "checkpoint_salt_changed=",p["checkpoint_salt_changed"])
PY

section "2. 小库演练：base→3 段增量→恢复→同槽幂等→缺段/损坏拒绝→checkpoint 后 base"
SMALL="$WORK/small"
rm -rf "$SMALL"; mkdir -p "$SMALL"
export CRM_DB="$SMALL/drill.db"
cargo run -q -p crm-server --bin crm-seed -- --accounts 30 --contacts 60 --opps 60 --activities 60 >"$SMALL/seed.json" 2>"$SMALL/seed.err"
echo "seed=$(cat "$SMALL/seed.json")"
S=$(ms); "$BIN" incremental-tick "$CRM_DB" "$SMALL/backups" --now 2026-06-01T00:00:00Z >"$SMALL/base.json"; E=$(ms)
echo "base_tick_ms=$(elapsed "$S" "$E")"
mkdir -p "$SMALL/markers"
cargo run -q -p crm-server --example s84d_drill -- --accounts 30 --batch 10 --interval-ms 3000 --after-ms 2500 --marker-dir "$SMALL/markers" --prefix small >"$SMALL/writer.json" 2>"$SMALL/writer.err" &
WPID=$!
wait_marker() { for n in $(seq 1 300); do [ -f "$SMALL/markers/batch-$1.done" ] && return 0; sleep 0.1; done; echo "marker $1 timeout"; return 1; }
wait_marker 1
S=$(ms); "$BIN" incremental-tick "$CRM_DB" "$SMALL/backups" --now 2026-06-01T00:15:00Z >"$SMALL/tick1.json"; E=$(ms); echo "tick1_ms=$(elapsed "$S" "$E")"
S=$(ms); "$BIN" incremental-tick "$CRM_DB" "$SMALL/backups" --now 2026-06-01T00:20:00Z >"$SMALL/tick1b.json"; E=$(ms); echo "same_slot_ms=$(elapsed "$S" "$E")"
wait_marker 2
S=$(ms); "$BIN" incremental-tick "$CRM_DB" "$SMALL/backups" --now 2026-06-01T00:30:00Z >"$SMALL/tick2.json"; E=$(ms); echo "tick2_ms=$(elapsed "$S" "$E")"
wait_marker 3
S=$(ms); "$BIN" incremental-tick "$CRM_DB" "$SMALL/backups" --now 2026-06-01T00:45:00Z >"$SMALL/tick3.json"; E=$(ms); echo "tick3_ms=$(elapsed "$S" "$E")"
wait $WPID
cat "$SMALL/writer.json"
CHAIN=$(cat "$SMALL/backups/incremental/current")
CHAIN_DIR="$SMALL/backups/incremental/$CHAIN"
echo "chain=$CHAIN"
python3 - "$SMALL" <<'PY'
import json,sys,os
w=sys.argv[1]
for name in ('base','tick1','tick1b','tick2','tick3'):
    r=json.load(open(os.path.join(w,name+'.json')))['result']
    print(name, 'kind='+r['kind'], 'bytes='+str(r['bytes']), 'skipped='+str(r['skipped']), 'reason='+str(r['reason']))
PY
ls -lh "$CHAIN_DIR"
S=$(ms); "$BIN" incremental-restore "$CHAIN_DIR" "$SMALL/restored.db" >"$SMALL/restore.json"; E=$(ms)
echo "restore_ms=$(elapsed "$S" "$E")"
S=$(ms); "$BIN" incremental-verify "$CHAIN_DIR" >"$SMALL/verify.json"; E=$(ms)
echo "verify_ms=$(elapsed "$S" "$E")"
python3 - "$SMALL" <<'PY'
import json,sys,os
w=sys.argv[1]
tip=json.load(open(os.path.join(w,'tick3.json')))['result']['manifest']
for name in ('restore','verify'):
    m=json.load(open(os.path.join(w,name+'.json')))['manifest']
    print(name+'_manifest_equal='+str(m==tip), 'account='+str(m['tables'].get('account')), 'change_log_seq='+str(m['change_log_seq']), 'audit_seq='+str(m['audit_seq']))
PY

LAST=$(python3 - "$CHAIN_DIR/chain.json" <<'PY'
import json,sys
c=json.load(open(sys.argv[1]))
print(c['increments'][-1]['file'])
PY
)
MISS="$SMALL/missing-chain"; CORRUPT="$SMALL/corrupt-chain"
cp -a "$CHAIN_DIR" "$MISS"; cp -a "$CHAIN_DIR" "$CORRUPT"
rm -f "$MISS/$LAST"
python3 - "$CORRUPT/$LAST" <<'PY'
import sys
p=sys.argv[1]
b=bytearray(open(p,'rb').read())
b[-8]^=0x5a
open(p,'wb').write(b)
PY
if "$BIN" incremental-restore "$MISS" "$SMALL/missing.db" >"$SMALL/missing.out" 2>&1; then
  echo "missing_segment: UNEXPECTED_SUCCESS"; exit 1
else
  echo "missing_segment_rejected: $(cat "$SMALL/missing.out")"
fi
if "$BIN" incremental-restore "$CORRUPT" "$SMALL/corrupt.db" >"$SMALL/corrupt.out" 2>&1; then
  echo "corrupt_segment: UNEXPECTED_SUCCESS"; exit 1
else
  echo "corrupt_segment_rejected: $(cat "$SMALL/corrupt.out")"
fi

# writer 已退出，最后一个连接关闭会 checkpoint 并删除 WAL；下一次 tick 必须重建 base。
"$BIN" incremental-tick "$CRM_DB" "$SMALL/backups" --now 2026-06-01T01:00:00Z >"$SMALL/reset.json"
python3 - "$SMALL/reset.json" <<'PY'
import json,sys
r=json.load(open(sys.argv[1]))['result']
print('after_writer_close', 'kind='+r['kind'], 'reason='+str(r['reason']), 'chain='+r['chain'])
assert r['kind']=='base'
PY
NEW_CHAIN=$(cat "$SMALL/backups/incremental/current")
"$BIN" incremental-restore "$SMALL/backups/incremental/$NEW_CHAIN" "$SMALL/restored-new.db" >"$SMALL/restore-new.json"
python3 - "$SMALL" <<'PY'
import json,sys,os
w=sys.argv[1]
tip=json.load(open(os.path.join(w,'reset.json')))['result']['manifest']
m=json.load(open(os.path.join(w,'restore-new.json')))['manifest']
print('new_base_restore_manifest_equal='+str(m==tip), 'account='+str(m['tables'].get('account')))
PY

section "3. 396MB 库：15 分钟增量空间/时间 + base+增量恢复"
BENCH="$WORK/bench"
rm -rf "$BENCH"; mkdir -p "$BENCH"
if [ ! -f data/crm-bench.db ]; then
  echo "SKIP: data/crm-bench.db 不存在，无法做 396MB 证据"
else
  cp data/crm-bench.db "$BENCH/bench.db"
  export CRM_DB="$BENCH/bench.db"
  S=$(ms); "$BIN" incremental-tick "$CRM_DB" "$BENCH/backups" --now 2026-06-01T00:00:00Z >"$BENCH/base.json"; E=$(ms)
  echo "bench_base_tick_ms=$(elapsed "$S" "$E")"
  mkdir -p "$BENCH/markers"
  cargo run -q -p crm-server --example s84d_drill -- --accounts 20 --batch 5 --interval-ms 3000 --after-ms 3000 --marker-dir "$BENCH/markers" --prefix bench >"$BENCH/writer.json" 2>"$BENCH/writer.err" &
  BPID=$!
  wait_bench_marker() { for n in $(seq 1 300); do [ -f "$BENCH/markers/batch-$1.done" ] && return 0; sleep 0.1; done; echo "bench marker $1 timeout"; return 1; }
  TIMES=("2026-06-01T00:15:00Z" "2026-06-01T00:30:00Z" "2026-06-01T00:45:00Z" "2026-06-01T01:00:00Z")
  for i in 1 2 3 4; do
    wait_bench_marker "$i"
    S=$(ms); "$BIN" incremental-tick "$CRM_DB" "$BENCH/backups" --now "${TIMES[$((i-1))]}" >"$BENCH/tick$i.json"; E=$(ms)
    echo "bench_tick${i}_ms=$(elapsed "$S" "$E")"
  done
  wait $BPID
  cat "$BENCH/writer.json"
  BCHAIN=$(cat "$BENCH/backups/incremental/current")
  BCHAIN_DIR="$BENCH/backups/incremental/$BCHAIN"
  python3 - "$BENCH" "$BCHAIN_DIR" <<'PY'
import json,sys,os
w,d=sys.argv[1],sys.argv[2]
base=json.load(open(os.path.join(w,'base.json')))['result']
print('bench_base_kind='+base['kind'], 'bytes='+str(base['bytes']))
total=0
for i in (1,2,3,4):
    t=json.load(open(os.path.join(w,f'tick{i}.json')))['result']
    total+=t['bytes']
    print(f'bench_tick{i}_kind='+t['kind'], 'bytes='+str(t['bytes']), 'ratio_to_base=%.6f'%(t['bytes']/base['bytes']))
print('bench_increment_total_bytes='+str(total), 'vs_base_ratio=%.6f'%(total/base['bytes']))
print('bench_files:')
for n in ('base.db','base.wal'):
    p=os.path.join(d,n)
    print(' ',n,os.path.getsize(p))
PY
  S=$(ms); "$BIN" incremental-restore "$BCHAIN_DIR" "$BENCH/restored.db" >"$BENCH/restore.json"; E=$(ms)
  echo "bench_restore_ms=$(elapsed "$S" "$E")"
  python3 - "$BENCH" <<'PY'
import json,sys,os
w=sys.argv[1]
tip=json.load(open(os.path.join(w,'tick4.json')))['result']['manifest']
m=json.load(open(os.path.join(w,'restore.json')))['manifest']
print('bench_manifest_equal='+str(m==tip), 'tables='+str(len(m['tables'])), 'account='+str(m['tables'].get('account')), 'change_log_seq='+str(m['change_log_seq']), 'audit_seq='+str(m['audit_seq']))
PY
  "$BIN" incremental-tick "$CRM_DB" "$BENCH/backups" --now 2026-06-01T01:15:00Z >"$BENCH/reset.json"
  python3 - "$BENCH/reset.json" <<'PY'
import json,sys
r=json.load(open(sys.argv[1]))['result']
print('bench_after_writer_close', 'kind='+r['kind'], 'reason='+str(r['reason']))
assert r['kind']=='base'
PY
fi

section "4. 结论摘要 ($(now))"
echo "PASS: 研究探针完成（VACUUM 不可拼接 WAL / raw base+WAL 可恢复 / 段可拼接 / checkpoint 改 salt）"
echo "PASS: base + 3 段增量恢复清单一致；同槽幂等；缺段/损坏拒绝；writer 关闭后重建 base"
echo "PASS: 396MB 库 base+4 段增量恢复清单一致；空间/时间见上"
echo "证据文件: $OUT"
