"""Surfels for one plant variant: points sampled from its mesh, lit with what the desktop baked.

    python web/splat-study/surfels.py --pack <pack folder> --variant 4 --count 1048576 --out <file>
        [--order strat|random] [--seed 1]

1. **Samples.** `count` points on the variant's full-detail mesh (`mesh_NN.mtree`), each part
   placed by its matrix, chosen with probability proportional to surface area (so every surfel
   stands for the same area: the mesh's area / count). Position and shading normal (the mesh's
   vertex normals, interpolated) in the plant's space; leaf or bark from the material byte.
2. **Attributes from the impostor atlas.** Each surfel is projected into all 144 frames of the
   variant's atlas (`atlas_NN.bin`, the desktop's own bake, BC3 / BC5 decoded here). It counts as
   seen by a frame where the frame's baked surface is not in front of it by more than `--tol`
   (units of the plant's radius) and the texel is covered. Of the frames that see it, the one
   most square-on to its normal gives its albedo, baked ambient occlusion and directional
   visibility, read at level 0 exactly where the surfel projects. A surfel no frame sees (inside
   the crown, `interior`) takes the frame where it is nearest to being seen.
3. **Order.** `strat` (default): a progressive stratified order, the sequential-point-tree idea:
   a 3D grid is halved level by level, and each level adds one surfel to every cell that has none
   yet, in random order within the level. Every prefix of the list is then an even sample of
   the whole tree (a coarse level complete, the next partly), so a level of detail is just how
   many points are drawn. `random`: a plain shuffle (the control).

File (`SISF`, little-endian): 96-byte header: "SISF", u32 version 1, u32 count, u32 variant,
f32 x 3 box min, f32 x 3 box max (of the positions), f32 the mesh's area (m^2), u32 interior
count, u32 order (0 strat, 1 random), u32 leaf count, 4 x u32 the first index of each grid level
2..5 (0 if none), u32 cover count G (frames: grid x grid); then G f32: per atlas frame (index
j * grid + i) the share of the frame's area its level-0 coverage covers; then 16 bytes per surfel:
    u32  x | y << 16          position, 16 bits per axis over the box
    u32  z | oct normal << 16 (snorm8 x 2)
    u32  rgba8: sqrt(albedo), baked ambient occlusion        (atlas image 0)
    u32  rgba8: the visibility texel as the atlas holds it    (atlas image 3)
"""
import argparse
import json
import os
import struct
import sys
import time

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tools"))
import mtree_io  # noqa: E402

# ------------------------------------------------------------------------------- BC decoding


def _bc4(blocks):
    """BC4 blocks (n, 8) uint8 -> (n, 16) values 0..255 (row-major texels)."""
    a0 = blocks[:, 0].astype(np.float32)
    a1 = blocks[:, 1].astype(np.float32)
    bits = np.zeros(len(blocks), np.uint64)
    for k in range(6):
        bits |= blocks[:, 2 + k].astype(np.uint64) << np.uint64(8 * k)
    idx = np.stack([(bits >> np.uint64(3 * t)) & np.uint64(7) for t in range(16)], 1).astype(np.int64)
    big = (a0 > a1)[:, None]
    pal8 = np.stack([a0, a1] + [((7 - k) * a0 + k * a1) / 7 for k in range(1, 7)], 1)
    pal6 = np.stack([a0, a1] + [((5 - k) * a0 + k * a1) / 5 for k in range(1, 5)] + [np.zeros_like(a0), np.full_like(a0, 255)], 1)
    pal = np.where(big, pal8, pal6)
    return np.take_along_axis(pal, idx, 1)


def _bc1_colour(blocks):
    """The colour half of BC3 (always four colours): (n, 8) -> (n, 16, 3) 0..255."""
    c0 = blocks[:, 0].astype(np.uint32) | blocks[:, 1].astype(np.uint32) << 8
    c1 = blocks[:, 2].astype(np.uint32) | blocks[:, 3].astype(np.uint32) << 8

    def rgb(c):
        r = ((c >> 11) & 31).astype(np.float32) * 255 / 31
        g = ((c >> 5) & 63).astype(np.float32) * 255 / 63
        b = (c & 31).astype(np.float32) * 255 / 31
        return np.stack([r, g, b], 1)

    e0, e1 = rgb(c0), rgb(c1)
    pal = np.stack([e0, e1, (2 * e0 + e1) / 3, (e0 + 2 * e1) / 3], 1)  # (n, 4, 3)
    bits = blocks[:, 4].astype(np.uint32) | blocks[:, 5].astype(np.uint32) << 8 | blocks[:, 6].astype(np.uint32) << 16 | blocks[:, 7].astype(np.uint32) << 24
    idx = np.stack([(bits >> (2 * t)) & 3 for t in range(16)], 1).astype(np.int64)
    return np.take_along_axis(pal, idx[:, :, None].repeat(3, 2), 1)


