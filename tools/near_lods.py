"""Build the reduced meshes the `near` technique draws, from a pack's full-detail .mtree files.

    python tools/near_lods.py --pack <packs>/temperate8 --out packs/temperate8 [--link] [--stage DIR]

The pack's meshes have no levels of detail (web/README.md): a tree is a trunk and a few hundred
copies of a handful of branch meshes, each branch 20,000 to 250,000 triangles with every leaf
modelled (0.2 mm2 a triangle), 3 to 120 million triangles a tree once placed. The desktop traces
them; a rasteriser cannot draw them. This tool writes, per variant, `near_NN.bin`: every unique
mesh of the plant at a chain of levels, and the plant's parts.

A level is the mesh with its vertices merged on a grid of `cell` metres, leaf by leaf:

  * vertices are merged only within one connected piece of the mesh (a leaf, a twig) and one
    quarter-tile of the texture, so leaves never weld together and texture seams stay seams;
  * a piece that the grid would lose (it comes out with under 60% of its area, or is under 2.5
    cells long) becomes a card instead: the rectangle of its two main axes (a second one across
    it if the piece is a rod, not a sheet), showing the texture at one point of the piece's own
    surface chosen by area (so its colour is one the piece has, and the mean over cards is the
    piece's mean colour);
  * every vertex carries `cover` = the piece's true area over the area of what stands for it.
    The shader draws the piece with that opacity (by alpha test, alpha to coverage or a
    stochastic threshold: the technique's leaf modes), so foliage does not thin or fatten with
    distance on average.

Level 0 is the mesh as it is. The technique picks, per part and frame, the coarsest level whose
cell is under a given number of pixels.

File (little-endian): "SINR", u32 version 1, u32 meshes, u32 parts, u32 levels, u32 vertices,
u32 indices, f32 mean translucency (blue of the NT map), f32 foliage brightness scale, u32 0;
per mesh (24 bytes): u32 first level, u32 level count, f32 centre x y z, f32 radius;
per level (16 bytes): u32 first index, u32 index count, u32 base vertex, f32 cell (m; 0 = as modelled);
per part (56 bytes): u32 mesh, f32 x 12 (3 x 4, row major), f32 largest axis scale;
vertices (24 bytes): f32 x 3 position, u8 x 4 (normal octahedral x, y; flags: bit 7 leaf, bits 0..5
the leaf's number; cover), f32 x 2 uv;  indices u32 (relative to the level's base vertex).

`--link` also hard-links the source pack's files into --out, so --out is a complete pack folder
(SI_WEB_PACKS = its parent) without copying 1.4 GB.
"""
import argparse
import json
import os
import struct
import sys
import time

import numpy as np
import scipy.sparse as sp
import scipy.sparse.csgraph as cg

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "tools"))
import mtree_io  # noqa: E402

CELLS = [0.001, 0.002, 0.004, 0.008, 0.016, 0.032, 0.064, 0.128]


def tri_area(pos, idx):
    p = pos[idx]
    return 0.5 * np.linalg.norm(np.cross(p[:, 1] - p[:, 0], p[:, 2] - p[:, 0]), axis=1)


def oct_encode(n):
    n = n / np.maximum(np.abs(n).sum(1, keepdims=True), 1e-12)
    p = n[:, [0, 2]].copy()
    neg = n[:, 1] < 0
    s = np.where(p >= 0, 1.0, -1.0)
    q = (1.0 - np.abs(p[:, ::-1])) * s
    p[neg] = q[neg]
    return np.clip(np.round(p * 127.0 + 128.0), 1, 255).astype(np.uint8)


