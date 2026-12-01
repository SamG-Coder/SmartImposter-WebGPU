"""Brute-force counts from the desktop engine's pictures of the flat stands, and the models
against them.

    python stand_measure.py            reads results/desktop/stand_s*/ (views.py desktop), writes
                                       results/stand_counts.json and prints the tables

Per view: the pixels whose view ray meets the stand's ground plane inside the stand's inner
square are counted as tree or ground (the desktop's LOD debug view, 1: impostors are red, the
ground grey) and weighted by the sun's visibility there (debug view 5), which gives the four
proportions of the geometric-optical model directly:

    k_c = mean(tree x sun)   k_t = mean(tree x (1 - sun))   k_g = mean(ground x sun)   k_z = the rest

The stand itself is known exactly: the trees inside the square, from the scene file, with each
variant's covered areas from crowns.py. From those the model predicts the same four numbers.
"""
import json
import os

import numpy as np
from PIL import Image

import go_model
import siweb
import views

INNER = 70.0    # half the side of the square that is counted (m)
MARGIN = 25.0   # trees this far outside it still count towards its density (their crowns lean in)


def load(path):
    return np.asarray(Image.open(path).convert("RGB"), dtype=np.float64) / 255.0


def plane_fit(T, cx, cz, half=90.0):
    gx, gz = np.meshgrid(np.linspace(cx - half, cx + half, 37), np.linspace(cz - half, cz + half, 37))
    h = T.height(gx, gz)
    A = np.stack([(gx - cx).ravel(), (gz - cz).ravel(), np.ones(gx.size)], 1)
    co, *_ = np.linalg.lstsq(A, h.ravel(), rcond=None)
    return co, float(np.sqrt(((A @ co - h.ravel()) ** 2).mean()))


def stand_stats(pack, crowns, cx, cz):
    """The stand's covered crown area per m^2 of ground from above and from the side, its mean
    crown centre height and half height (weighted by cover), and the trees per variant."""
    sc = siweb.Scene(pack, "1m")
    pos, scale, var = sc.tree_records()
    half = INNER + MARGIN
    m = (np.abs(pos[:, 0] - cx) < half) & (np.abs(pos[:, 2] - cz) < half)
    area = (2 * half) ** 2
    out = {"a_top": 0.0, "a_side": 0.0, "h": 0.0, "b": 0.0, "trees": {}, "lambda": 0.0, "shares": {}}
    for v in crowns["variants"]:
        if v["kind"] != "tree" or v["cull"] > 0:
            continue
        k = m & (var == v["index"])
        s2 = (scale[k] ** 2).sum()
        at, asd = v["a_top"] * s2 / area, v["a_side"] * s2 / area
        out["a_top"] += at
        out["a_side"] += asd
        out["h"] += at * v["centre_height"]
        out["b"] += at * v["b_env"]
        out["trees"][v["name"]] = int(k.sum())
        out["shares"][v["index"]] = at
        out["lambda"] += k.sum() / area
    out["h"] /= out["a_top"]
    out["b"] /= out["a_top"]
    out["shares"] = {k: v / out["a_top"] for k, v in out["shares"].items()}
    return out


def lit_table():
    path = os.path.join(siweb.OUT, "go_lit_table.json")
    if not os.path.exists(path):
        return None
    t = json.load(open(path))
    return {k: np.array(v) for k, v in t.items() if k != "rays"}


def interp_lit(t, cover, ts_p, tv_p, phi):
    """Four-way linear interpolation of the counted lit table."""
    def ax(values, x):
        i = int(np.clip(np.searchsorted(values, x, side="right") - 1, 0, len(values) - 2))
        return i, float(np.clip((x - values[i]) / (values[i + 1] - values[i]), 0, 1))
    (ic, fc), (i_s, fs), (iv, fv), (ip, fp) = ax(t["cover"], cover), ax(t["sun"], ts_p), ax(t["view"], tv_p), ax(t["azimuth"], phi)
    acc = 0.0
    for dc in (0, 1):
        for ds in (0, 1):
            for dv in (0, 1):
                for dp in (0, 1):
                    w = (fc if dc else 1 - fc) * (fs if ds else 1 - fs) * (fv if dv else 1 - fv) * (fp if dp else 1 - fp)
                    acc += w * t["lit"][ic + dc, i_s + ds, iv + dv, ip + dp]
    return acc


