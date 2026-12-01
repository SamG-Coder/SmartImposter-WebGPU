"""What one tree looks like from far away, measured from its baked impostor atlas.

    python crowns.py [--level 1] [--yaws 8]

Per tree variant of the pack:

  1. The covered area of the crown in each of the 144 baked views (sum of coverage x texel area).
  2. The SGGX fit: the symmetric 3 x 3 matrix S with  area(w)^2 = w^T S w  (Heitz et al. 2015: the
     projected area of a cloud of flakes), by linear least squares over the 144 views, and its
     error per view. Also the two-number fit that survives a random turn about the trunk:
     area(theta)^2 = (A_top cos theta)^2 + (A_side sin theta)^2, which is the spheroid of the
     geometric-optical model (pi r^2 = A_top, pi r b = A_side).
  3. The plain table: mean colour of the covered crown by view and sun direction, lit as the
     desktop lights an impostor texel (common.wgsl shade_plant) with the tree's own shadow taken
     from the baked view that faces the sun (impostor.rint's layered march along that view's axis).
     Averaged over turns about the trunk, so it is a function of view zenith, sun zenith and the
     azimuth between them.

Writes results/crowns.json (areas, fits, errors, spheroids) and the tables the web technique
embeds: ../harness/src/techniques/t5_canopy_tables.bin (layout in TABLE_DOC below).
"""
import argparse
import os
import struct

import numpy as np

import siweb

# the table's axes
VIEW_ZEN = np.radians(np.linspace(0.0, 87.5, 8))    # view zenith angle
SUN_ZEN = np.radians(np.linspace(10.0, 80.0, 6))    # sun zenith angle
REL_AZ = np.radians(np.linspace(0.0, 180.0, 7))     # azimuth between sun and viewer, 0 = sun behind the viewer

TABLE_DOC = """t5_canopy_tables.bin, little-endian:
  "SICT", u32 version 1, u32 variants (all of the pack, in its order), u32 NV view zeniths,
  u32 NS sun zeniths, u32 NA azimuths, f32[NV] view zenith (rad), f32[NS] sun zenith (rad),
  f32[NA] azimuth (rad); then per variant:
    f32[4]  a_top, a_side (m^2 at scale 1), crown centre height, crown half height (m at scale 1)
    f32[4]  spheroid r, b (the opaque spheroid of the same projected area), envelope r, b
    f32[NV][4]         per view zenith: covered area (m^2), ambient radiance rgb (ao applied)
    f32[NS][NV][NA][4] direct radiance rgb per unit of sun colour (self-shadowed), share lit
    f32[NS][NV][NA][4] the same for the diffuse-only debug view (debug 10), spare
"""

PI = np.pi
LAYER = 0.12
SUN_E = np.array([1.0, 0.92, 0.80])


def mean_tint():
    """The mean of shared.glsl treeTint over its seeds (h1, h2 uniform and independent)."""
    a, b = np.array([0.76, 1.0, 0.72]), np.array([1.25, 1.03, 0.55])
    return (a + b) / 2 * (0.64 + 1.26) / 2


