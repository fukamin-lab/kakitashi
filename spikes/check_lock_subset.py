"""spikes/Cargo.lock の全パッケージが、G0-2 の試作用候補集合の Cargo.lock に
同じ (name, version, source, checksum) で在るかを確かめる（G0 の台帳を通した依存だけを使う決まり。PLAN-v2 3.4）。
使い方：python -X utf8 -I -B spikes/check_lock_subset.py spikes/Cargo.lock provenance/candidates/spikes/Cargo.lock
標準ライブラリだけ（tomllib）。"""
import sys, tomllib

def load(p):
    with open(p, "rb") as f:
        d = tomllib.load(f)
    out = {}
    for pk in d.get("package", []):
        out[(pk["name"], pk["version"])] = (pk.get("source"), pk.get("checksum"))
    return out

spk, cand = load(sys.argv[1]), load(sys.argv[2])
missing, mismatch, local = [], [], []
for k, v in sorted(spk.items()):
    if v[0] is None:
        local.append(k)
        continue
    if k not in cand:
        missing.append(k)
    elif cand[k] != v:
        mismatch.append((k, v, cand[k]))
print(f"spikes lock: {len(spk)} packages ({len(local)} local workspace members), candidates: {len(cand)}")
for k in missing:
    print("MISSING (not in G0 candidates):", k)
for k, a, b in mismatch:
    print("MISMATCH:", k, a, b)
if missing or mismatch:
    print("RESULT: NG")
    sys.exit(1)
print("RESULT: OK (all registry packages are in the G0 spikes candidate set with identical checksum)")