def _unblock(v, w, h):
    """(nblocks, 16, c) row-major blocks -> (h, w, c) image."""
    bw, bh = w // 4, h // 4
    c = v.shape[-1]
    return v.reshape(bh, bw, 4, 4, c).transpose(0, 2, 1, 3, 4).reshape(h, w, c)


def decode(data, fmt, w, h):
    b = np.frombuffer(data, np.uint8)
    if fmt == "bc3":
        b = b.reshape(-1, 16)
        a = _bc4(b[:, :8])
        rgb = _bc1_colour(b[:, 8:])
        v = np.concatenate([rgb, a[:, :, None]], 2)
    else:  # bc5
        b = b.reshape(-1, 16)
        v = np.stack([_bc4(b[:, :8]), _bc4(b[:, 8:])], 2)
    return _unblock(v, w, h).astype(np.float32) / 255.0


def read_atlas(path):
    d = open(path, "rb").read()
    assert d[:4] == b"SIAT"
    grid, rx, ry, levels, n = struct.unpack_from("<5I", d, 8)
    regions = {}
    for i in range(n):
        image, level, w, h, off, size = struct.unpack_from("<4I2Q", d, 32 + i * 32)
        regions[(image, level)] = (w, h, off, size)
    out = {}
    for image, fmt in ((0, "bc3"), (1, "bc5"), (2, "bc5"), (3, "bc3")):
        w, h, off, size = regions[(image, 0)]
        out[image] = decode(d[off:off + size], fmt, w, h)
    # level 1 of the depth image: a little more forgiving for the visibility test
    w, h, off, size = regions[(2, 1)]
    out["depth1"] = decode(d[off:off + size], "bc5", w, h)
    # per frame: mean coverage (the share of the frame's rectangle that is covered)
    cov = out[2][:, :, 1]
    H, W = cov.shape
    out["cover"] = cov.reshape(grid, H // grid, grid, W // grid).mean(axis=(1, 3)).reshape(-1)  # [j, i]
    return grid, (rx, ry), out


# ------------------------------------------------------------------------------ frame maths
# (common.wgsl: hemi_oct_decode, frame_basis; impostor.rint: frame space)


def hemi_oct_decode(uv):
    o = uv * 2 - 1
    p = np.array([(o[0] + o[1]) * 0.5, (o[0] - o[1]) * 0.5])
    v = np.array([p[0], 1 - abs(p[0]) - abs(p[1]), p[1]])
    return v / np.linalg.norm(v)


def frame_basis(f):
    up = np.array([0.0, 0.0, -1.0]) if abs(f[1]) > 0.999 else np.array([0.0, 1.0, 0.0])
    r = np.cross(up, f)
    r /= np.linalg.norm(r)
    return r, np.cross(f, r)


def oct_encode(n):
    n = n / np.abs(n).sum(1, keepdims=True)
    p = n[:, [0, 2]].copy()
    neg = n[:, 1] < 0
    sx = np.where(p[:, 0] >= 0, 1.0, -1.0)
    sz = np.where(p[:, 1] >= 0, 1.0, -1.0)
    q = np.stack([(1 - np.abs(p[:, 1])) * sx, (1 - np.abs(p[:, 0])) * sz], 1)
    p[neg] = q[neg]
    return p


# ---------------------------------------------------------------------------------- sampling


def sample_mesh(meshes, tree, count, rng):
    """Area-weighted points on every placed part: positions, normals, leaf flags."""
    pre = []
    for m in meshes:
        p, i = m["pos"].astype(np.float64), m["idx"]
        c = np.cross(p[i[:, 1]] - p[i[:, 0]], p[i[:, 2]] - p[i[:, 0]])
        pre.append(c)
    parts = []
    areas = []
    for mi, xf in tree["parts"]:
        M = xf[:, :3].astype(np.float64)
        cof = np.linalg.det(M) * np.linalg.inv(M).T
        a = 0.5 * np.linalg.norm(pre[mi] @ cof.T, axis=1)
        parts.append((mi, xf.astype(np.float64), cof, a))
        areas.append(a.sum())
    areas = np.array(areas)
    total = areas.sum()
    per_part = rng.multinomial(count, areas / total)
    P, N, L = [], [], []
    for (mi, xf, cof, a), k in zip(parts, per_part):
        if k == 0:
            continue
        m = meshes[mi]
        cdf = np.cumsum(a)
        t = np.searchsorted(cdf, rng.random(k) * cdf[-1]).clip(0, len(a) - 1)
        tri = m["idx"][t]
        u, v = rng.random(k), rng.random(k)
        flip = u + v > 1
        u[flip], v[flip] = 1 - u[flip], 1 - v[flip]
        w = 1 - u - v
        pos = m["pos"][tri[:, 0]] * w[:, None] + m["pos"][tri[:, 1]] * u[:, None] + m["pos"][tri[:, 2]] * v[:, None]
        nrm = m["nrm"][tri[:, 0]] * w[:, None] + m["nrm"][tri[:, 1]] * u[:, None] + m["nrm"][tri[:, 2]] * v[:, None]
        P.append(pos @ xf[:, :3].T + xf[:, 3])
        n = nrm @ cof.T
        N.append(n / np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-12))
        L.append((m["mat"][t] & 1) == 1)
    return np.concatenate(P), np.concatenate(N), np.concatenate(L), total