class Variant:
    def __init__(self, pack, index, level):
        self.v = pack["variants"][index]
        self.index = index
        self.atlas = siweb.load_atlas(pack, index)
        self.n = self.atlas.grid
        self.level = min(level, self.atlas.mips - 1)
        self.centre = np.array(self.v["center"])
        self.R = self.v["radius"]
        self.ext = np.array(self.v["frame_half"])
        self.dirs = siweb.frame_dirs(self.n)  # [j, i]
        self.dc = self.atlas.image(2, self.level)
        self.alb = self.atlas.image(0, self.level)
        nrm = self.atlas.image(1, self.level)
        self.nrm = siweb.oct_decode(nrm * 2 - 1)
        vis = self.atlas.image(3, max(self.level - 1, 0))
        # (the visibility atlas is half the others' size: its level L goes with their level L + 1)
        if self.level == 0:
            vis = vis.repeat(2, 0).repeat(2, 1)[: self.dc.shape[0], : self.dc.shape[1]]
        self.vis = vis
        self.fh, self.fw = self.dc.shape[0] // self.n, self.dc.shape[1] // self.n
        self.texel_area = (2 * self.ext[0] / self.fw) * (2 * self.ext[1] / self.fh)
        self.trans = np.array(self.v["impostor_trans"])
        self.cls = {"grass": 1.0, "plant": 1.0, "rock": 2.0}.get(self.v["kind"], 0.0)

    def fr(self, img, i, j):
        return img[j * self.fh : (j + 1) * self.fh, i * self.fw : (i + 1) * self.fw]

    def areas(self):
        """Covered area (m^2) seen from each frame: [j, i]."""
        cov = self.dc[..., 1].reshape(self.n, self.fh, self.n, self.fw)
        return cov.sum(axis=(1, 3)) * self.texel_area

    def nearest(self, d):
        """The frame whose direction is nearest to unit vector d (upper hemisphere): (i, j)."""
        dd = np.array(d, float)
        dd[1] = max(dd[1], 0.0)
        k = int(np.argmax((self.dirs.reshape(-1, 3) @ dd)))
        return k % self.n, k // self.n

    def render(self, view, sun, bias_m, noise=0.0):
        """The crown seen from `view` (unit, tree space, towards the viewer) under the sun from
        `sun`: sums over the covered texels of the nearest baked view.
        Returns covered area, direct rgb (per unit sun colour), ambient rgb, diffuse-only direct,
        lit share (coverage-weighted mean of the sun's visibility)."""
        i, j = self.nearest(view)
        f = self.dirs[j, i]
        r, u = siweb.frame_basis(f)
        dc = self.fr(self.dc, i, j)
        cov = dc[..., 1]
        m = cov > 0.02
        if not m.any():
            return 0.0, np.zeros(3), np.zeros(3), np.zeros(3), 0.0
        ys, xs = np.nonzero(m)
        c = cov[m]
        uvx, uvy = (xs + 0.5) / self.fw, (ys + 0.5) / self.fh
        hgt = dc[..., 0][m] * 2 - 1
        q = (uvx - 0.5)[:, None] * 2 * self.ext[0] * r + (uvy - 0.5)[:, None] * 2 * self.ext[1] * u + (hgt * self.R)[:, None] * f

        # ---- the tree's own shadow: the baked view that faces the sun, marched along its axis
        si, sj = self.nearest(sun)
        fs = self.dirs[sj, si]
        rs, us = siweb.frame_basis(fs)
        qs = q + sun * bias_m
        su = qs @ rs / (2 * self.ext[0]) + 0.5
        sv = qs @ us / (2 * self.ext[1]) + 0.5
        sz = qs @ fs / self.R
        inside = (su >= 0) & (su < 1) & (sv >= 0) & (sv < 1)
        tx = np.clip((su * self.fw).astype(int), 0, self.fw - 1)
        ty = np.clip((sv * self.fh).astype(int), 0, self.fh - 1)
        sdc = self.fr(self.dc, si, sj)[ty, tx]
        sd, sc = sdc[:, 0] * 2 - 1, sdc[:, 1]
        # (impostor.rint: blocked when coverage > a threshold uniform in 0.03 .. 0.97; one test where
        # the ray enters the baked surface and one more per LAYER of depth under it)
        block = np.clip((sc - 0.03) / 0.94, 0.0, 1.0)
        layers = 1 + np.floor(np.maximum(sd - sz, 0.0) / LAYER)
        through = (1.0 - block) ** layers
        # The point comes from one baked view and is tested against another: the two surfaces
        # disagree by `noise` (r.m.s., in units of the plant's radius), so a point on the lit face
        # is under the other view's surface part of the time. That, not geometry, is why the
        # desktop's crowns are only about two thirds lit at the hotspot (REPORT.md).
        if noise > 0:
            from scipy.special import ndtr
            p_below = ndtr((sd - sz) / noise)
        else:
            p_below = (sz <= sd).astype(float)
        p_below = np.where(inside & (sc > 0.02), p_below, 0.0)
        sun_vis = 1.0 - p_below + p_below * through

        # ---- common.wgsl shade_plant
        a = self.fr(self.alb, i, j)[m]
        alb = a[:, :3] ** 2
        leafiness = np.clip((alb[:, 1] / np.maximum(alb[:, 0], 1e-4) - 0.85) / 0.15, 0, 1)
        leafiness = leafiness * leafiness * (3 - 2 * leafiness)
        if self.cls > 1.5:
            leafiness[:] = 0
        elif self.cls > 0.5:
            leafiness[:] = 1
        albedo = alb * (1 + (mean_tint() - 1) * leafiness[:, None])
        vis = self.fr(self.vis, i, j)[m]
        spread = np.clip(vis[:, 1], 0.2, 1.0)
        n_dir = self.fr(self.nrm, i, j)[m]
        d = -view
        flip = (n_dir @ d) > 0
        n_dir = np.where(flip[:, None], -n_dir, n_dir)
        foliage_only = self.cls > 0.5 and self.cls < 1.5
        n = n_dir if foliage_only else n_dir * spread[:, None]
        sky_vis = np.clip(vis[:, 0] + (2.0 / 3.0) * (vis[:, 2] - 0.5) * 3.0, 0, 1)
        ao = a[:, 3] * (0.7 + 0.3 * sky_vis)
        leaf = leafiness > 0.5
        trans = albedo * self.trans * leafiness[:, None]
        ndl = n @ sun
        ndl_dir = n_dir @ sun
        sh = np.where((ndl > 0) | leaf, sun_vis * (spread if foliage_only else 1.0), 0.0)
        diffuse = albedo / PI * (np.maximum(ndl, 0) * sh)[:, None]
        direct = diffuse.copy()
        h = sun - d
        v_dh = max(float(-d @ (h / np.linalg.norm(h))), 0.0)
        fres = 0.04 + 0.96 * (1 - v_dh) ** 5
        direct[leaf] += (trans * 2.0 / PI * (0.25 * (1 - ndl_dir) * sh)[:, None])[leaf]
        direct[leaf] += (1.05 * fres / (8 * PI)) * sh[leaf, None]
        sky_up, ground = np.array([0.13, 0.20, 0.36]), np.array([0.05, 0.06, 0.035])
        amb = ground + (sky_up - ground) * (n[:, 1] * 0.5 + 0.5)[:, None]
        ambient = albedo * amb * ao[:, None]
        w = c[:, None]
        area = c.sum() * self.texel_area
        return area, (direct * w).sum(0) / c.sum(), (ambient * w).sum(0) / c.sum(), (diffuse * w).sum(0) / c.sum(), float((sh * c).sum() / c.sum())

    def envelope(self):
        """The crown's spheroid from the views near the horizon: coverage-weighted centre height
        and vertical / horizontal extent (an ellipse's r.m.s. half-width is half its semi-axis)."""
        hs, bs, rs = [], [], []
        for j in range(self.n):
            for i in range(self.n):
                f = self.dirs[j, i]
                if f[1] > 0.2:
                    continue
                cov = self.fr(self.dc, i, j)[..., 1]
                if cov.sum() <= 0:
                    continue
                y = (np.arange(self.fh) + 0.5) / self.fh * 2 * self.ext[1] - self.ext[1] + self.centre[1]
                x = (np.arange(self.fw) + 0.5) / self.fw * 2 * self.ext[0] - self.ext[0]
                wy, wx = cov.sum(1), cov.sum(0)
                # (the crown only: above the lowest fifth of the covered height, where the trunk is)
                cy = (wy * y).sum() / wy.sum()
                hs.append(cy)
                bs.append(2 * np.sqrt((wy * (y - cy) ** 2).sum() / wy.sum()))
                cx = (wx * x).sum() / wx.sum()
                rs.append(2 * np.sqrt((wx * (x - cx) ** 2).sum() / wx.sum()))
        return float(np.mean(hs)), float(np.mean(bs)), float(np.mean(rs))