class Mesh:
    """One unique mesh with what the levels need: its pieces and their areas."""

    def __init__(self, m):
        self.pos = np.ascontiguousarray(m["pos"], np.float32)
        nl = np.linalg.norm(m["nrm"], axis=1, keepdims=True)
        self.nrm = (m["nrm"] / np.maximum(nl, 1e-12)).astype(np.float32)
        self.uv = np.ascontiguousarray(m["uv"], np.float32)
        self.idx = np.ascontiguousarray(m["idx"], np.int64)
        nv = len(self.pos)
        # per vertex: leaf bit and leaf number, from a triangle that uses it
        flag = np.zeros(nv, np.uint8)
        mat = m["mat"].astype(np.uint8)
        f = (np.where((mat & 3) == 1, 128, 0) | ((mat >> 2) & 63)).astype(np.uint8)
        for k in range(3):
            flag[self.idx[:, k]] = f
        self.flag = flag
        i = self.idx
        g = sp.coo_matrix((np.ones(len(i) * 2, np.int8), (np.r_[i[:, 0], i[:, 1]], np.r_[i[:, 1], i[:, 2]])), shape=(nv, nv))
        self.ncomp, self.comp = cg.connected_components(g, directed=False)
        self.tcomp = self.comp[i[:, 0]]
        self.area = tri_area(self.pos, i)
        self.carea = np.bincount(self.tcomp, weights=self.area, minlength=self.ncomp)
        self._cards = None
        self.rand = np.random.default_rng(0x51A7).random(self.ncomp)

    def card_frames(self):
        """Per piece: centre, axes (longest first), half extents along them, and the affine uv fits."""
        if self._cards is not None:
            return self._cards
        nc = self.ncomp
        i = self.idx
        w = self.area + 1e-12
        cen = self.pos[i].mean(1)
        sw = np.bincount(self.tcomp, weights=w, minlength=nc)
        sw = np.maximum(sw, 1e-30)  # (a vertex no triangle uses is a piece of its own, with no area)
        c = np.stack([np.bincount(self.tcomp, weights=w * cen[:, k], minlength=nc) for k in range(3)], 1) / sw[:, None]
        # covariance from the vertices of every triangle (weighted by its area)
        cov = np.zeros((nc, 3, 3))
        for k in range(3):
            d = self.pos[i[:, k]] - c[self.tcomp]
            for a in range(3):
                for b in range(a, 3):
                    cov[:, a, b] += np.bincount(self.tcomp, weights=w * d[:, a] * d[:, b], minlength=nc)
        for a in range(3):
            for b in range(a):
                cov[:, a, b] = cov[:, b, a]
        ev, evec = np.linalg.eigh(np.nan_to_num(cov / (3.0 * sw[:, None, None])).astype(np.float64) + np.eye(3)[None] * 1e-18)
        axes = evec[:, :, ::-1].transpose(0, 2, 1)  # (piece, axis, xyz), longest first
        ev = ev[:, ::-1]
        # extents along the axes, from the vertices
        d = self.pos - c[self.comp]
        proj = np.einsum("vk,vak->va", d, axes[self.comp])
        order = np.argsort(self.comp, kind="stable")
        starts = np.searchsorted(self.comp[order], np.arange(nc))
        lo = np.minimum.reduceat(proj[order], starts, axis=0)
        hi = np.maximum.reduceat(proj[order], starts, axis=0)
        # mean normal of the piece, and the mean of the vertices' flags' first
        nsum = np.stack([np.bincount(self.comp, weights=self.nrm[:, k], minlength=nc) for k in range(3)], 1)
        first = order[starts]
        # affine fit of uv over (1, x, y) and over (1, x, z): batched normal equations
        fits = []
        for second in (1, 2):
            X = np.stack([np.ones(len(proj)), proj[:, 0], proj[:, second]], 1)
            A = np.zeros((nc, 3, 3))
            B = np.zeros((nc, 3, 2))
            for a in range(3):
                for b in range(3):
                    A[:, a, b] = np.bincount(self.comp, weights=X[:, a] * X[:, b], minlength=nc)
                for b in range(2):
                    B[:, a, b] = np.bincount(self.comp, weights=X[:, a] * self.uv[:, b], minlength=nc)
            A += np.eye(3)[None] * (1e-9 + 1e-6 * np.trace(A, axis1=1, axis2=2)[:, None, None])
            fits.append(np.linalg.solve(A, B))
        # one point of each piece's own surface, chosen by area: a card shows the texture there
        # (an affine fit over a twig reaches into the bark and fill around the needles: the
        # pine's leaf texture has no alpha and is mostly brown), so its colour is one the piece
        # really has, and over many cards the piece's mean
        rng = np.random.default_rng(0x5EED)
        uv_pick = np.zeros((nc, 2))
        tuv = self.uv[i].mean(1)
        order_t = np.argsort(self.tcomp, kind="stable")
        tc_sorted = self.tcomp[order_t]
        cum = np.cumsum(w[order_t])
        st = np.searchsorted(tc_sorted, np.arange(nc))
        en = np.searchsorted(tc_sorted, np.arange(nc), side="right")
        has = en > st
        base = np.where(st > 0, cum[np.maximum(st - 1, 0)], 0.0)
        target = base + rng.random(nc) * (cum[np.maximum(en - 1, 0)] - base)
        pick = np.clip(np.searchsorted(cum, target), st, np.maximum(en - 1, st))
        uv_pick[has] = tuv[order_t[pick[has]]]
        self._cards = dict(c=c, axes=axes, ev=ev, lo=lo, hi=hi, nsum=nsum, first=first, fits=fits, uv=uv_pick)
        return self._cards

    def level(self, cell):
        """(pos, oct normal + flag + cover, uv, idx) of the mesh on a grid of `cell` metres."""
        key_cell = np.floor(self.pos / cell).astype(np.int64)
        key_uv = np.floor(self.uv * 4.0).astype(np.int64)
        key = np.concatenate([self.comp[:, None].astype(np.int64), key_cell, key_uv], 1)
        _, inv = np.unique(key, axis=0, return_inverse=True)
        inv = inv.reshape(-1)
        nv = int(inv.max()) + 1 if len(inv) else 0
        cnt = np.bincount(inv, minlength=nv).astype(np.float64)
        mean = lambda a: np.stack([np.bincount(inv, weights=a[:, k], minlength=nv) for k in range(a.shape[1])], 1) / cnt[:, None]
        pos, nrm, uv = mean(self.pos), mean(self.nrm), mean(self.uv)
        rep = np.zeros(nv, np.int64)
        rep[inv] = np.arange(len(inv))
        flag, vcomp = self.flag[rep], self.comp[rep]
        idx = inv[self.idx]
        ok = (idx[:, 0] != idx[:, 1]) & (idx[:, 1] != idx[:, 2]) & (idx[:, 0] != idx[:, 2])
        idx, tcomp = idx[ok], self.tcomp[ok]
        # the same triangle twice (two sheets merged into one): keep one
        _, uniq = np.unique(np.sort(idx, axis=1), axis=0, return_index=True)
        idx, tcomp = idx[uniq], tcomp[uniq]
        a2 = np.bincount(tcomp, weights=tri_area(pos, idx), minlength=self.ncomp)

        f = self.card_frames()
        ext = f["hi"] - f["lo"]
        card = ((a2 < 0.6 * self.carea) | (ext[:, 0] < 2.5 * cell)) & (self.carea > 0)
        keep = ~card[tcomp]
        idx = idx[keep]
        cover = np.clip(self.carea / np.maximum(a2, 1e-20), 0.0, 1.0)

        # drop the vertices nothing uses any more
        used = np.zeros(nv, bool)
        used[idx.reshape(-1)] = True
        remap = np.cumsum(used) - 1
        idx = remap[idx]
        pos, nrm, uv, flag, vcov = pos[used], nrm[used], uv[used], flag[used], cover[vcomp[used]]

        # ---- cards
        # Pieces smaller than a cell are thinned (Cook, Halstead, Planck, Ryu 2007, "Stochastic
        # simplification of aggregate detail"): a share `f` of them is kept, each grown to 1 / f
        # of its area, so what stands is about a cell across and the total area is unchanged.
        # The choice is the piece's own random number: what a coarser level keeps, a finer keeps.
        size = np.sqrt(np.maximum(ext[:, 0] * ext[:, 1], 1e-12))
        share = np.clip((size / cell) ** 2, 1.0 / 64.0, 1.0)
        card &= self.rand < share
        ci = np.nonzero(card)[0]
        if len(ci):
            grow = (1.0 / np.sqrt(share[ci]))[:, None]
            c, ax, lo, hi = f["c"][ci], f["axes"][ci], f["lo"][ci], f["hi"][ci]
            mid, half = (lo + hi) * 0.5, (hi - lo) * 0.5 * grow
            lo, hi = mid - half, mid + half
            e = np.maximum(hi - lo, 1e-5)
            rod = e[:, 2] > 0.5 * e[:, 1]
            n = f["nsum"][ci]
            n = np.where(np.linalg.norm(n, axis=1, keepdims=True) > 1e-6, n, ax[:, 2])
            n /= np.linalg.norm(n, axis=1, keepdims=True)
            area = self.carea[ci]
            parts = []
            for second, sel, nrm_c in ((1, np.ones(len(ci), bool), n), (2, rod, None)):
                if not sel.any():
                    continue
                s = np.nonzero(sel)[0]
                fit = f["fits"][second - 1][ci[s]]  # (n, 3, 2)
                corners = []
                for (u, v) in ((0, 0), (1, 0), (1, 1), (0, 1)):
                    x = np.where(u, hi[s, 0], lo[s, 0])
                    y = np.where(v, hi[s, second], lo[s, second])
                    p = c[s] + ax[s, 0] * x[:, None] + ax[s, second] * y[:, None]
                    t = f["uv"][ci[s]].astype(np.float32)
                    corners.append((p, t))
                rect = e[s, 0] * e[s, second]
                # a sheet: its area over the rectangle's. A rod: solid from the side (its two
                # rectangles cross), so each stands for the rod's silhouette.
                cov_c = np.where(rod[s], 1.0, np.clip(area[s] / rect, 0.0, 1.0))
                nn = nrm_c[s] if nrm_c is not None else np.cross(ax[s, 0], ax[s, 1])
                parts.append((corners, cov_c, nn, self.flag[f["first"][ci[s]]]))
            for corners, cov_c, nn, fl in parts:
                base = len(pos)
                k = len(cov_c)
                pos = np.concatenate([pos] + [p for p, _ in corners])
                uv = np.concatenate([uv] + [t for _, t in corners])
                nrm = np.concatenate([nrm] + [nn] * 4)
                flag = np.concatenate([flag] + [fl] * 4)
                vcov = np.concatenate([vcov] + [cov_c] * 4)
                q = base + np.arange(k)
                quad = np.stack([q, q + k, q + 2 * k, q, q + 2 * k, q + 3 * k], 1).reshape(-1, 3)
                idx = np.concatenate([idx, quad])
        return pack_vertices(pos, nrm, uv, flag, vcov), idx.astype(np.uint32)

    def original(self):
        return pack_vertices(self.pos, self.nrm, self.uv, self.flag, np.ones(len(self.pos))), self.idx.astype(np.uint32)


