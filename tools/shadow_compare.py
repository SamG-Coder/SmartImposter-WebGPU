"""Compare a run's shadow term (debug view 5) with the desktop's, by what the pixel is.

    python tools/shadow_compare.py results/<run> [--reference reference/temperate8/1m/debug5]
                                   [--classes results/<run of the same technique with --debug 1>]
                                   [--ref-classes reference/temperate8/1m/debug1]

tools/compare.py gives one number over the whole picture, sky included. A shadow term differs
from the desktop's for three reasons that number mixes: the shadow itself, what the pixel shows
(the baseline's quads against the desktop's march and near meshes), and how the picture was
sampled (the desktop renders 1281 x 720 and DLSS Ray Reconstruction makes 1920 x 1080 of 64
frames; the browser shows one sample per pixel). So, per station:

  all      mean absolute difference over the pixels that are not sky in either picture (levels)
  ground   the same over pixels that are terrain in both pictures: the same surface in both
           renderers, so this is the shadow alone
  plants   over pixels that are an impostor in both
  ...8     the same after both pictures were averaged over 8 x 8 pixel blocks (blocks wholly of
           that class): the difference that is left when pixel-scale sampling is taken out
  bias     mean of the run minus mean of the reference over those pixels: lighter or darker

The class pictures are the LOD view (debug 1): terrain grey, impostors red, meshes green, sky
blue. Without them only `all` is given.
"""
import argparse
import json
import os
import sys

import numpy as np
from PIL import Image

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SKY, GROUND, IMPOSTOR, MESH, OTHER = 0, 1, 2, 3, 4


def load(path):
    return np.asarray(Image.open(path).convert("RGB"), dtype=np.float32)


def classes(img):
    r, g, b = img[..., 0], img[..., 1], img[..., 2]
    mx, mn = img.max(-1), img.min(-1)
    out = np.full(r.shape, OTHER, dtype=np.uint8)
    out[(mx - mn) < 0.10 * mx + 4] = GROUND
    out[(r > 1.6 * g) & (r > 1.6 * b)] = IMPOSTOR
    out[(g > 1.4 * r) & (g > 1.3 * b)] = MESH
    out[(np.abs(img - np.array([89.0, 115.0, 153.0], dtype=np.float32)).max(-1) < 10)] = SKY
    return out


def sky_of(img):
    return np.abs(img - np.array([89.0, 115.0, 153.0], dtype=np.float32)).max(-1) < 10


def blocks(x, k=8):
    h, w = x.shape[0] // k * k, x.shape[1] // k * k
    return x[:h, :w].reshape(h // k, k, w // k, k).mean(axis=(1, 3))


def measure(ref, cap, mask):
    """diff, bias over the mask; diff8, bias8 over 8 x 8 blocks wholly inside it."""
    n = int(mask.sum())
    if n < 2000:
        return None
    d = cap - ref
    whole = blocks(mask.astype(np.float32)) > 0.999
    out = {"pixels": n, "diff": float(np.abs(d[mask]).mean()), "bias": float(d[mask].mean()), "ref_mean": float(ref[mask].mean()), "run_mean": float(cap[mask].mean())}
    if whole.sum() >= 50:
        d8 = blocks(cap) - blocks(ref)
        out["diff8"] = float(np.abs(d8[whole]).mean())
        out["blocks"] = int(whole.sum())
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("run")
    ap.add_argument("--reference", default="")
    ap.add_argument("--classes", default="", help="the run's class pictures (a --debug 1 run of the same technique and scene)")
    ap.add_argument("--ref-classes", default="", help="the reference's class pictures (default: <reference>/../debug1)")
    ap.add_argument("--quiet", action="store_true")
    a = ap.parse_args()
    run_dir = os.path.abspath(a.run)
    res_path = os.path.join(run_dir, "results.json")
    res = json.load(open(res_path)) if os.path.exists(res_path) else {}
    ref_dir = os.path.abspath(a.reference) if a.reference else os.path.join(WEB, "reference", res["pack"], res["scene"], "debug5")
    ref_cls = os.path.abspath(a.ref_classes) if a.ref_classes else os.path.join(os.path.dirname(ref_dir), "debug1")
    run_cls = os.path.abspath(a.classes) if a.classes else ""
    names = sorted(f[:-4] for f in os.listdir(run_dir) if f.endswith(".png") and os.path.exists(os.path.join(ref_dir, f)))
    if not names:
        sys.exit(f"no capture in {run_dir} has a picture of the same name in {ref_dir}")
    rows = {}
    for n in names:
        ref3, cap3 = load(os.path.join(ref_dir, n + ".png")), load(os.path.join(run_dir, n + ".png"))
        not_sky = ~sky_of(ref3) & ~sky_of(cap3)
        ref, cap = ref3.mean(-1), cap3.mean(-1)
        row = {"all": measure(ref, cap, not_sky)}
        have = [os.path.exists(os.path.join(d, n + ".png")) for d in (ref_cls, run_cls) if d]
        if run_cls and all(have) and len(have) == 2:
            rc, cc = classes(load(os.path.join(ref_cls, n + ".png"))), classes(load(os.path.join(run_cls, n + ".png")))
            row["ground"] = measure(ref, cap, (rc == GROUND) & (cc == GROUND) & not_sky)
            row["plants"] = measure(ref, cap, (rc == IMPOSTOR) & (cc == IMPOSTOR) & not_sky)
            row["share_ground"] = float(((rc == GROUND) & (cc == GROUND)).mean())
            row["share_plants"] = float(((rc == IMPOSTOR) & (cc == IMPOSTOR)).mean())
            row["share_ref_mesh"] = float((rc == MESH).mean())
        rows[n] = row
    mean = {}
    for cls in ("all", "ground", "plants"):
        for key in ("diff", "diff8", "bias"):
            v = [r[cls][key] for r in rows.values() if r.get(cls) and key in r[cls]]
            if v:
                mean[f"{cls}_{key}"] = float(np.mean(v))
    out = {"run": os.path.basename(run_dir), "against": ref_dir, "stations": rows, "mean": mean}
    os.makedirs(os.path.join(run_dir, "compare"), exist_ok=True)
    json.dump(out, open(os.path.join(run_dir, "compare", "shadow_compare.json"), "w"), indent=1)
    if not a.quiet:
        print(f"{os.path.basename(run_dir)} against {ref_dir}")
        f = lambda m, k: "    n/a" if not m or k not in m else f"{m[k]:7.2f}"
        print(f"  {'station':<8} {'all':>7} {'all8':>7} {'bias':>7} | {'ground':>7} {'grnd8':>7} {'bias':>7} | {'plants':>7} {'plnt8':>7} {'bias':>7}")
        for n, r in rows.items():
            print(f"  {n:<8} {f(r['all'], 'diff')} {f(r['all'], 'diff8')} {f(r['all'], 'bias')} | {f(r.get('ground'), 'diff')} {f(r.get('ground'), 'diff8')} {f(r.get('ground'), 'bias')} | {f(r.get('plants'), 'diff')} {f(r.get('plants'), 'diff8')} {f(r.get('plants'), 'bias')}")
        g = lambda k: "    n/a" if k not in mean else f"{mean[k]:7.2f}"
        print(f"  {'mean':<8} {g('all_diff')} {g('all_diff8')} {g('all_bias')} | {g('ground_diff')} {g('ground_diff8')} {g('ground_bias')} | {g('plants_diff')} {g('plants_diff8')} {g('plants_bias')}")


if __name__ == "__main__":
    main()