def sggx_fit(dirs, areas):
    """Least squares S (symmetric 3 x 3) with area^2 = w^T S w. Returns S and the fitted areas."""
    w = dirs.reshape(-1, 3)
    a = areas.reshape(-1)
    M = np.stack([w[:, 0] ** 2, w[:, 1] ** 2, w[:, 2] ** 2, 2 * w[:, 0] * w[:, 1], 2 * w[:, 0] * w[:, 2], 2 * w[:, 1] * w[:, 2]], 1)
    s, *_ = np.linalg.lstsq(M, a * a, rcond=None)
    S = np.array([[s[0], s[3], s[4]], [s[3], s[1], s[5]], [s[4], s[5], s[2]]])
    fit = np.sqrt(np.maximum(np.einsum("ni,ij,nj->n", w, S, w), 0.0))
    return S, fit.reshape(areas.shape)


def sggx_selfcheck(S, n=200000, seed=1):
    """The SGGX pair checked numerically: the normal distribution
    D(m) = 1 / (pi sqrt(det S) (m^T S^-1 m)^2) must project to sqrt(w^T S w) in every direction,
    integral over the sphere of D(m) max(w . m, 0) dm (the survey quotes both from memory)."""
    rng = np.random.default_rng(seed)
    m = rng.normal(size=(n, 3))
    m /= np.linalg.norm(m, axis=1, keepdims=True)
    Si = np.linalg.inv(S)
    D = 1.0 / (PI * np.sqrt(np.linalg.det(S)) * np.einsum("ni,ij,nj->n", m, Si, m) ** 2)
    worst = 0.0
    for w in np.eye(3).tolist() + [[0.6, 0.64, 0.48]]:
        w = np.array(w)
        num = (D * np.maximum(m @ w, 0)).mean() * 4 * PI
        worst = max(worst, abs(num / np.sqrt(w @ S @ w) - 1))
    return worst


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--pack", default="temperate8")
    ap.add_argument("--level", type=int, default=1, help="atlas level the measurements read (0 = full resolution)")
    ap.add_argument("--yaws", type=int, default=8, help="turns about the trunk averaged in the table")
    ap.add_argument("--bias-distance", type=float, default=2000.0, help="the desktop starts a shadow ray 0.05 m + 0.0002 x distance towards the sun: the distance the table is made for (m)")
    ap.add_argument("--noise", type=float, default=0.0, help="disagreement between baked views' surfaces, r.m.s. in plant radii (fitted to the desktop: see REPORT.md)")
    a = ap.parse_args()
    pack = siweb.load_pack(a.pack)
    bias = 0.05 + 2e-4 * a.bias_distance
    out = {"level": a.level, "yaws": a.yaws, "bias_m": bias, "noise": a.noise, "variants": []}
    blob = bytearray()
    blob += b"SICT" + struct.pack("<5I", 1, len(pack["variants"]), len(VIEW_ZEN), len(SUN_ZEN), len(REL_AZ))
    blob += VIEW_ZEN.astype("<f4").tobytes() + SUN_ZEN.astype("<f4").tobytes() + REL_AZ.astype("<f4").tobytes()
    print(f"{'variant':<32} {'A_top':>7} {'A_side':>7} {'r':>5} {'b':>5} {'h':>6}  SGGX worst / rms   2-number worst / rms")
    for index in range(len(pack["variants"])):
        V = Variant(pack, index, a.level)
        areas = V.areas()
        S, fit = sggx_fit(V.dirs, areas)
        rel = fit / areas - 1
        # the fit that survives a turn about the trunk
        cy = V.dirs[..., 1].reshape(-1)
        M2 = np.stack([cy**2, 1 - cy**2], 1)
        s2, *_ = np.linalg.lstsq(M2, areas.reshape(-1) ** 2, rcond=None)
        a_top, a_side = float(np.sqrt(max(s2[0], 1e-9))), float(np.sqrt(max(s2[1], 1e-9)))
        fit2 = np.sqrt((a_top * cy) ** 2 + (a_side * np.sqrt(1 - cy**2)) ** 2).reshape(areas.shape)
        rel2 = fit2 / areas - 1
        h_c, b_env, r_env = V.envelope()
        r_eff = float(np.sqrt(a_top / PI))
        b_eff = float(a_side / (PI * r_eff))
        check = sggx_selfcheck(S) if np.linalg.det(S) > 0 else float("nan")
        print(f"{V.v['name']:<32} {a_top:7.2f} {a_side:7.2f} {r_eff:5.2f} {b_eff:5.2f} {h_c:6.2f}  {np.abs(rel).max()*100:5.1f}% / {np.sqrt((rel**2).mean())*100:4.1f}%      {np.abs(rel2).max()*100:5.1f}% / {np.sqrt((rel2**2).mean())*100:4.1f}%")

        # ---- the table
        nv, ns, na = len(VIEW_ZEN), len(SUN_ZEN), len(REL_AZ)
        view_tab = np.zeros((nv, 4))
        direct = np.zeros((ns, nv, na, 4))
        diffuse = np.zeros((ns, nv, na, 4))
        yaws = (np.arange(a.yaws) + 0.5) / a.yaws * 2 * PI
        for iv, tv in enumerate(VIEW_ZEN):
            for psi in yaws:
                view = np.array([np.sin(tv) * np.cos(psi), np.cos(tv), np.sin(tv) * np.sin(psi)])
                for isun, ts in enumerate(SUN_ZEN):
                    for ia, az in enumerate(REL_AZ):
                        sun = np.array([np.sin(ts) * np.cos(psi + az), np.cos(ts), np.sin(ts) * np.sin(psi + az)])
                        area, dr, am, df, lit = V.render(view, sun, bias, a.noise)
                        direct[isun, iv, ia, :3] += dr * area
                        direct[isun, iv, ia, 3] += lit * area
                        diffuse[isun, iv, ia, :3] += df * area
                        if isun == 0 and ia == 0:
                            view_tab[iv, 0] += area
                            view_tab[iv, 1:] += am * area
        asum = view_tab[:, 0].copy()
        direct /= np.maximum(asum, 1e-9)[None, :, None, None]
        diffuse /= np.maximum(asum, 1e-9)[None, :, None, None]
        view_tab[:, 1:] /= np.maximum(asum, 1e-9)[:, None]
        view_tab[:, 0] /= a.yaws
        blob += struct.pack("<8f", a_top, a_side, h_c, b_env, r_eff, b_eff, r_env, b_env)
        blob += view_tab.astype("<f4").tobytes() + direct.astype("<f4").tobytes() + diffuse.astype("<f4").tobytes()
        out["variants"].append({
            "name": V.v["name"], "kind": V.v["kind"], "index": index, "cull": V.v["cull"],
            "areas": areas.tolist(), "dirs": V.dirs.tolist(),
            "sggx": S.tolist(), "sggx_fit": fit.tolist(),
            "sggx_worst": float(np.abs(rel).max()), "sggx_rms": float(np.sqrt((rel**2).mean())),
            "sggx_selfcheck": check,
            "a_top": a_top, "a_side": a_side, "fit2_worst": float(np.abs(rel2).max()), "fit2_rms": float(np.sqrt((rel2**2).mean())),
            "centre_height": h_c, "r_eff": r_eff, "b_eff": b_eff, "r_env": r_env, "b_env": b_env,
            "box": [V.v["bmin"], V.v["bmax"]],
            "view_table": view_tab.tolist(), "direct": direct.tolist(), "diffuse": diffuse.tolist(),
        })
    out["axes"] = {"view_zenith": VIEW_ZEN.tolist(), "sun_zenith": SUN_ZEN.tolist(), "rel_azimuth": REL_AZ.tolist()}
    print("wrote", siweb.save_json("crowns.json", out))
    tab = os.path.join(siweb.WEB, "harness", "src", "techniques", "t5_canopy_tables.bin")
    open(tab, "wb").write(blob)
    print("wrote", tab, len(blob), "bytes")


if __name__ == "__main__":
    main()
