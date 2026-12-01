"""Compare captures where the far field is, and read a run's frame-to-frame metric.

    python tools/far_compare.py RUN --mask MASKRUN [--against OTHER | --reference DIR]
        Per station, over the pixels the far field drew (MASKRUN: a run with `mask:1` and
        `--debug 3`, whose capture is white where a far tree won the pixel, grey where it did in
        some of the averaged frames): the share of the picture, the mean absolute difference
        weighted by the mask ("diff far"), the mean absolute difference of the means of the
        16 x 16 blocks the far field mostly drew ("tone far": coverage and colour without the
        noise of single pixels) with both pictures' mean colour over those blocks, and their
        local contrast (standard deviation in 4 x 4 blocks). Default reference: the desktop's
        pictures of the run's scene.

    python tools/far_compare.py RUN --metric
        results/RUN/far_metric.json (a run with `metric:1`): the mean change of displayed
        luminance from frame to frame, in 8-bit levels, with the camera still and along the
        camera path, over far-field pixels and over all pixels.

Writes far-results/RUN.<what>.json and prints a table.
"""
import argparse
import json
import os
import sys

import numpy as np
from PIL import Image

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def load(path):
    return np.asarray(Image.open(path).convert("RGB"), dtype=np.float32)


def blocks_std(a, w, k=4):
    """Mean standard deviation of luminance within k x k blocks, weighted by the blocks' mask."""
    lum = a @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
    h, wd = lum.shape[0] // k * k, lum.shape[1] // k * k
    b = lum[:h, :wd].reshape(h // k, k, wd // k, k).transpose(0, 2, 1, 3).reshape(h // k, wd // k, k * k)
    m = w[:h, :wd].reshape(h // k, k, wd // k, k).transpose(0, 2, 1, 3).reshape(h // k, wd // k, k * k).min(-1)
    return float((b.std(-1) * m).sum() / max(m.sum(), 1e-6))


def masked(a):
    run = os.path.join(WEB, "results", a.run)
    mask_dir = os.path.join(WEB, "results", a.mask)
    res = json.load(open(os.path.join(run, "results.json")))
    if a.against:
        ref_dir, what = os.path.join(WEB, "results", a.against), a.against
    elif a.reference:
        ref_dir, what = os.path.abspath(a.reference), "reference"
    else:
        ref_dir, what = os.path.join(WEB, "reference", res["pack"], res["scene"]), "desktop reference"
    rows = {}
    for f in sorted(os.listdir(run)):
        n = f[:-4]
        if not f.endswith(".png") or not os.path.exists(os.path.join(ref_dir, f)) or not os.path.exists(os.path.join(mask_dir, f)):
            continue
        cap, ref = load(os.path.join(run, f)), load(os.path.join(ref_dir, f))
        w = load(os.path.join(mask_dir, f))[..., 0] / 255.0
        tot = max(float(w.sum()), 1e-6)
        d = np.abs(cap - ref)
        # 16 x 16 blocks that are mostly far field: the two pictures' block means there, which
        # holds coverage and colour and leaves out the noise of single pixels
        k = 16
        hh, ww = cap.shape[0] // k * k, cap.shape[1] // k * k
        blk = lambda x: x[:hh, :ww].reshape(hh // k, k, ww // k, k, -1).mean(axis=(1, 3))
        wb = blk(w[..., None])[..., 0]
        sel = wb > a.block_share
        cb, rb = blk(cap), blk(ref)
        rows[n] = {
            "blocks": int(sel.sum()),
            "tone_far": float(np.abs(cb - rb)[sel].mean()) if sel.any() else None,
            "block_mean_capture": cb[sel].mean(0).tolist() if sel.any() else None,
            "block_mean_reference": rb[sel].mean(0).tolist() if sel.any() else None,
            "far_share": float(w.mean()),
            "diff_far": float((d.mean(-1) * w).sum() / tot),
            "diff_all": float(d.mean()),
            "mean_capture": [float((cap[..., c] * w).sum() / tot) for c in range(3)],
            "mean_reference": [float((ref[..., c] * w).sum() / tot) for c in range(3)],
            "contrast_capture": blocks_std(cap, w),
            "contrast_reference": blocks_std(ref, w),
        }
    out = {"run": a.run, "mask": a.mask, "against": what, "stations": rows}
    tag = "far_vs_" + ("run_" + a.against if a.against else "reference")
    json.dump(out, open(os.path.join(WEB, "far-results", f"{a.run}.{tag}.json"), "w"), indent=1)
    print(f"{a.run} against {what}, where the far field is ({a.mask})")
    print(f"  {'station':<8} {'share':>6} {'diff far':>9} {'diff all':>9} {'tone far':>9}  {'capture rgb':>17}  {'reference rgb':>17}  {'contrast c/r':>13}")
    for n, r in rows.items():
        mc, mr = r["block_mean_capture"] or r["mean_capture"], r["block_mean_reference"] or r["mean_reference"]
        tf = "      n/a" if r["tone_far"] is None else f"{r['tone_far']:9.2f}"
        print(f"  {n:<8} {r['far_share'] * 100:5.1f}% {r['diff_far']:9.2f} {r['diff_all']:9.2f} {tf}  {mc[0]:5.1f} {mc[1]:5.1f} {mc[2]:5.1f}  {mr[0]:5.1f} {mr[1]:5.1f} {mr[2]:5.1f}  {r['contrast_capture']:6.2f}/{r['contrast_reference']:5.2f}")
    return out


def metric(a):
    path = os.path.join(WEB, "results", a.run, "far_metric.json")
    log = sorted(json.load(open(path)))
    still_far, still_all, move_far, move_all = [], [], [], []
    prev_still = 1
    for frame, still, fs, fc, s, c in log:
        lv = lambda x, n: x / max(n, 1) / 65535.0 * 255.0
        if still > 0:
            if fc > 0:
                still_far.append(lv(fs, fc))
            still_all.append(lv(s, c))
        elif prev_still == 0:
            # (a moving frame after a moving frame: not the jump to a new station)
            if fc > 0:
                move_far.append(lv(fs, fc))
            move_all.append(lv(s, c))
        prev_still = still
    m = lambda v: float(np.mean(v)) if v else None
    out = {"run": a.run, "frames_logged": len(log), "still": {"far": m(still_far), "all": m(still_all), "frames": len(still_all)}, "moving": {"far": m(move_far), "all": m(move_all), "frames": len(move_all)}}
    json.dump(out, open(os.path.join(WEB, "far-results", f"{a.run}.metric.json"), "w"), indent=1)
    f = lambda v: "  n/a" if v is None else f"{v:6.3f}"
    print(f"{a.run}: change of displayed luminance per frame, 8-bit levels")
    print(f"  camera still  ({out['still']['frames']:4d} frames): far field {f(out['still']['far'])}   all pixels {f(out['still']['all'])}")
    print(f"  camera moving ({out['moving']['frames']:4d} frames): far field {f(out['moving']['far'])}   all pixels {f(out['moving']['all'])}")
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("run")
    ap.add_argument("--mask", default="")
    ap.add_argument("--against", default="")
    ap.add_argument("--reference", default="")
    ap.add_argument("--metric", action="store_true")
    ap.add_argument("--block-share", type=float, default=0.5, help="a 16 x 16 block counts as far field when the far field drew this share of it")
    a = ap.parse_args()
    os.makedirs(os.path.join(WEB, "far-results"), exist_ok=True)
    if a.metric:
        metric(a)
    elif a.mask:
        masked(a)
    else:
        sys.exit("say --mask MASKRUN or --metric")


if __name__ == "__main__":
    main()
