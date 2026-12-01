"""Compare two sets of pictures over the plants only.

    python tools/march_compare.py A B --ground G [--out FILE.json]

A and B are folders of <station>.png (a run's captures, or desktop pictures from
march_reference.py). G is a run of the march technique with no plants at all
(`--mo only:99`, same scene and debug view as A): the harness's sky and ground alone. The
harness's ground is a stand-in for the desktop's, so over the whole picture a comparison with the
desktop mostly measures the ground. Here a pixel counts as a plant's when run A differs from G
there by more than 2 levels, and the difference between A and B is taken over those pixels.

Per station: `all` (mean absolute difference over the whole picture, as compare.py's diff),
`plants` (the same over the plants' pixels), `share` (the plants' share of the picture),
`p95` (the 95th percentile of the per-pixel difference over the plants' pixels) and `tone`
(the plants' difference after averaging 16 x 16 blocks: light and colour without the detail).
"""
import argparse
import json
import os
import sys

import numpy as np
from PIL import Image


def load(path):
    return np.asarray(Image.open(path).convert("RGB"), dtype=np.float32)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("a")
    ap.add_argument("b")
    ap.add_argument("--ground", default="", help="a run with no plants: where A differs from it is a plant")
    ap.add_argument("--out", default="")
    ap.add_argument("--quiet", action="store_true")
    a = ap.parse_args()
    names = sorted(f[:-4] for f in os.listdir(a.a) if f.endswith(".png") and os.path.exists(os.path.join(a.b, f)))
    if not names:
        sys.exit("no pictures of the same name in both folders")
    rows = {}
    for n in names:
        x, y = load(os.path.join(a.a, n + ".png")), load(os.path.join(a.b, n + ".png"))
        d = np.abs(x - y)
        row = {"all": float(d.mean())}
        if a.ground and os.path.exists(os.path.join(a.ground, n + ".png")):
            g = load(os.path.join(a.ground, n + ".png"))
            mask = np.abs(x - g).max(axis=2) > 2.0
            row["share"] = float(mask.mean())
            if mask.any():
                row["plants"] = float(d[mask].mean())
                row["p95"] = float(np.percentile(d[mask].mean(axis=1), 95))
                # blocks of 16 x 16, weighted by how much of each is plant
                h, w = mask.shape[0] // 16 * 16, mask.shape[1] // 16 * 16
                m = mask[:h, :w].reshape(h // 16, 16, w // 16, 16).astype(np.float32)
                blk = lambda v: (v[:h, :w].reshape(h // 16, 16, w // 16, 16, 3) * m[..., None]).sum(axis=(1, 3))
                cnt = m.sum(axis=(1, 3))
                ok = cnt > 32
                tone = np.abs(blk(x)[ok] - blk(y)[ok]) / cnt[ok][:, None]
                row["tone"] = float((tone.mean(axis=1) * cnt[ok]).sum() / cnt[ok].sum())
        rows[n] = row
    keys = [k for k in ("all", "plants", "p95", "tone", "share") if all(k in r for r in rows.values())]
    mean = {k: float(np.mean([r[k] for r in rows.values()])) for k in keys}
    out = {"a": os.path.abspath(a.a), "b": os.path.abspath(a.b), "ground": os.path.abspath(a.ground) if a.ground else "", "stations": rows, "mean": mean}
    if a.out:
        json.dump(out, open(a.out, "w"), indent=1)
    if not a.quiet:
        print(f"{os.path.basename(os.path.abspath(a.a))} against {os.path.basename(os.path.abspath(a.b))}")
        print("  " + f"{'station':<10}" + "".join(f"{k:>8}" for k in keys))
        for n, r in rows.items():
            print("  " + f"{n:<10}" + "".join(f"{r[k]:8.3f}" for k in keys))
        print("  " + f"{'mean':<10}" + "".join(f"{mean[k]:8.3f}" for k in keys))
    return out


if __name__ == "__main__":
    main()