VERTEX = np.dtype([("pos", "<f4", 3), ("oct", "u1", 2), ("flag", "u1"), ("cover", "u1"), ("uv", "<f4", 2)])


def pack_vertices(pos, nrm, uv, flag, cover):
    v = np.zeros(len(pos), VERTEX)
    v["pos"] = pos
    nl = np.linalg.norm(nrm, axis=1, keepdims=True)
    v["oct"] = oct_encode(np.where(nl > 1e-9, nrm / np.maximum(nl, 1e-12), [0.0, 1.0, 0.0]))
    v["flag"] = flag
    v["cover"] = np.clip(np.round(cover * 255.0), 1, 255)
    v["uv"] = uv
    return v


def nt_mean_blue(species_json):
    """Mean blue of the species' foliage NT map (its translucency) over the texels that are
    opaque in the colour map, all of them if that has no alpha: as the desktop takes it
    (src/textures.rs stats)."""
    try:
        from PIL import Image
        Image.MAX_IMAGE_PIXELS = None
        tex = json.load(open(species_json))["textures"]
        # (every second texel; no resize: Pillow weights colour by alpha when it shrinks RGBA)
        nt = np.asarray(Image.open(tex["foliage_nt"]).convert("RGBA"))[::2, ::2, 2]
        ca = np.asarray(Image.open(tex["foliage_ca"]).convert("RGBA"))[::2, ::2, 3]
        if ca.shape != nt.shape:
            return float(nt.mean() / 255.0) or 0.33
        mask = ca > 128
        b = nt[mask] if mask.any() else nt
        return float(b.mean() / 255.0) or 0.33  # (an empty map: the desktop's fallback)
    except Exception as e:  # (no source textures: the desktop's fallback)
        print("   (no translucency statistics:", e, ")")
        return 0.33