def crown_table(crowns, shares, ts, tv, phi, which="direct"):
    """The stand's crown colour from the atlas table: mean over variants by their share of cover."""
    ax = crowns["axes"]
    vz, sz, az = np.array(ax["view_zenith"]), np.array(ax["sun_zenith"]), np.array(ax["rel_azimuth"])

    def at(values, x):
        i = int(np.clip(np.searchsorted(values, x, side="right") - 1, 0, len(values) - 2))
        return i, float(np.clip((x - values[i]) / (values[i + 1] - values[i]), 0, 1))
    (i_s, fs), (iv, fv), (ia, fa) = at(sz, ts), at(vz, tv), at(az, phi)
    out = np.zeros(4)
    for idx, share in shares.items():
        tab = np.array(crowns["variants"][int(idx)][which])
        acc = np.zeros(4)
        for ds in (0, 1):
            for dv in (0, 1):
                for da in (0, 1):
                    w = (fs if ds else 1 - fs) * (fv if dv else 1 - fv) * (fa if da else 1 - fa)
                    acc += w * tab[i_s + ds, iv + dv, ia + da]
        out += share * acc
    return out


def main():
    pack = siweb.load_pack()
    T = siweb.Terrain()
    crowns = json.load(open(os.path.join(siweb.OUT, "crowns.json")))
    lt = lit_table()
    stands = {}
    for name, (cx, cz) in views.STANDS.items():
        co, rms = plane_fit(T, cx, cz)
        st = stand_stats(pack, crowns, cx, cz)
        st["plane"] = co.tolist()
        st["plane_rms"] = rms
        stands[name] = st
        print(f"stand {name}: {st['lambda'] * 1e4:.0f} trees per hectare, cover index a_top {st['a_top']:.3f}, a_side {st['a_side']:.3f}, crown centre {st['h']:.1f} m, half height {st['b']:.1f} m; ground slope {np.hypot(co[0], co[1]) * 100:.1f}%, rms {rms:.1f} m; {st['trees']}")
    rows = []
    for set_name in sorted(os.listdir(os.path.join(siweb.OUT, "desktop"))):
        if not set_name.startswith("stand_"):
            continue
        spec = views.load_spec(set_name)
        az_s, el_s = spec["sun"]
        ts = np.radians(90 - el_s)
        folder = os.path.join(siweb.OUT, "desktop", set_name)
        done = set()
        for v in spec["views"]:
            base = v["name"].rsplit("_d", 1)[0]
            if base in done:
                continue
            done.add(base)
            p1, p5 = os.path.join(folder, base + "_d1.png"), os.path.join(folder, base + "_d5.png")
            if not (os.path.exists(p1) and os.path.exists(p5)):
                continue
            st = stands[v["stand"]]
            cx, cz = views.STANDS[v["stand"]]
            d1, d5 = load(p1), load(p5)
            rays = siweb.pixel_rays(v["cam"])
            cam = np.array(v["cam"][:3])
            # ray against the plane y = c + gx (x - cx) + gz (z - cz)
            gx, gz, c0 = st["plane"]
            nrm = np.array([-gx, 1.0, -gz])
            t = (c0 - cam[1] + gx * (cam[0] - cx) + gz * (cam[2] - cz)) / (rays @ nrm)
            hit = cam + rays * t[..., None]
            inside = (t > 0) & (np.abs(hit[..., 0] - cx) < INNER) & (np.abs(hit[..., 2] - cz) < INNER)
            px = d1[inside]
            sun = d5[inside].mean(-1)
            # Unmix tree and ground. The LOD view is  tree x (0.95, 0.22, 0.20) x bt + ground x 0.45 x bg
            # with bt, bg = 0.35 + 0.65 x (n.l x sun): so r - g holds only the tree's part.
            X = np.maximum(px[:, 0] - px[:, 1], 0.0) / 0.73
            Y = np.maximum(px[:, 1] - 0.22 * X, 0.0) / 0.45
            pure_t = Y < 0.08 * (X + Y)
            # (the brightness of pure tree pixels against the sun value there: bt = a + b x sun)
            if pure_t.sum() > 50:
                bfit = np.polyfit(sun[pure_t], X[pure_t], 1)
            else:
                bfit = np.array([0.3, 0.4])
            bt = np.clip(np.polyval(bfit, sun), 0.3, 1.0)
            ndl_g = float(np.dot(nrm / np.linalg.norm(nrm), siweb.sun_dir(az_s, el_s)))
            bg = 0.35 + 0.65 * ndl_g * sun
            tree = (X / bt) / np.maximum(X / bt + Y / bg, 1e-6)
            k = [float((tree * sun).mean()), float((tree * (1 - sun)).mean()), float(((1 - tree) * sun).mean()), float(((1 - tree) * (1 - sun)).mean())]
            hard = px[:, 0] / np.maximum(px[:, 1], 1e-3) > 2.0
            row = {"set": set_name, "stand": v["stand"], "sun_zenith": 90 - el_s, "view_zenith": v["view_zenith"], "rel_azimuth": v["rel_azimuth"], "pixels": int(inside.sum()), "count": k, "hard_tree": float(hard.mean())}
            tv, phi = np.radians(v["view_zenith"]), np.radians(v["rel_azimuth"])
            # ---- the model, from the stand's numbers alone
            r_eff = np.sqrt(st["a_top"] / (np.pi * st["lambda"]))
            b_eff = st["a_side"] / st["a_top"] * r_eff
            # (the overlap's h / b is the envelope's: centre height over half height)
            kc, kt, kg, kz = go_model.proportions(st["lambda"], r_eff, b_eff, st["h"] * b_eff / st["b"], ts, tv, phi, crown="sparse")
            row["model_sparse"] = [float(kc), float(kt), float(kg), float(kz)]
            kc2 = go_model.proportions(st["lambda"], r_eff, b_eff, st["h"] * b_eff / st["b"], ts, tv, phi, crown="dense")[0]
            row["model_dense_kc"] = float(kc2)
            crown = float(kc + kt)
            ratio_br = st["a_side"] / st["a_top"]
            ts_p, tv_p = np.arctan(ratio_br * np.tan(ts)), np.arctan(ratio_br * np.tan(tv))
            tab = crown_table(crowns, st["shares"], ts, tv, phi)
            row["table_lit"] = float(tab[3])
            lit, lit0 = 1.0, 1.0
            if lt is not None:
                lit = interp_lit(lt, st["a_top"], ts_p, tv_p, phi)
                lit0 = interp_lit(lt, 0.0, ts_p, tv_p, phi)
            row["lit_counted"] = lit
            row["lit_alone"] = lit0
            # the crowns' own shade from the atlas table, times the stand's mutual shading
            row["model_table"] = [crown * float(np.clip(tab[3] * lit / max(lit0, 0.05), 0, 1)), 0.0, float(kg), float(kz)]
            row["model_table"][1] = crown - row["model_table"][0]
            # ---- colours: the diffuse-only view (debug 10), trees and ground apart
            p10 = os.path.join(folder, base + "_d10.png")
            if os.path.exists(p10):
                d10 = load(p10)[inside]
                row["d10_tree"] = ((d10 * tree[:, None]).sum(0) / tree.sum()).tolist()
                row["d10_ground"] = ((d10 * (1 - tree)[:, None]).sum(0) / (1 - tree).sum()).tolist()
                tabd = crown_table(crowns, st["shares"], ts, tv, phi, "diffuse")
                amb = np.zeros(3)
                for idx, share in st["shares"].items():
                    vt = np.array(crowns["variants"][int(idx)]["view_table"])
                    vz = np.array(crowns["axes"]["view_zenith"])
                    amb += share * np.array([np.interp(tv, vz, vt[:, c]) for c in (1, 2, 3)])
                row["table_d10_alone"] = (tabd[:3] * 4.6 * np.array([1.0, 0.92, 0.80]) + amb).tolist()
            rows.append(row)
    siweb.save_json("stand_counts.json", {"stands": stands, "rows": rows, "inner": INNER})

    def err(key, idx):
        e = [r[key][i] - r["count"][i] for r in rows if key in r for i in idx]
        return (np.mean(np.abs(e)), np.max(np.abs(e)), np.mean(e)) if e else (0, 0, 0)

    print(f"\n{'stand':<6} {'sun':>4} {'view':>5} {'az':>4} | {'counted kc kt kg kz':^27} | {'Li-sparse kc kt kg kz':^27} | dense kc | table kc")
    for r in rows:
        print(f"{r['stand']:<6} {r['sun_zenith']:4.0f} {r['view_zenith']:5.0f} {r['rel_azimuth']:4.0f} | " + " ".join(f"{x:6.3f}" for x in r["count"]) + " | "
              + " ".join(f"{x:6.3f}" for x in r["model_sparse"]) + f" | {r['model_dense_kc']:8.3f} | " + (f"{r['model_table'][0]:6.3f}" if "model_table" in r else "   n/a"))
    print("\nmodel minus count, share of the pixel (mean |error|, worst, bias):")
    for label, key, idx in (("ground seen (kg + kz)", None, None), ("sunlit ground kg", "model_sparse", [2]), ("sunlit crown kc, Li-sparse", "model_sparse", [0]),
                            ("sunlit crown kc, atlas table x counted mutual", "model_table", [0])):
        if key is None:
            e = [(r["model_sparse"][2] + r["model_sparse"][3]) - (r["count"][2] + r["count"][3]) for r in rows]
            print(f"  {label:<46} {np.mean(np.abs(e)):.4f}  {np.max(np.abs(e)):.4f}  {np.mean(e):+.4f}")
        else:
            m = err(key, idx)
            print(f"  {label:<46} {m[0]:.4f}  {m[1]:.4f}  {m[2]:+.4f}")
    # ---- which gap law: ground seen against the mean number of crowns a view ray crosses
    x = np.array([np.hypot(stands[r["stand"]]["a_top"], stands[r["stand"]]["a_side"] * np.tan(np.radians(r["view_zenith"]))) for r in rows])
    seen = np.array([r["count"][2] + r["count"][3] for r in rows])
    xs_ = np.array([np.hypot(stands[r["stand"]]["a_top"], stands[r["stand"]]["a_side"] * np.tan(np.radians(r["sun_zenith"]))) for r in rows if r["view_zenith"] < 5])
    sunlit = np.array([(r["count"][2]) / (r["count"][2] + r["count"][3]) for r in rows if r["view_zenith"] < 5])

    def gap(x, g):
        if abs(g) < 1e-3:
            return np.exp(-x)
        return np.maximum(1 - g * x, 0) ** (1 / g) if g > 0 else (1 - g * x) ** (1 / g)
    fits = {}
    print("\ngap law  gap(x) = (1 - g x)^(1/g)  [g = 0: exp(-x); g = 1: 1 - x], x = crowns crossed by the ray, from the atlases' covered areas x scale:")
    best = None
    for scale in (1.0, None):
        for g in (0.0, 1.0, None):
            cand = [(sc_, g_) for sc_ in ([scale] if scale else np.linspace(0.6, 2.0, 57)) for g_ in ([g] if g is not None else np.linspace(-1.0, 1.0, 81))]
            errs = [(np.abs(gap(x * sc_, g_) - seen).mean(), sc_, g_) for sc_, g_ in cand]
            e, sc_, g_ = min(errs)
            name = f"scale {'fitted' if scale is None else '1'}, g {'fitted' if g is None else g}"
            fits[name] = {"scale": float(sc_), "g": float(g_), "mean_abs": float(e), "worst": float(np.abs(gap(x * sc_, g_) - seen).max())}
            print(f"  {name:<28} scale {sc_:.3f}  g {g_:+.3f}   ground seen: mean |error| {e:.4f}, worst {fits[name]['worst']:.4f}")
            best = (sc_, g_)
    print("  sun reaching the ground (nadir views; sun's own crossings, same law and scale as the last line):")
    for r_, xx, sl in zip([r for r in rows if r["view_zenith"] < 5], xs_, sunlit):
        print(f"    {r_['stand']:<6} sun zenith {r_['sun_zenith']:.0f}: counted {sl:.3f}   exp {np.exp(-xx):.3f}   linear {max(1 - xx, 0):.3f}   fitted {gap(xx * best[0], best[1]):.3f}")
    json.dump(fits, open(os.path.join(siweb.OUT, "gap_law.json"), "w"), indent=1)
    if any("lit_counted" in r for r in rows):
        print("\nsunlit share of the crown that is seen, kc / (kc + kt):  desktop count | atlas table alone | x counted mutual | Li-sparse")
        e1, e2, e3 = [], [], []
        for r in rows:
            c = r["count"][0] / max(r["count"][0] + r["count"][1], 1e-6)
            t2 = float(np.clip(r["table_lit"] * r["lit_counted"] / max(r["lit_alone"], 0.05), 0, 1))
            sp = r["model_sparse"][0] / max(r["model_sparse"][0] + r["model_sparse"][1], 1e-6)
            e1.append(r["table_lit"] - c); e2.append(t2 - c); e3.append(sp - c)
            print(f"  {r['stand']:<6} sun {r['sun_zenith']:2.0f} view {r['view_zenith']:2.0f} az {r['rel_azimuth']:3.0f}:  {c:.3f} | {r['table_lit']:.3f} | {t2:.3f} | {sp:.3f}")
        for name, e in (("atlas table alone", e1), ("atlas table x counted mutual", e2), ("Li-sparse", e3)):
            print(f"  {name:<30} mean |error| {np.mean(np.abs(e)):.3f}  worst {np.max(np.abs(e)):.3f}  bias {np.mean(e):+.3f}")
    rows_c = [r for r in rows if "d10_tree" in r]
    if rows_c:
        print("\ncrown colour, diffuse-only view (linear radiance x 255): desktop tree pixels | atlas table (crowns alone)")
        for r in rows_c:
            a, b = np.array(r["d10_tree"]) * 255, np.array(r["table_d10_alone"]) * 255
            print(f"  {r['stand']:<6} view {r['view_zenith']:2.0f} az {r['rel_azimuth']:3.0f}:  " + " ".join(f"{v:5.1f}" for v in a) + "  |  " + " ".join(f"{v:5.1f}" for v in b))
    e = [r["model_dense_kc"] - r["count"][0] for r in rows]
    print(f"  {'sunlit crown kc, Li-dense':<46} {np.mean(np.abs(e)):.4f}  {np.max(np.abs(e)):.4f}  {np.mean(e):+.4f}")


if __name__ == "__main__":
    main()
