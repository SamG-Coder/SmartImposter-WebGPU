"""The picture difference by distance: over the pixels where the species stands, grouped by how
tall its tree is on screen.

    python web/splat-study/bands.py --mask-a results/sc_mask_imp_4m --mask-b results/sc_mask_mix_4m \
        --runs results/sc_imp_4m results/sc_mix_k1_4m [--json out.json]

The mask runs are the technique with `mask:1` (and `--debug 99`, so the picture is shown as
drawn): a species pixel is (255, 16 x band, 0), band = floor(log2(tree height px)) + 2, others
blue. A pixel counts for a band if either mask has it there (the control's impostors and the
splats do not cover exactly the same pixels). For each run, per band and over all stations: the
mean absolute difference from the desktop reference in 8-bit levels (tools/compare.py load), and
the difference of the mean colour (tone, the light and colour without the detail); and the same
between the runs.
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

BANDS = [(0, 2, "under 1 px"), (2, 4, "1-4 px"), (4, 6, "4-16 px"), (6, 8, "16-64 px"), (8, 10, "64-256 px"), (10, 16, "over 256 px")]


def band_of(mask):
    m = mask.astype(np.int32)
    sp = (m[..., 0] >= 250) & (m[..., 2] <= 5)
    b = np.where(sp, np.round(m[..., 1] / 16.0).astype(np.int32), -1)
    return b


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--mask-a", required=True)
    ap.add_argument("--mask-b", required=True)
    ap.add_argument("--runs", nargs="+", required=True)
    ap.add_argument("--json", default="")
    a = ap.parse_args()
    res = json.load(open(os.path.join(a.runs[0], "results.json")))
    ref_dir = os.path.join(WEB, "reference", res["pack"], res["scene"])
    stations = [s["name"] for s in res["stations"]]
    acc = {}
    for st in stations:
        ba = band_of(compare.load(os.path.join(a.mask_a, st + ".png")))
        bb = band_of(compare.load(os.path.join(a.mask_b, st + ".png")))
        ref = compare.load(os.path.join(ref_dir, st + ".png"))
        caps = {os.path.basename(r): compare.load(os.path.join(r, st + ".png")) for r in a.runs}
        for lo, hi, name in BANDS:
            sel = ((ba >= lo) & (ba < hi)) | ((bb >= lo) & (bb < hi))
            n = int(sel.sum())
            if n == 0:
                continue
            e = acc.setdefault(name, {"pixels": 0, "ref_sum": np.zeros(3), "runs": {}})
            e["pixels"] += n
            e["ref_sum"] += ref[sel].sum(0)
            names = list(caps)
            for k in names:
                r = e["runs"].setdefault(k, {"abs": 0.0, "sum": np.zeros(3), "vs": {}})
                r["abs"] += float(np.abs(caps[k][sel] - ref[sel]).sum() / 3)
                r["sum"] += caps[k][sel].sum(0)
                for k2 in names:
                    if k2 != k:
                        r["vs"][k2] = r["vs"].get(k2, 0.0) + float(np.abs(caps[k][sel] - caps[k2][sel]).sum() / 3)
    out = {}
    print(f"{'band':<12} {'pixels':>10}  " + "  ".join(f"{os.path.basename(r)[:22]:>22} desk/tone" for r in a.runs) + "   between")
    for _, _, name in BANDS:
        if name not in acc:
            continue
        e = acc[name]
        n = e["pixels"]
        row = {"pixels": n, "runs": {}}
        cells = []
        for k, r in e["runs"].items():
            d = r["abs"] / n
            tone = float(np.abs(r["sum"] / n - e["ref_sum"] / n).mean())
            row["runs"][k] = {"diff_desktop": d, "tone_desktop": tone, "diff_between": {k2: v / n for k2, v in r["vs"].items()}}
            cells.append(f"{d:22.2f} {tone:9.2f}")
        ks = list(e["runs"])
        between = e["runs"][ks[0]]["vs"].get(ks[1], 0.0) / n if len(ks) > 1 else 0.0
        print(f"{name:<12} {n:>10}  " + "  ".join(cells) + f"   {between:7.2f}")
        out[name] = row
    if a.json:
        json.dump(out, open(a.json, "w"), indent=1)


if __name__ == "__main__":
    main()
