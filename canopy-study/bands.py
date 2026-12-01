"""A picture difference split by distance: where along the view the two pictures disagree.

    python bands.py <run> [--against <run> | --reference <folder>] [--pack temperate8]

Per station, every pixel's view ray is intersected with the terrain (the pack's height grid, on
the CPU; trees are not in it, so a crown is assigned the distance of the ground behind it, which
for the far forest differs by tens of metres in kilometres). The mean absolute difference and the
signed mean of luminance are reported per band of distance. Writes <run>/compare/bands.json.
"""
import argparse
import json
import os

import numpy as np
from PIL import Image

import siweb

BANDS = [0, 500, 1000, 2000, 3000, 4500, 6000, 8000, 12000, 60000]


def ground_distance(T, cam, w=1920, h=1080, step=4):
    """Distance to the terrain along each pixel's ray, on a grid of every `step`th pixel."""
    rays = siweb.pixel_rays(cam, w, h)[step // 2 :: step, step // 2 :: step]
    o = np.array(cam[:3], float)
    shape = rays.shape[:2]
    d = rays.reshape(-1, 3)
    t = np.full(len(d), np.inf)
    alive = d[:, 1] < 0.2
    prev = np.zeros(len(d))
    tt = 2.0
    while tt < 60000 and alive.any():
        p = o + d[alive] * tt
        above = p[:, 1] - T.height(p[:, 0], p[:, 2])
        idx = np.nonzero(alive)[0]
        hit = above < 0
        t[idx[hit]] = (prev[idx[hit]] + tt) / 2
        alive[idx[hit]] = False
        prev[idx[~hit]] = tt
        tt *= 1.02
    return t.reshape(shape)


def lum(path, step):
    a = np.asarray(Image.open(path).convert("RGB"), float)[step // 2 :: step, step // 2 :: step]
    return a, a @ np.array([0.2126, 0.7152, 0.0722])


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("run")
    ap.add_argument("--against", default="")
    ap.add_argument("--reference", default="")
    ap.add_argument("--pack", default="temperate8")
    ap.add_argument("--step", type=int, default=4)
    a = ap.parse_args()
    run = os.path.abspath(a.run)
    res = json.load(open(os.path.join(run, "results.json")))
    ref = os.path.abspath(a.against or a.reference or os.path.join(siweb.WEB, "reference", res["pack"], res["scene"]))
    pack = json.load(open(os.path.join(siweb.PACKS if a.pack == "temperate8" else os.path.join(siweb.OUT, "packs"), a.pack, "pack.json")))
    T = siweb.Terrain()
    out = {}
    print(f"{os.path.basename(run)} against {ref}\n  {'station':<14} " + " ".join(f"{f'<{b // 1000 if b >= 1000 else b}{'k' if b >= 1000 else ''}':>12}" for b in BANDS[1:]))
    for st in pack["stations"]:
        pa, pb = os.path.join(run, st["name"] + ".png"), os.path.join(ref, st["name"] + ".png")
        if not (os.path.exists(pa) and os.path.exists(pb)):
            continue
        dist = ground_distance(T, st["cam"], step=a.step)
        ca, la = lum(pa, a.step)
        cb, lb = lum(pb, a.step)
        rows = []
        for lo, hi in zip(BANDS[:-1], BANDS[1:]):
            m = (dist >= lo) & (dist < hi)
            if m.sum() < 50:
                rows.append(None)
                continue
            rows.append({"lo": lo, "hi": hi, "pixels": int(m.sum()) * a.step * a.step, "diff": float(np.abs(ca[m] - cb[m]).mean()), "lum_bias": float((la[m] - lb[m]).mean()),
                         "tone": float(np.abs(ca[m].mean(0) - cb[m].mean(0)).mean())})
        out[st["name"]] = rows
        print(f"  {st['name']:<14} " + " ".join(f"{'':>12}" if r is None else f"{r['diff']:5.1f} {r['lum_bias']:+6.1f}" for r in rows))
    os.makedirs(os.path.join(run, "compare"), exist_ok=True)
    json.dump({"against": ref, "bands": BANDS, "stations": out}, open(os.path.join(run, "compare", "bands.json"), "w"), indent=1)
    print("  (per band: mean |difference| in 8-bit levels, then the signed mean of luminance: + = brighter than the other)")


if __name__ == "__main__":
    main()
