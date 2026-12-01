"""How evenly a tile's trees are spread in each prefix of a thinning order (no GPU).

    python tools/far_order.py [--scene 4m] [--tiles 40]

Takes whole 256 m tiles of a pack's forest (the trees the far field keeps: no hazel), orders
each the four ways tf_far.rs can (`order:scene`, `hash`, `bayer`, `elim`), and for the first
1/4, 1/16 and 1/64 of each order measures:

  spacing   mean distance to the nearest kept neighbour, over the spacing of a perfect
            triangular lattice of as many points on the same ground (1 = perfect, random
            points 0.46)
  closest   the smallest such distance, same unit (how near the worst pair stands)
  clumping  variance of the count of kept trees in boxes that hold 4 on average, over that of
            random points (1 = random, 0 = perfectly even)

Beside them: `jitter`, a fresh jittered grid of as many candidates thinned by chance to the
forest's density, which is what a coarser tile of the desktop's globe holds (forest.rs
grow_tile), and `all`, the whole tile (what the forest itself has before any thinning).
Writes far-results/order_<scene>.json.
"""
import argparse
import heapq
import json
import math
import os

import numpy as np

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TILE = 256.0


def pcg(v):
    v = np.asarray(v, dtype=np.uint64)
    state = (v * 747796405 + 2891336453) & 0xFFFFFFFF
    word = (((state >> ((state >> 28) + 4)) ^ state) * 277803737) & 0xFFFFFFFF
    return ((word >> 22) ^ word) & 0xFFFFFFFF


def bayer(i, j, bits=6):
    v = np.zeros_like(i)
    for b in range(bits):
        x, y = (i >> b) & 1, (j >> b) & 1
        v = (v << 2) | ((x ^ y) << 1) | y
    return v


