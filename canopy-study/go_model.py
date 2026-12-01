"""The geometric-optical canopy model (Li and Strahler 1992; kernel form Wanner, Li, Strahler 1995)
and a brute-force check of it.

A stand of crowns is a Boolean model: spheroids of horizontal radius r and vertical radius b with
their centres at height h, scattered at lambda per square metre. Seen from direction v and lit
from direction s, a pixel holding many of them is four things in fixed proportions:

    k_c  sunlit crown      k_t  shaded crown      k_g  sunlit ground      k_z  shaded ground

`proportions()` is the closed form (numpy; canopy_go.wgsl is the same function in WGSL, and
go_wgsl_check.py compares the two). `monte_carlo()` counts the same four by casting rays at
randomly placed spheroids: the check of the closed form, including the parts the literature gives
only as approximations (the overlap O and the sunlit crown).

    python go_model.py           the closed form against the Monte Carlo over a sweep; writes
                                 results/go_vs_montecarlo.json and prints the table
"""
import numpy as np

import siweb

PI = np.pi


def primed(theta, b_over_r):
    """The zenith angle after stretching the spheroid to a sphere: tan t' = (b / r) tan t."""
    return np.arctan(b_over_r * np.tan(np.minimum(theta, np.radians(89.0))))


def overlap(ti, tv, phi, h_over_b):
    """O: the overlap of the view shadow and the sun shadow of one crown on the ground, in units
    of pi r^2 (primed angles). Verified against Montero et al. 2024, eqs. 3 to 5."""
    si, sv = 1 / np.cos(ti), 1 / np.cos(tv)
    tni, tnv = np.tan(ti), np.tan(tv)
    D = np.sqrt(np.maximum(tni**2 + tnv**2 - 2 * tni * tnv * np.cos(phi), 0.0))
    cost = np.clip(h_over_b * np.sqrt(D**2 + (tni * tnv * np.sin(phi)) ** 2) / (si + sv), -1.0, 1.0)
    t = np.arccos(cost)
    return (t - np.sin(t) * cost) * (si + sv) / PI


def proportions(lam, r, b, h, theta_s, theta_v, phi, crown="dense"):
    """(k_c, k_t, k_g, k_z) for crowns of one kind. Angles in radians: sun zenith, view zenith,
    azimuth between the direction to the sun and the direction to the viewer (0 = the hotspot
    side). `crown`: how the sunlit share of the visible crown is taken,
      "dense"   Li-dense (Wanner et al. 1995): of everything that is not sunlit ground,
                (1 + cos xi') / 2 x sec v' / (sec s' + sec v' - O) is sunlit crown;
      "sparse"  no shading of crown by crown: every visible crown shows (1 + cos xi') / 2 lit."""
    ti, tv = primed(theta_s, b / r), primed(theta_v, b / r)
    si, sv = 1 / np.cos(ti), 1 / np.cos(tv)
    A = lam * PI * r * r
    O = overlap(ti, tv, phi, h / b)
    k_g = np.exp(-A * (si + sv - O))          # ground both seen and sunlit
    gap_v = np.exp(-A * sv)                   # ground seen
    cosxi = np.cos(ti) * np.cos(tv) + np.sin(ti) * np.sin(tv) * np.cos(phi)
    lit_face = 0.5 * (1 + cosxi)
    if crown == "sparse":
        k_c = (1 - gap_v) * lit_face
    else:
        k_c = (1 - k_g) * lit_face * sv / (si + sv - O)
    k_c = np.minimum(k_c, 1 - gap_v)
    return k_c, (1 - gap_v) - k_c, k_g, gap_v - k_g


