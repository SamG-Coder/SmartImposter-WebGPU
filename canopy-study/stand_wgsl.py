"""The WGSL model (canopy_go.wgsl, through the technique) against the desktop's counts.

    python stand_wgsl.py <run>

<run> is a harness run of the flat-stand cameras (views.py pack stand_s35_38, then bench.py with
`--canopy thin-2_d0-0_d1-1_show-1 --debug 2`: no tree drawn, every ground pixel shows the model's
proportions as r = sunlit crown, g = shaded crown, b = sunlit ground, unexposed). Reads the same
square of ground that stand_measure.py counted and compares.
"""
import json
import os
import sys

import numpy as np
from PIL import Image

import siweb
import stand_measure as sm
import views


def main():
    run = os.path.abspath(sys.argv[1])
    res = json.load(open(os.path.join(run, "results.json")))
    counts = json.load(open(os.path.join(siweb.OUT, "stand_counts.json")))
    T = siweb.Terrain()
    rows = []
    for r in counts["rows"]:
        name = f"{r['stand']}_z{r['view_zenith']:02.0f}_a{r['rel_azimuth']:03d}"
        if r["set"] != res["pack"] or not os.path.exists(os.path.join(run, name + ".png")):
            continue
        spec = views.load_spec(r["set"])
        v = next(x for x in spec["views"] if x["name"].startswith(name + "_d"))
        cx, cz = views.STANDS[r["stand"]]
        st = counts["stands"][r["stand"]]
        gx, gz, c0 = st["plane"]
        cam = np.array(v["cam"][:3])
        rays = siweb.pixel_rays(v["cam"])
        t = (c0 - cam[1] + gx * (cam[0] - cx) + gz * (cam[2] - cz)) / (rays @ np.array([-gx, 1.0, -gz]))
        hit = cam + rays * t[..., None]
        inside = (t > 0) & (np.abs(hit[..., 0] - cx) < sm.INNER) & (np.abs(hit[..., 2] - cz) < sm.INNER)
        px = np.asarray(Image.open(os.path.join(run, name + ".png")).convert("RGB"), float)[inside] / 255.0
        k = px.mean(0)
        model = [float(k[0]), float(k[1]), float(k[2]), float(1 - k.sum())]
        rows.append({"view": name, "count": r["count"], "wgsl": model, "python_sparse": r["model_sparse"]})
    err = np.array([[w - c for w, c in zip(x["wgsl"], x["count"])] for x in rows])
    print(f"{'view':<22} {'desktop count kc kt kg kz':^29} | {'WGSL model kc kt kg kz':^29}")
    for x in rows:
        print(f"{x['view']:<22} " + " ".join(f"{v:6.3f}" for v in x["count"]) + "  | " + " ".join(f"{v:6.3f}" for v in x["wgsl"]))
    names = ["sunlit crown", "shaded crown", "sunlit ground", "shaded ground"]
    print("\nWGSL model minus desktop count (share of the pixel): mean |error|, worst, bias")
    summary = {}
    for i, n in enumerate(names):
        summary[n] = {"mean_abs": float(np.abs(err[:, i]).mean()), "worst": float(np.abs(err[:, i]).max()), "bias": float(err[:, i].mean())}
        print(f"  {n:<14} {summary[n]['mean_abs']:.3f}  {summary[n]['worst']:.3f}  {summary[n]['bias']:+.3f}")
    json.dump({"run": os.path.basename(run), "rows": rows, "summary": summary}, open(os.path.join(siweb.OUT, "stand_wgsl.json"), "w"), indent=1)


if __name__ == "__main__":
    main()
