"""Compare a run's captures with the reference pictures: numbers and side-by-side images.

    python tools/compare.py results/baseline_4m
        against the desktop reference of the run's pack and scene (reference/<pack>/<scene>)
    python tools/compare.py results/mytechnique_4m --against results/baseline_4m
        against another run's captures (for a change that must not alter the picture at all)
    python tools/compare.py results/baseline_1m_debug3 --reference reference/temperate8/1m/debug3

Per station it writes <run>/compare/<station>.png (reference | capture | their difference x4)
and prints, and stores in <run>/compare/compare.json:

  diff    mean absolute difference of the two pictures, in 8-bit levels (0 = identical,
          255 = black against white), over all pixels and the three colour channels.
          THE number to put in web/RESULTS.md ("picture difference").
  tone    the same after shrinking both pictures 16x: the difference in overall light and
          colour, without the detail. diff well above tone = structure differs (shapes, edges,
          noise); diff ~ tone = the lighting differs.
  ssim    structural similarity of the luminance (1 = identical), 8 x 8 windows.
  psnr    peak signal to noise ratio, dB (higher = closer; infinite for identical pictures).

The run's "picture difference" is the mean of the stations' diff.
"""
import argparse
import json
import math
import os
import sys

import numpy as np
from PIL import Image, ImageDraw

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def load(path):
    return np.asarray(Image.open(path).convert("RGB"), dtype=np.float32)


def shrink(a, k):
    h, w = a.shape[0] // k * k, a.shape[1] // k * k
    return a[:h, :w].reshape(h // k, k, w // k, k, -1).mean(axis=(1, 3))


def ssim(a, b, win=8):
    """Mean SSIM of two luminance images (0..255) over non-overlapping win x win blocks."""
    c1, c2 = (0.01 * 255) ** 2, (0.03 * 255) ** 2
    h, w = a.shape[0] // win * win, a.shape[1] // win * win
    blocks = lambda x: x[:h, :w].reshape(h // win, win, w // win, win).transpose(0, 2, 1, 3).reshape(h // win, w // win, win * win)
    x, y = blocks(a), blocks(b)
    mx, my = x.mean(-1), y.mean(-1)
    vx, vy = x.var(-1), y.var(-1)
    cov = ((x - mx[..., None]) * (y - my[..., None])).mean(-1)
    return float((((2 * mx * my + c1) * (2 * cov + c2)) / ((mx * mx + my * my + c1) * (vx + vy + c2))).mean())


def metrics(ref, cap):
    d = np.abs(ref - cap)
    mse = float(((ref - cap) ** 2).mean())
    lum = lambda x: x @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
    return {
        "diff": float(d.mean()),
        "tone": float(np.abs(shrink(ref, 16) - shrink(cap, 16)).mean()),
        "ssim": ssim(lum(ref), lum(cap)),
        "psnr": float("inf") if mse == 0 else 10 * math.log10(255.0 ** 2 / mse),
        "max": float(d.max()),
    }


def side_by_side(ref, cap, labels, path):
    h, w = ref.shape[:2]
    half = lambda x: Image.fromarray(np.clip(x, 0, 255).astype(np.uint8)).resize((w // 2, h // 2), Image.LANCZOS)
    panels = [half(ref), half(cap), half(np.abs(ref - cap) * 4.0)]
    out = Image.new("RGB", (w // 2 * 3 + 8, h // 2 + 26), (16, 18, 20))
    draw = ImageDraw.Draw(out)
    for k, (p, text) in enumerate(zip(panels, labels)):
        x = k * (w // 2 + 4)
        out.paste(p, (x, 26))
        draw.text((x + 6, 7), text, fill=(232, 234, 236))
    out.save(path)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("run", help="a results folder (results/<run>)")
    ap.add_argument("--reference", default="", help="folder of reference pictures (default: reference/<pack>/<scene> of the run)")
    ap.add_argument("--against", default="", help="another run's folder to compare with instead")
    ap.add_argument("--quiet", action="store_true")
    a = ap.parse_args()
    run_dir = os.path.abspath(a.run)
    res_path = os.path.join(run_dir, "results.json")
    res = json.load(open(res_path)) if os.path.exists(res_path) else {}
    if a.against:
        ref_dir, what = os.path.abspath(a.against), f"run {os.path.basename(os.path.abspath(a.against))}"
    elif a.reference:
        ref_dir, what = os.path.abspath(a.reference), "reference"
    else:
        if not res:
            sys.exit("no results.json in the run folder: say --reference or --against")
        ref_dir, what = os.path.join(WEB, "reference", res["pack"], res["scene"]), "desktop reference"
    if not os.path.isdir(ref_dir):
        sys.exit(f"no reference pictures in {ref_dir} (python tools/reference.py capture --scene ...)")
    out_dir = os.path.join(run_dir, "compare")
    os.makedirs(out_dir, exist_ok=True)

    names = sorted(f[:-4] for f in os.listdir(run_dir) if f.endswith(".png") and os.path.exists(os.path.join(ref_dir, f)))
    if not names:
        sys.exit(f"no capture in {run_dir} has a picture of the same name in {ref_dir}")
    rows = {}
    for n in names:
        ref, cap = load(os.path.join(ref_dir, n + ".png")), load(os.path.join(run_dir, n + ".png"))
        if ref.shape != cap.shape:
            sys.exit(f"{n}: the pictures differ in size ({ref.shape[1]}x{ref.shape[0]} and {cap.shape[1]}x{cap.shape[0]})")
        m = metrics(ref, cap)
        rows[n] = m
        side_by_side(ref, cap, [f"{what}: {n}", f"{os.path.basename(run_dir)}: {n}", f"difference x4   diff {m['diff']:.2f}  tone {m['tone']:.2f}  ssim {m['ssim']:.3f}"], os.path.join(out_dir, n + ".png"))
    mean = {k: float(np.mean([r[k] for r in rows.values()])) for k in ("diff", "tone", "ssim")}
    out = {"run": os.path.basename(run_dir), "against": ref_dir, "stations": rows, "mean": mean, "picture_difference": mean["diff"]}
    json.dump(out, open(os.path.join(out_dir, "compare.json"), "w"), indent=1)
    if not a.quiet:
        print(f"{os.path.basename(run_dir)} against {what} ({ref_dir})")
        print(f"  {'station':<10} {'diff':>7} {'tone':>7} {'ssim':>7} {'psnr':>7}")
        for n, m in rows.items():
            print(f"  {n:<10} {m['diff']:7.2f} {m['tone']:7.2f} {m['ssim']:7.3f} {m['psnr']:7.2f}")
        print(f"  {'mean':<10} {mean['diff']:7.2f} {mean['tone']:7.2f} {mean['ssim']:7.3f}")
        print(f"picture difference: {mean['diff']:.2f}   (side-by-side pictures in {out_dir})")


if __name__ == "__main__":
    main()
