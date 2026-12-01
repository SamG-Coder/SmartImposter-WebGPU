"""Print the passes' GPU time and the shadow counters of runs, one line per station.

    python tools/shadow_runs.py results/run1 results/run2 ...
"""
import json
import os
import sys

KEYS = ["walk steps per ray", "tree references per ray", "trees entered per ray", "atlas texels read per ray",
        "grid build ms (CPU, in WASM)", "bvh build ms (CPU, in WASM)", "grid megabytes", "bvh megabytes", "grid tree references"]

for run in sys.argv[1:]:
    r = json.load(open(os.path.join(run, "results.json")))
    print(f"== {os.path.basename(run)} ({r['scene']})")
    rows = list(r["stations"]) + ([dict(name="path", **r["path"])] if r.get("path") else [])
    for s in rows:
        spans = " ".join(f"{k} {v['median']:.2f}" for k, v in (s.get("gpu_spans_ms") or {}).items())
        g = s.get("gpu_ms") or {}
        st = s.get("stats") or {}
        extra = " ".join(f"{k.replace(' per ray', '/ray')}={st[k]:.1f}" for k in KEYS if k in st)
        print(f"  {s['name']:<7} gpu {g.get('median', 0):6.2f} p95 {g.get('p95', 0):6.2f} | {spans} | {extra}")
