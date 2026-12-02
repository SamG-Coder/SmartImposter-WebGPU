"""Where a run's picture difference comes from: the whole-picture number of tools/compare.py
split by what the desktop's pixel shows (its LOD view, reference/<pack>/<scene>/debug1: terrain,
impostor, mesh, sky), as each class's share of the mean.

    python tools/forest_classes.py results/<run> [--scene 4m]

Per station and as the mean of the stations: `share` = the class's summed absolute difference
over all pixels of the picture (so the shares add up to compare.py's number, up to its own
rounding), `diff` = mean over the class's own pixels, `bias` = run minus reference there,
`diff8` = the same after 8 x 8 blocks (pixel-scale sampling taken out), and the class's share of
the picture's pixels.
"""
import argparse
import json
import os
import sys

import numpy as np
from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from shadow_compare import GROUND, IMPOSTOR, MESH, OTHER, SKY, blocks, classes, load  # noqa: E402

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NAMES = {GROUND: "ground", IMPOSTOR: "impostor", MESH: "mesh", SKY: "sky", OTHER: "other"}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("run")
    ap.add_argument("--scene", default="")
    ap.add_argument("--pack", default="temperate8")
    a = ap.parse_args()
    res = json.load(open(os.path.join(a.run, "results.json")))
    scene = a.scene or res["scene"]
    ref_dir = os.path.join(WEB, "reference", a.pack, scene)
    out = {}
    for st in ["floor", "canopy", "ridge", "aerial", "high", "far"]:
        cap_p = os.path.join(a.run, st + ".png")
        if not os.path.exists(cap_p):
            continue
        ref = load(os.path.join(ref_dir, st + ".png")).mean(-1)
        cap = load(cap_p).mean(-1)
        rgbdiff = np.abs(load(os.path.join(ref_dir, st + ".png")) - load(cap_p)).mean(-1)
        cls = classes(load(os.path.join(ref_dir, "debug1", st + ".png")))
        total = cls.size
        row = {}
        for c, name in NAMES.items():
            m = cls == c
            n = int(m.sum())
            if n == 0:
                continue
            e = {"pixels": n / total, "share": float(rgbdiff[m].sum() / total), "diff": float(rgbdiff[m].mean()), "bias": float((cap - ref)[m].mean())}
            whole = blocks(m.astype(np.float32)) > 0.999
            if whole.sum() >= 50:
                e["diff8"] = float(np.abs(blocks(cap) - blocks(ref))[whole].mean())
            row[name] = e
        out[st] = row
    mean = {}
    for name in NAMES.values():
        rows = [r[name] for r in out.values() if name in r]
        if rows:
            mean[name] = {k: float(np.mean([r.get(k, np.nan) for r in rows])) for k in ["pixels", "share", "diff", "bias", "diff8"]}
            mean[name]["share"] = float(sum(r["share"] for r in rows) / len(out))
            mean[name]["pixels"] = float(sum(r["pixels"] for r in rows) / len(out))
    out["mean"] = mean
    json.dump(out, open(os.path.join(a.run, "classes.json"), "w"), indent=1)
    print(f"{'station':8} " + "  ".join(f"{n:>30}" for n in ["ground", "impostor", "mesh", "sky"]))
    print(f"{'':8} " + "  ".join(f"{'share  diff  bias diff8 pix':>30}" for _ in range(4)))
    for st, row in out.items():
        cells = []
        for n in ["ground", "impostor", "mesh", "sky"]:
            e = row.get(n)
            cells.append(f"{e['share']:5.2f} {e['diff']:5.1f} {e['bias']:+5.1f} {e.get('diff8', float('nan')):5.1f} {e['pixels']:4.2f}" if e else " " * 30)
        print(f"{st:8} " + "  ".join(f"{c:>30}" for c in cells))


if __name__ == "__main__":
    main()
