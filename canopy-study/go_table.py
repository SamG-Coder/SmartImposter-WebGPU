"""The sunlit share of the visible crown in a stand of crowns, tabulated by counting.

The closed forms for it in the kernel literature (Li-sparse: every visible crown shows
(1 + cos xi') / 2 lit; Li-dense) are off by up to half the pixel against a direct count
(go_model.py): at a slanting view a stand shows mostly the tops of its crowns, which are lit,
and at a low sun crowns shade each other. After stretching the spheroids to spheres the problem
has one number besides the three angles, the crown cover index A = lambda pi r^2, so the answer
is a four-dimensional table that holds for every crown size and shape:

    lit(A, sun zenith', view zenith', azimuth)  =  k_c / (k_c + k_t)

    python go_table.py [--rays 8000]

Writes results/go_lit_table.json and ../harness/src/techniques/t5_canopy_golit.bin:
  "SIGL", u32 version 1, u32 NA, u32 NS, u32 NV, u32 NP, f32[NA] cover index, f32[NS] sun zenith'
  (rad), f32[NV] view zenith' (rad), f32[NP] azimuth (rad), f32[NA][NS][NV][NP] lit share.
"""
import argparse
import os
import struct
import time

import numpy as np

import siweb

COVER = np.array([0.05, 0.25, 0.5, 0.9, 1.4, 2.2, 3.5])
SUN = np.radians([5.0, 20.0, 35.0, 50.0, 65.0, 80.0])
VIEW = np.radians([0.0, 15.0, 30.0, 45.0, 60.0, 72.0, 82.0, 88.0])
AZ = np.radians([0.0, 20.0, 45.0, 90.0, 135.0, 180.0])


def lit_share(cs, half, ts, tv, phi, rays, rng):
    """Unit spheres with centres `cs` (n, 3) at height 1. Of the view rays that meet a sphere,
    the share whose hit point sees the sun."""
    v = np.array([np.sin(tv), np.cos(tv), 0.0])
    s = np.array([np.sin(ts) * np.cos(phi), np.cos(ts), np.sin(ts) * np.sin(phi)])
    # aim the view rays at points of the plane through the centres, inside the window
    g = np.zeros((rays, 3))
    g[:, 0] = rng.uniform(-half, half, rays)
    g[:, 1] = 1.0
    g[:, 2] = rng.uniform(-half, half, rays)
    lit = seen = 0
    for a0 in range(0, rays, 1000):
        o = g[a0 : a0 + 1000]
        oc = o[:, None, :] - cs[None, :, :]
        bq = oc @ v
        disc = bq * bq - ((oc * oc).sum(-1) - 1.0)
        t_far = np.where(disc > 0, -bq + np.sqrt(np.maximum(disc, 0)), -np.inf)
        best = t_far.max(1)  # (the line through the point, both ways: the sphere met last going up)
        hit = np.isfinite(best)
        p = o[hit] + v * best[hit, None] + s * 1e-4
        oc = p[:, None, :] - cs[None, :, :]
        bq = oc @ s
        disc = bq * bq - ((oc * oc).sum(-1) - 1.0)
        blocked = ((disc > 0) & ((-bq + np.sqrt(np.maximum(disc, 0))) > 0)).any(1)
        seen += hit.sum()
        lit += (~blocked).sum()
    return lit / max(seen, 1), seen / rays


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--rays", type=int, default=8000)
    a = ap.parse_args()
    rng = np.random.default_rng(11)
    tab = np.zeros((len(COVER), len(SUN), len(VIEW), len(AZ)))
    seen = np.zeros_like(tab)
    t0 = time.time()
    half = 22.0
    reach = 2.0 * np.tan(VIEW.max()) + 2.0
    reach = min(reach, 40.0)  # (beyond this a sphere blocks rays that have left the layer anyway)
    for ia, A in enumerate(COVER):
        big = half + reach
        n = rng.poisson(A / np.pi * (2 * big) ** 2)
        cs = np.stack([rng.uniform(-big, big, n), np.ones(n), rng.uniform(-big, big, n)], 1)
        for isun, ts in enumerate(SUN):
            for iv, tv in enumerate(VIEW):
                for ip, phi in enumerate(AZ):
                    if iv == 0 and ip > 0:
                        tab[ia, isun, iv, ip], seen[ia, isun, iv, ip] = tab[ia, isun, iv, 0], seen[ia, isun, iv, 0]
                        continue
                    tab[ia, isun, iv, ip], seen[ia, isun, iv, ip] = lit_share(cs, half, ts, tv, phi, a.rays, rng)
        print(f"cover index {A:4.2f}: {n} spheres, {time.time() - t0:.0f} s; lit share at view 0 / 60 / 82 deg, sun 35 deg, azimuth 180: "
              + " ".join(f"{tab[ia, 2, k, 5]:.3f}" for k in (0, 4, 6)), flush=True)
    siweb.save_json("go_lit_table.json", {"cover": COVER.tolist(), "sun": SUN.tolist(), "view": VIEW.tolist(), "azimuth": AZ.tolist(), "lit": tab.tolist(), "seen": seen.tolist(), "rays": a.rays})
    blob = b"SIGL" + struct.pack("<5I", 1, len(COVER), len(SUN), len(VIEW), len(AZ))
    blob += COVER.astype("<f4").tobytes() + SUN.astype("<f4").tobytes() + VIEW.astype("<f4").tobytes() + AZ.astype("<f4").tobytes() + tab.astype("<f4").tobytes()
    path = os.path.join(siweb.WEB, "harness", "src", "techniques", "t5_canopy_golit.bin")
    open(path, "wb").write(blob)
    print("wrote", path, len(blob), "bytes")


if __name__ == "__main__":
    main()