def monte_carlo(lam, r, b, h, theta_s, theta_v, phi, rays=40000, seed=0, positions=None, half=None):
    """The four proportions by counting: view rays through a horizontal window at random points,
    against spheroids placed at random (or at `positions`, an (n, 2) array, for a stand that is
    not random). A ray that meets a crown is sunlit when the sun's ray from the hit point meets
    no crown (its own included); one that reaches the ground likewise."""
    rng = np.random.default_rng(seed)
    reach = (h + b) * max(np.tan(theta_s), np.tan(theta_v)) + 2 * r
    if positions is None:
        half = 60.0 if half is None else half
        big = half + reach
        n = rng.poisson(lam * (2 * big) ** 2)
        c = rng.uniform(-big, big, size=(n, 2))
    else:
        c = np.asarray(positions, float)
    k = r / b                                  # stretch y so the spheroid is a sphere of radius r
    cs = np.stack([c[:, 0], np.full(len(c), h * k), c[:, 1]], 1)
    v = np.array([np.sin(theta_v), np.cos(theta_v), 0.0])
    s = np.array([np.sin(theta_s) * np.cos(phi), np.cos(theta_s), np.sin(theta_s) * np.sin(phi)])

    def stretch(d):
        e = d * np.array([1, k, 1])
        return e / np.linalg.norm(e)

    vs, ss = stretch(v), stretch(s)
    g = np.zeros((rays, 3))
    g[:, 0] = rng.uniform(-half, half, rays)
    g[:, 2] = rng.uniform(-half, half, rays)
    counts = np.zeros(4)
    for a0 in range(0, rays, 2000):
        o = g[a0 : a0 + 2000]
        # the view ray, traced from the ground point up towards the viewer: the crown met last
        # (farthest along) is the one the viewer sees
        oc = o[:, None, :] - cs[None, :, :]
        bq = oc @ vs
        cq = (oc * oc).sum(-1) - r * r
        disc = bq * bq - cq
        t_far = np.where(disc > 0, -bq + np.sqrt(np.maximum(disc, 0)), -np.inf)
        t_far = np.where(t_far > 0, t_far, -np.inf)
        best = t_far.max(1)
        seen_crown = best > 0
        p = np.where(seen_crown[:, None], o + vs * np.where(seen_crown, best, 0)[:, None], o)
        # the sun's ray from that point (pushed off the surface)
        p2 = p + ss * 1e-4 * r
        oc = p2[:, None, :] - cs[None, :, :]
        bq = oc @ ss
        cq = (oc * oc).sum(-1) - r * r
        disc = bq * bq - cq
        hit = (disc > 0) & ((-bq + np.sqrt(np.maximum(disc, 0))) > 0) & ((cq > 0) | True)
        # (a point just inside its own sphere on the shaded side also counts as blocked)
        shaded = hit.any(1)
        counts[0] += (seen_crown & ~shaded).sum()
        counts[1] += (seen_crown & shaded).sum()
        counts[2] += (~seen_crown & ~shaded).sum()
        counts[3] += (~seen_crown & shaded).sum()
    return counts / rays


def main():
    rows = []
    cases = [(0.005, 3.0, 4.0, 12.0), (0.02, 3.0, 4.0, 12.0), (0.02, 2.2, 2.7, 9.5), (0.016, 4.8, 4.0, 12.2), (0.04, 3.0, 4.0, 12.0)]
    print(f"{'lam':>6} {'r':>4} {'b':>4} {'h':>5} {'sun':>4} {'view':>5} {'az':>4} | {'count kc kt kg kz':^27} | {'dense kc kt kg kz':^27} | sparse kc")
    err = {"k_g": [], "k_c_dense": [], "k_c_sparse": [], "gap_v": []}
    for lam, r, b, h in cases:
        for ts in (30.0, 52.0, 70.0):
            for tv, az in ((0, 0), (30, 0), (52, 0), (70, 0), (30, 90), (60, 90), (30, 180), (52, 180), (70, 180)):
                a = [np.radians(ts), np.radians(tv), np.radians(az)]
                mc = monte_carlo(lam, r, b, h, *a, rays=30000, seed=7)
                d = proportions(lam, r, b, h, *a, crown="dense")
                sp = proportions(lam, r, b, h, *a, crown="sparse")
                rows.append({"lam": lam, "r": r, "b": b, "h": h, "sun_zenith": ts, "view_zenith": tv, "azimuth": az, "count": mc.tolist(), "dense": [float(x) for x in d], "sparse": [float(x) for x in sp]})
                err["k_g"].append(d[2] - mc[2])
                err["gap_v"].append((d[2] + d[3]) - (mc[2] + mc[3]))
                err["k_c_dense"].append(d[0] - mc[0])
                err["k_c_sparse"].append(sp[0] - mc[0])
                print(f"{lam:6.3f} {r:4.1f} {b:4.1f} {h:5.1f} {ts:4.0f} {tv:5.0f} {az:4.0f} | " + " ".join(f"{x:6.3f}" for x in mc) + " | " + " ".join(f"{float(x):6.3f}" for x in d) + f" | {float(sp[0]):6.3f}")
    summary = {k: {"mean_abs": float(np.mean(np.abs(v))), "worst": float(np.max(np.abs(v))), "bias": float(np.mean(v))} for k, v in err.items()}
    print("\nclosed form minus count, over", len(rows), "cases (share of the pixel):")
    for k, v in summary.items():
        print(f"  {k:<11} mean |error| {v['mean_abs']:.4f}   worst {v['worst']:.4f}   bias {v['bias']:+.4f}")
    siweb.save_json("go_vs_montecarlo.json", {"rows": rows, "summary": summary})


if __name__ == "__main__":
    main()