# ------------------------------------------------------------------------------- attributes


def bake(P, Nrm, var, grid, res, img, tol):
    """Per surfel: the atlas texels of the frame that sees it most square-on."""
    c = np.array(var["center"])
    R = var["radius"]
    ext = np.array(var["frame_half"])
    n = len(P)
    best_w = np.full(n, -1.0)
    best_cell = np.zeros((n, 2), np.int64)
    best_uv = np.zeros((n, 2))
    near_gap = np.full(n, np.inf)  # how far behind the surface (frames that do not see it)
    near_cell = np.zeros((n, 2), np.int64)
    near_uv = np.zeros((n, 2))
    d1 = img["depth1"]
    H1, W1 = d1.shape[:2]
    q = P - c
    for i in range(grid):
        for j in range(grid):
            f = hemi_oct_decode(np.array([i, j]) / (grid - 1))
            r, u = frame_basis(f)
            uv = np.stack([q @ r * (0.5 / ext[0]) + 0.5, q @ u * (0.5 / ext[1]) + 0.5], 1)
            z = q @ f / R
            inside = np.all((uv >= 0) & (uv <= 1), 1)
            tx = np.clip(((i + np.clip(uv[:, 0], 0, 1)) / grid * W1).astype(np.int64), 0, W1 - 1)
            ty = np.clip(((j + np.clip(uv[:, 1], 0, 1)) / grid * H1).astype(np.int64), 0, H1 - 1)
            dz = d1[ty, tx]
            h = dz[:, 0] * 2 - 1
            cov = dz[:, 1]
            gap = np.where(inside & (cov > 0.02), h - z, np.inf)
            seen = gap <= tol
            w = np.where(seen, np.abs(Nrm @ f) + 0.05, -1.0)
            better = w > best_w
            best_w[better] = w[better]
            best_cell[better] = (i, j)
            best_uv[better] = uv[better]
            closer = gap < near_gap
            near_gap[closer] = gap[closer]
            near_cell[closer] = (i, j)
            near_uv[closer] = uv[closer]
    interior = best_w < 0
    cell = np.where(interior[:, None], near_cell, best_cell)
    uv = np.where(interior[:, None], near_uv, best_uv)
    uv = np.clip(uv, 0, 1)

    def fetch(im):
        H, W = im.shape[:2]
        x = np.clip(((cell[:, 0] + uv[:, 0]) / grid * W).astype(np.int64), 0, W - 1)
        y = np.clip(((cell[:, 1] + uv[:, 1]) / grid * H).astype(np.int64), 0, H - 1)
        return im[y, x]

    return fetch(img[0]), fetch(img[3]), interior


# ------------------------------------------------------------------------------------- order