def eliminate(pts, side=TILE):
    """tf_far.rs eliminate: weighted sample elimination, halving, as a progressive order."""
    n = len(pts)
    alive = list(range(n))
    removed = []
    occ = set((int(p[0] // 16), int(p[1] // 16)) for p in pts)
    area = len(occ) * 256.0
    dead = np.zeros(n, bool)
    while len(alive) > 4:
        target = (len(alive) + 1) // 2
        r = math.sqrt(area / (2 * math.sqrt(3) * target))
        reach = 2 * r
        idx = np.array(alive)
        p = pts[idx]
        d = np.sqrt(((p[:, None, :] - p[None, :, :]) ** 2).sum(-1))
        w = np.where(d < reach, (1 - d / reach) ** 8, 0.0)
        np.fill_diagonal(w, 0.0)
        weight = w.sum(1)
        stamp = np.zeros(len(idx), int)
        heap = [(-weight[k], 0, k) for k in range(len(idx))]
        heapq.heapify(heap)
        gone = np.zeros(len(idx), bool)
        left = len(idx)
        while left > target:
            _, st, k = heapq.heappop(heap)
            if gone[k] or st != stamp[k]:
                continue
            gone[k] = True
            removed.append(idx[k])
            left -= 1
            for j in np.nonzero((w[k] > 0) & ~gone)[0]:
                weight[j] -= w[k, j]
                stamp[j] += 1
                heapq.heappush(heap, (-weight[j], stamp[j], j))
        dead[idx[gone]] = True
        alive = [i for i in alive if not dead[i]]
    return np.array(alive + removed[::-1])


def measures(p, area, rng):
    n = len(p)
    if n < 8:
        return None
    d = np.sqrt(((p[:, None, :] - p[None, :, :]) ** 2).sum(-1))
    np.fill_diagonal(d, 1e9)
    nn = d.min(1)
    ideal = math.sqrt(2 * area / (math.sqrt(3) * n))
    # boxes that hold 4 points on average, over the ground the points stand on
    box = math.sqrt(4 * area / n)
    k = max(int(TILE / box), 1)
    c = np.zeros((k, k))
    ij = np.minimum((p / (TILE / k)).astype(int), k - 1)
    np.add.at(c, (ij[:, 1], ij[:, 0]), 1)
    return [float(nn.mean() / ideal), float(nn.min() / ideal), float(c.var() / max(c.mean(), 1e-6))]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--scene", default="4m")
    ap.add_argument("--tiles", type=int, default=40)
    ap.add_argument("--packs", default=os.environ.get("SI_WEB_PACKS") or os.path.join(WEB, "packs"))
    a = ap.parse_args()
    pack_dir = os.path.join(a.packs, "temperate8")
    pack = json.load(open(os.path.join(pack_dir, "pack.json")))
    scene = next(s for s in pack["scenes"] if s["name"] == a.scene)
    raw = np.memmap(os.path.join(pack_dir, scene["file"]), dtype=np.uint8, mode="r")
    trees = int(np.frombuffer(raw[8:12].tobytes(), dtype=np.uint32)[0])
    rec = np.frombuffer(raw[48:48 + trees * 24], dtype=np.dtype([("p", "<f4", 3), ("s", "<f4"), ("yaw", "<f4"), ("d", "<u4")]))
    culled = np.array([v["cull"] > 0 for v in pack["variants"]])
    keep = ~culled[rec["d"] & 255]
    xz = rec["p"][keep][:, [0, 2]].astype(np.float64)
    index = np.nonzero(keep)[0]
    half = math.ceil((scene["forest_radius"] + 32) / TILE) * TILE
    side = int(2 * half / TILE)
    tile = (np.minimum(((xz[:, 1] + half) / TILE).astype(int), side - 1) * side + np.minimum(((xz[:, 0] + half) / TILE).astype(int), side - 1))
    counts = np.bincount(tile, minlength=side * side)
    rng = np.random.default_rng(7)
    full = np.nonzero(counts > np.percentile(counts[counts > 0], 60))[0]
    chosen = rng.choice(full, size=min(a.tiles, len(full)), replace=False)
    fractions = [1 / 4, 1 / 16, 1 / 64]
    names = ["scene", "hash", "bayer", "elim", "jitter"]
    acc = {n: {f: [] for f in fractions} for n in names}
    whole = []
    for t in chosen:
        sel = np.nonzero(tile == t)[0]
        p = xz[sel] - np.array([(t % side) * TILE - half, (t // side) * TILE - half])
        n = len(p)
        occ = len(set(zip((p[:, 0] // 16).astype(int), (p[:, 1] // 16).astype(int))))
        area = occ * 256.0
        whole.append(measures(p, area, rng))
        cx, cz = np.minimum((p[:, 0] / 4).astype(np.int64), 63), np.minimum((p[:, 1] / 4).astype(np.int64), 63)
        h = pcg(index[sel])
        orders = {
            "scene": np.arange(n),
            "hash": np.argsort(h, kind="stable"),
            "bayer": np.lexsort((h, bayer(cx, cz))),
            "elim": eliminate(p),
        }
        for f in fractions:
            m = max(int(round(n * f)), 1)
            for name, o in orders.items():
                r = measures(p[o[:m]], area, rng)
                if r:
                    acc[name][f].append(r)
            # the desktop's coarser tile: candidates on a jittered grid, kept by chance, as many as m
            g = max(int(math.ceil(math.sqrt(m / (area / TILE ** 2)))), 1)
            cand = (np.stack(np.meshgrid(np.arange(g), np.arange(g)), -1).reshape(-1, 2) + rng.random((g * g, 2))) * (TILE / g)
            on = np.array([(int(c[0] // 16), int(c[1] // 16)) in set(zip((p[:, 0] // 16).astype(int), (p[:, 1] // 16).astype(int))) for c in cand])
            cand = cand[on]
            if len(cand) > m:
                cand = cand[rng.choice(len(cand), m, replace=False)]
            r = measures(cand, area, rng)
            if r:
                acc["jitter"][f].append(r)
    out = {"scene": a.scene, "tiles": len(chosen), "mean_trees_per_tile": float(counts[chosen].mean()), "all": np.mean([w for w in whole if w], 0).tolist(), "orders": {}}
    print(f"{a.scene}: {len(chosen)} tiles of {out['mean_trees_per_tile']:.0f} far-field trees")
    print(f"  the whole tile: spacing {out['all'][0]:.3f}  closest {out['all'][1]:.3f}  clumping {out['all'][2]:.3f}")
    print(f"  {'order':<8}" + "".join(f"   first 1/{int(1 / f):<3} spacing closest clumping" for f in fractions))
    for name in names:
        row = {}
        line = f"  {name:<8}"
        for f in fractions:
            v = np.mean(acc[name][f], 0).tolist() if acc[name][f] else [float("nan")] * 3
            row[f"1/{int(1 / f)}"] = {"spacing": v[0], "closest": v[1], "clumping": v[2]}
            line += f"              {v[0]:7.3f} {v[1]:7.3f} {v[2]:8.3f}"
        out["orders"][name] = row
        print(line)
    os.makedirs(os.path.join(WEB, "far-results"), exist_ok=True)
    json.dump(out, open(os.path.join(WEB, "far-results", f"order_{a.scene}.json"), "w"), indent=1)


if __name__ == "__main__":
    main()
