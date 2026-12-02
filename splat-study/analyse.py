"""Numbers from a solo plan's captures: each of the five trees cut out and compared.

    python web/splat-study/analyse.py results/sp_solo_k_1m [--against imp] [--json out.json]

Per tree (512, 128, 32, 8, 2 px tall) and per capture, against the `--against` capture of the
same run (default `imp`, the desktop's impostor march):
  diff    mean absolute difference over the tree's box, 8-bit levels (tools/compare.py metrics)
  light   the tree's total light relative to the reference's (sum over the box, 1 = the same):
          coverage and brightness together; the number a sub-pixel tree is judged by
  cover   share of the box's pixels with any light, relative to the reference's
Also the whole picture's compare.py numbers. The boxes are where ts_splats.rs SOLO_* puts the
trees (frame half sizes from pack.json), padded by 10% and 3 px.
"""
import argparse
import json
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
WEB = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(WEB, "tools"))
import compare  # noqa: E402

SOLO_PX = [512, 128, 32, 8, 2]
SOLO_X = [0.20, 0.47, 0.64, 0.77, 0.87]
SOLO_Y = 0.42


def boxes(w, h, var):
    fx, fy = var["frame_half"]
    out = []
    for hp, sx in zip(SOLO_PX, SOLO_X):
        half_h = hp / 2 * 1.1 + 3
        half_w = hp * fx / fy / 2 * 1.1 + 3
        cx, cy = sx * w, SOLO_Y * h
        out.append((int(cx - half_w), int(cy - half_h), int(np.ceil(cx + half_w)), int(np.ceil(cy + half_h))))
    return out


def tree_metrics(ref, cap, b):
    x0, y0, x1, y1 = b
    r, c = ref[y0:y1, x0:x1], cap[y0:y1, x0:x1]
    m = {"diff": float(np.abs(r - c).mean())}
    lr, lc = r.sum(), c.sum()
    m["light"] = float(lc / lr) if lr > 0 else float("nan")
    cr, cc = (r.max(2) > 2).mean(), (c.max(2) > 2).mean()
    m["cover"] = float(cc / cr) if cr > 0 else float("nan")
    return m


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("run")
    ap.add_argument("--against", default="imp")
    ap.add_argument("--variant", type=int, default=4)
    ap.add_argument("--json", default="")
    a = ap.parse_args()
    pack = json.load(open(os.path.join(WEB, "packs", "temperate8", "pack.json")))
    var = pack["variants"][a.variant]
    res = json.load(open(os.path.join(a.run, "results.json")))
    ref = compare.load(os.path.join(a.run, a.against + ".png"))
    h, w = ref.shape[:2]
    bx = boxes(w, h, var)
    rows = {}
    print(f"{'capture':<26} {'whole':>6} | " + " | ".join(f"{p:>4}px diff light cover" for p in SOLO_PX) + " | GPU ms points")
    for it in res["items"]:
        cap = compare.load(os.path.join(a.run, it["name"] + ".png"))
        whole = compare.metrics(ref, cap)
        trees = [tree_metrics(ref, cap, b) for b in bx]
        rows[it["name"]] = {"whole": whole, "trees": dict(zip(map(str, SOLO_PX), trees)), "so": it["so"], "gpu_ms": it["gpu_ms"], "gpu_spans_ms": it["gpu_spans_ms"], "stats": it["stats"]}
        g = it["gpu_ms"]["median"] if it.get("gpu_ms") else float("nan")
        print(f"{it['name']:<26} {whole['diff']:6.3f} | " + " | ".join(f"{t['diff']:9.2f} {t['light']:5.2f} {t['cover']:5.2f}" for t in trees) + f" | {g:5.2f} {it['stats'].get('points drawn', 0):,.0f}")
    if a.json:
        json.dump({"run": res["run"], "against": a.against, "rows": rows}, open(a.json, "w"), indent=1)


if __name__ == "__main__":
    main()