def build(pack, out, variant, v, lum, stage, min_gain):
    t0 = time.time()
    meshes, trees = mtree_io.read(os.path.join(pack, v["mesh"]))
    tree = trees[0]
    mesh_rows, level_rows, vert_chunks, idx_chunks = [], [], [], []
    nvert = nidx = 0
    placed = np.zeros(len(CELLS) + 1, np.int64)
    use = np.bincount([m for m, _ in tree["parts"]], minlength=len(meshes))
    for mi, m in enumerate(meshes):
        M = Mesh(m)
        lo, hi = M.pos.min(0), M.pos.max(0)
        centre = (lo + hi) * 0.5
        radius = float(np.linalg.norm(M.pos - centre, axis=1).max())
        first = len(level_rows)
        verts, idx = M.original()
        chain = [(0.0, verts, idx)]
        for cell in CELLS:
            lv, li = M.level(cell)
            # (a level that does not save a quarter of the triangles is not worth a switch)
            if len(li) <= min_gain * len(chain[-1][2]):
                chain.append((cell, lv, li))
            else:
                chain.append((cell, chain[-1][1], chain[-1][2]))
        prev = None
        for k, (cell, lv, li) in enumerate(chain):
            placed[k] += len(li) * use[mi]
            if prev is not None and li is prev[2]:
                level_rows.append((level_rows[-1][0], level_rows[-1][1], level_rows[-1][2], cell))
            else:
                level_rows.append((nidx, li.size, nvert, cell))
                vert_chunks.append(lv)
                idx_chunks.append(li.reshape(-1))
                nvert += len(lv)
                nidx += li.size
            prev = (cell, lv, li)
        mesh_rows.append((first, len(chain), centre, radius))
    sp_name = v["species"]
    kind_grass = v["kind"] == "grass"
    k = lum.get(sp_name, 0.0)
    scale = float(np.clip((0.085 if kind_grass else 0.09) / k, 0.12, 1.6)) if k > 0 else 1.0
    tb = nt_mean_blue(os.path.join(stage, "assets", "species", sp_name + ".json")) if stage else 0.33
    name = f"near_{variant:02d}.bin"
    with open(os.path.join(out, name), "wb") as f:
        f.write(b"SINR" + struct.pack("<IIIIIIffI", 1, len(mesh_rows), len(tree["parts"]), len(level_rows), nvert, nidx, tb, scale, 0))
        for first, n, c, r in mesh_rows:
            f.write(struct.pack("<II4f", first, n, c[0], c[1], c[2], r))
        for a, b, c, cell in level_rows:
            f.write(struct.pack("<IIIf", a, b, c, cell))
        for mesh, xf in tree["parts"]:
            s = float(np.linalg.norm(xf[:, :3], axis=0).max())
            f.write(struct.pack("<I", mesh) + np.asarray(xf, "<f4").tobytes() + struct.pack("<f", s))
        for c in vert_chunks:
            f.write(c.tobytes())
        for c in idx_chunks:
            f.write(c.astype("<u4").tobytes())
    size = os.path.getsize(os.path.join(out, name))
    print(f"{variant} {v['name']:<30} meshes {len(meshes):3d} parts {len(tree['parts']):5d}  {size / 1e6:7.1f} MB  brightness x{scale:.2f} translucency {tb:.2f}  {time.time() - t0:.0f} s")
    print("   placed triangles per level (as modelled, then " + ", ".join(f"{c * 1000:.0f} mm" for c in CELLS) + "):")
    print("   " + "  ".join(f"{int(p):,}" for p in placed))
    return dict(file=name, bytes=size, placed_triangles=[int(p) for p in placed], brightness=scale, translucency=tb)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--pack", required=True, help="the source pack folder (with pack.json and mesh_NN.mtree)")
    ap.add_argument("--out", required=True, help="where near_NN.bin go")
    ap.add_argument("--stage", default=os.environ.get("SI_WEB_STAGE", ""), help="the staging folder (for the species' source textures: translucency statistics)")
    ap.add_argument("--link", action="store_true", help="hard-link the source pack's files into --out")
    ap.add_argument("--only", default="", help="variant numbers, comma separated")
    ap.add_argument("--min-gain", type=float, default=0.75)
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    pack = json.load(open(os.path.join(a.pack, "pack.json")))
    if a.link and os.path.abspath(a.pack) != os.path.abspath(a.out):
        for name in os.listdir(a.pack):
            src, dst = os.path.join(a.pack, name), os.path.join(a.out, name)
            if os.path.isfile(src) and not os.path.exists(dst):
                os.link(src, dst)
    lum = {}
    tj = os.path.join(a.pack, "textures.json")
    if os.path.exists(tj):
        lum = {s["species"]: s["foliage_luminance"] for s in json.load(open(tj))["species"]}
    only = [int(x) for x in a.only.split(",") if x]
    info = {}
    path = os.path.join(a.out, "near.json")
    if os.path.exists(path):
        info = json.load(open(path)).get("variants", {})
    for i, v in enumerate(pack["variants"]):
        if only and i not in only:
            continue
        info[str(i)] = build(a.pack, a.out, i, v, lum, a.stage, a.min_gain)
    json.dump(dict(cells=[0.0] + CELLS, variants=info), open(path, "w"), indent=1)


if __name__ == "__main__":
    main()