def strat_order(P, rng, levels=12):
    """Progressive stratified order: per grid level, one new surfel in every cell that has none."""
    lo, hi = P.min(0), P.max(0)
    ext = (hi - lo).max() * 1.0001
    n = len(P)
    chosen = np.zeros(n, bool)
    order = []
    starts = []
    for lev in range(levels):
        cells = 1 << lev
        key = np.floor((P - lo) / ext * cells).astype(np.int64)
        cid = (key[:, 0] * cells + key[:, 1]) * cells + key[:, 2]
        have = np.unique(cid[chosen])
        cand = np.flatnonzero(~chosen & ~np.isin(cid, have))
        if len(cand) == 0:
            starts.append(len(order) and sum(len(o) for o in order))
            continue
        cand = rng.permutation(cand)
        _, first = np.unique(cid[cand], return_index=True)
        pick = rng.permutation(cand[first])
        starts.append(sum(len(o) for o in order))
        order.append(pick)
        chosen[pick] = True
    rest = rng.permutation(np.flatnonzero(~chosen))
    order.append(rest)
    return np.concatenate(order), starts


# ------------------------------------------------------------------------------------- write


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--pack", required=True)
    ap.add_argument("--variant", type=int, default=4)
    ap.add_argument("--count", type=int, default=1 << 20)
    ap.add_argument("--order", default="strat", choices=["strat", "random"])
    ap.add_argument("--tol", type=float, default=0.02, help="how far behind a frame's baked surface a surfel still counts as seen (plant radii)")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    t0 = time.time()
    pack = json.load(open(os.path.join(a.pack, "pack.json")))
    var = pack["variants"][a.variant]
    rng = np.random.default_rng(a.seed)
    meshes, trees = mtree_io.read(os.path.join(a.pack, var["mesh"]))
    P, Nrm, leaf, area = sample_mesh(meshes, trees[0], a.count, rng)
    print(f"{var['name']}: {len(P):,} samples over {area:.1f} m^2 ({leaf.mean() * 100:.1f}% leaf), {time.time() - t0:.1f} s", flush=True)
    grid, res, img = read_atlas(os.path.join(a.pack, var["atlas"]))
    albedo, vis, interior = bake(P, Nrm, var, grid, res, img, a.tol)
    print(f"baked from the atlas: {interior.sum():,} interior ({interior.mean() * 100:.1f}%), {time.time() - t0:.1f} s", flush=True)
    if a.order == "strat":
        order, starts = strat_order(P, rng)
    else:
        order, starts = rng.permutation(len(P)), []
    P, Nrm, albedo, vis, interior, leaf = P[order], Nrm[order], albedo[order], vis[order], interior[order], leaf[order]
    lo, hi = P.min(0), P.max(0)
    qp = np.clip(np.round((P - lo) / (hi - lo) * 65535), 0, 65535).astype(np.uint32)
    on = np.clip(np.round(oct_encode(Nrm) * 127), -127, 127).astype(np.int32) & 255
    u8 = lambda x: np.clip(np.round(x * 255), 0, 255).astype(np.uint32)
    rec = np.zeros((len(P), 4), np.uint32)
    rec[:, 0] = qp[:, 0] | qp[:, 1] << 16
    rec[:, 1] = qp[:, 2] | (on[:, 0].astype(np.uint32) | on[:, 1].astype(np.uint32) << 8) << 16
    A = u8(albedo)
    rec[:, 2] = A[:, 0] | A[:, 1] << 8 | A[:, 2] << 16 | A[:, 3] << 24
    V = u8(vis)
    rec[:, 3] = V[:, 0] | V[:, 1] << 8 | V[:, 2] << 16 | V[:, 3] << 24
    st = (list(starts[2:6]) + [0, 0, 0, 0])[:4]
    cover = img["cover"].astype("<f4")
    head = b"SISF" + struct.pack("<3I3f3ffIII4II", 1, len(P), a.variant, *lo, *hi, area, int(interior.sum()), 0 if a.order == "strat" else 1, int(leaf.sum()), *st, len(cover))
    assert len(head) <= 96
    head = head.ljust(96, b"\0")
    os.makedirs(os.path.dirname(os.path.abspath(a.out)), exist_ok=True)
    with open(a.out, "wb") as f:
        f.write(head)
        f.write(cover.tobytes())
        f.write(rec.astype("<u4").tobytes())
    print(f"frame coverage: mean {cover.mean():.3f}, {cover.min():.3f} .. {cover.max():.3f}")
    print(f"{a.out}: {os.path.getsize(a.out) / 1e6:.1f} MB; grid level starts {starts}; {time.time() - t0:.1f} s")


if __name__ == "__main__":
    main()
