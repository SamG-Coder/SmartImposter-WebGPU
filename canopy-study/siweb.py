"""Readers for the web pack (web/README.md, "The pack format") and the maths shared by the canopy
study's tools: plants, scene records, terrain heights, impostor atlases (BC3 / BC5 decoded with
numpy), the benchmark camera, and the hemi-octahedral frame directions.

Nothing here needs the GPU.
"""
import json
import os
import struct

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
WEB = os.path.dirname(HERE)
PACKS = os.environ.get("SI_WEB_PACKS") or os.path.join(WEB, "packs")
OUT = os.path.join(HERE, "results")


def pack_dir(name="temperate8"):
    return os.path.join(PACKS, name)


def load_pack(name="temperate8"):
    return json.load(open(os.path.join(pack_dir(name), "pack.json")))


# ------------------------------------------------------------------------------------ scene

UPRIGHT = np.dtype([("pos", "<f4", 3), ("scale", "<f4"), ("yaw", "<f4"), ("data", "<u4")])


class Scene:
    def __init__(self, pack, scene_name, pack_name="temperate8"):
        s = next(x for x in pack["scenes"] if x["name"] == scene_name)
        path = os.path.join(pack_dir(pack_name), s["file"])
        head = open(path, "rb").read(48)
        assert head[:4] == b"SISC"
        self.trees, self.n_upright, self.n_tilted = struct.unpack_from("<3I", head, 8)
        self.radius = struct.unpack_from("<f", head, 20)[0]
        self.far_res = struct.unpack_from("<I", head, 32)[0]
        self.upright = np.memmap(path, dtype=UPRIGHT, mode="r", offset=48, shape=(self.n_upright,))
        self.far_off = 48 + self.n_upright * 24 + self.n_tilted * 32
        self.path = path

    def tree_records(self):
        """The plants of kind tree: positions (n, 3), scale, variant."""
        t = self.upright[: self.trees]
        return np.asarray(t["pos"]), np.asarray(t["scale"]), np.asarray(t["data"] & 0xFF)

    def far_mask(self):
        return np.memmap(self.path, dtype=np.uint8, mode="r", offset=self.far_off, shape=(self.far_res, self.far_res, 4))


# ---------------------------------------------------------------------------------- terrain


class Terrain:
    def __init__(self, pack_name="temperate8"):
        b = open(os.path.join(pack_dir(pack_name), "terrain.bin"), "rb").read()
        assert b[:4] == b"SITR"
        n = struct.unpack_from("<I", b, 8)[0]
        self.n = n
        self.half = struct.unpack_from("<f", b, 12)[0]
        self.xs = np.frombuffer(b, "<f4", n, 32).astype(np.float64)
        self.h = np.frombuffer(b, "<f4", n * n, 32 + n * 4).reshape(n, n)
        self.depth = np.frombuffer(b, "<f4", n * n, 32 + n * 4 + n * n * 4).reshape(n, n)

    def _interp(self, v, x, z):
        x, z = np.asarray(x, np.float64), np.asarray(z, np.float64)
        n = self.n
        i = np.clip(np.searchsorted(self.xs, x, side="right"), 1, n - 1) - 1
        j = np.clip(np.searchsorted(self.xs, z, side="right"), 1, n - 1) - 1
        u = np.clip((x - self.xs[i]) / (self.xs[i + 1] - self.xs[i]), 0, 1)
        w = np.clip((z - self.xs[j]) / (self.xs[j + 1] - self.xs[j]), 0, 1)
        a, b_, c, d = v[j, i], v[j, i + 1], v[j + 1, i], v[j + 1, i + 1]
        lo = a + (b_ - a) * u + (c - a) * w
        hi = d + (c - d) * (1 - u) + (b_ - d) * (1 - w)
        return np.where(u + w <= 1, lo, hi)

    def height(self, x, z):
        """The bed, on the mesh's own triangles (pack.rs Terrain::height_at)."""
        return self._interp(self.h, x, z)

    def surface(self, x, z):
        return self.height(x, z) + self._interp(self.depth, x, z)


# ----------------------------------------------------------------------------------- camera


def cam_basis(yaw_deg, pitch_deg):
    y, p = np.radians(yaw_deg), np.radians(pitch_deg)
    f = np.array([np.sin(y) * np.cos(p), np.sin(p), -np.cos(y) * np.cos(p)])
    r = np.cross(f, [0, 1, 0])
    r /= np.linalg.norm(r)
    return r, np.cross(r, f), f


def pixel_rays(cam, w=1920, h=1080, fov_deg=60.0):
    """Unit view rays of every pixel centre: (h, w, 3). cam = x, y, z, yaw, pitch."""
    r, u, f = cam_basis(cam[3], cam[4])
    t = np.tan(np.radians(fov_deg) / 2)
    xs = ((np.arange(w) + 0.5) / w * 2 - 1) * t * (w / h)
    ys = (1 - (np.arange(h) + 0.5) / h * 2) * t
    d = f[None, None, :] + xs[None, :, None] * r[None, None, :] + ys[:, None, None] * u[None, None, :]
    return d / np.linalg.norm(d, axis=-1, keepdims=True)


def sun_dir(az_deg, el_deg):
    az, el = np.radians(az_deg), np.radians(el_deg)
    return np.array([np.cos(el) * np.sin(az), np.sin(el), -np.cos(el) * np.cos(az)])


# ---------------------------------------------------------------------------- octahedral maps


def hemi_oct_decode(uv):
    o = np.asarray(uv, np.float64) * 2 - 1
    px, pz = (o[..., 0] + o[..., 1]) * 0.5, (o[..., 0] - o[..., 1]) * 0.5
    v = np.stack([px, 1 - np.abs(px) - np.abs(pz), pz], -1)
    return v / np.linalg.norm(v, axis=-1, keepdims=True)


def hemi_oct_encode(d):
    d = np.array(d, np.float64)
    d[..., 1] = np.maximum(d[..., 1], 0)
    d = d / (np.abs(d[..., 0]) + d[..., 1] + np.abs(d[..., 2]))[..., None]
    return np.stack([d[..., 0] + d[..., 2], d[..., 0] - d[..., 2]], -1) * 0.5 + 0.5


def oct_decode(e):
    e = np.asarray(e, np.float64)
    x, z = e[..., 0], e[..., 1]
    y = 1 - np.abs(x) - np.abs(z)
    neg = y < 0
    sx, sz = np.where(x >= 0, 1.0, -1.0), np.where(z >= 0, 1.0, -1.0)
    x2 = np.where(neg, (1 - np.abs(z)) * sx, x)
    z2 = np.where(neg, (1 - np.abs(x)) * sz, z)
    v = np.stack([x2, y, z2], -1)
    return v / np.linalg.norm(v, axis=-1, keepdims=True)


def frame_dirs(n=12):
    """Direction of frame (i, j): result[j, i] (3,)."""
    g = np.arange(n) / (n - 1)
    uv = np.stack(np.meshgrid(g, g, indexing="xy"), -1)  # [j, i] = (i, j) / (n - 1)
    return hemi_oct_decode(uv)


def frame_basis(f):
    up = np.array([0.0, 0.0, -1.0]) if abs(f[1]) > 0.999 else np.array([0.0, 1.0, 0.0])
    r = np.cross(up, f)
    r /= np.linalg.norm(r)
    return r, np.cross(f, r)


# ------------------------------------------------------------------------------- BC decoding


def _bc4(blocks):
    """(n, 8) uint8 BC4 blocks -> (n, 4, 4) float 0..1."""
    a0 = blocks[:, 0].astype(np.float64)
    a1 = blocks[:, 1].astype(np.float64)
    bits = np.zeros(len(blocks), np.uint64)
    for k in range(6):
        bits |= blocks[:, 2 + k].astype(np.uint64) << np.uint64(8 * k)
    idx = np.stack([(bits >> np.uint64(3 * k)) & np.uint64(7) for k in range(16)], 1).astype(np.int64)
    pal = np.zeros((len(blocks), 8))
    pal[:, 0], pal[:, 1] = a0, a1
    gt = a0 > a1
    for k in range(1, 7):
        pal[:, k + 1] = np.where(gt, ((7 - k) * a0 + k * a1) / 7, ((5 - k) * a0 + k * a1) / 5 if k < 5 else (0.0 if k == 5 else 255.0))
    return (np.take_along_axis(pal, idx, 1) / 255.0).reshape(-1, 4, 4)


def _bc1_colour(blocks):
    """(n, 8) uint8 colour blocks as BC3 stores them (always four colours) -> (n, 4, 4, 3) 0..1."""
    c0 = blocks[:, 0].astype(np.uint32) | blocks[:, 1].astype(np.uint32) << 8
    c1 = blocks[:, 2].astype(np.uint32) | blocks[:, 3].astype(np.uint32) << 8

    def rgb(c):
        return np.stack([((c >> 11) & 31) / 31.0, ((c >> 5) & 63) / 63.0, (c & 31) / 31.0], -1)

    p0, p1 = rgb(c0), rgb(c1)
    pal = np.stack([p0, p1, (2 * p0 + p1) / 3, (p0 + 2 * p1) / 3], 1)
    bits = blocks[:, 4].astype(np.uint32) | blocks[:, 5].astype(np.uint32) << 8 | blocks[:, 6].astype(np.uint32) << 16 | blocks[:, 7].astype(np.uint32) << 24
    idx = np.stack([(bits >> (2 * k)) & 3 for k in range(16)], 1).astype(np.int64)
    return np.take_along_axis(pal, idx[:, :, None].repeat(3, 2), 1).reshape(-1, 4, 4, 3)


def _unblock(tex, w, h):
    """(n, 4, 4, c) blocks in row order -> (h, w, c)."""
    bw, bh = (w + 3) // 4, (h + 3) // 4
    c = tex.shape[-1]
    return tex.reshape(bh, bw, 4, 4, c).transpose(0, 2, 1, 3, 4).reshape(bh * 4, bw * 4, c)[:h, :w]


class Atlas:
    """One variant's atlas file. `image(i, level)` decodes one image: 0 albedo + AO (h, w, 4),
    1 normal xy (h, w, 2), 2 height + coverage (h, w, 2), 3 visibility (h, w, 4)."""

    def __init__(self, path):
        self.b = np.fromfile(path, np.uint8)
        b = self.b.tobytes()[:32]
        assert b[:4] == b"SIAT"
        self.grid, self.rx, self.ry, self.mips, n = struct.unpack_from("<5I", b, 8)
        table = self.b[32 : 32 + n * 32].tobytes()
        self.regions = {}
        for k in range(n):
            img, lvl, w, h, off, size = struct.unpack_from("<4I2Q", table, k * 32)
            self.regions[(img, lvl)] = (w, h, off, size)

    def image(self, img, level):
        w, h, off, size = self.regions[(img, level)]
        raw = self.b[off : off + size]
        if img in (0, 3):  # BC3: 8 bytes alpha, 8 bytes colour
            blocks = raw.reshape(-1, 16)
            a = _bc4(blocks[:, :8])[..., None]
            rgb = _bc1_colour(blocks[:, 8:])
            return _unblock(np.concatenate([rgb, a], -1), w, h)
        blocks = raw.reshape(-1, 16)  # BC5: two BC4 blocks
        return _unblock(np.stack([_bc4(blocks[:, :8]), _bc4(blocks[:, 8:])], -1), w, h)

    def frame(self, img, level, i, j):
        """Frame (i, j) of an image at a level, rows from the top of the frame's v axis."""
        a = self.image(img, level)
        fw, fh = a.shape[1] // self.grid, a.shape[0] // self.grid
        return a[j * fh : (j + 1) * fh, i * fw : (i + 1) * fw]


def load_atlas(pack, variant_index, pack_name="temperate8"):
    return Atlas(os.path.join(pack_dir(pack_name), pack["variants"][variant_index]["atlas"]))


def tree_variants(pack):
    """Indices of the variants of kind tree."""
    return [i for i, v in enumerate(pack["variants"]) if v["kind"] == "tree"]


def save_json(name, obj):
    os.makedirs(OUT, exist_ok=True)
    path = os.path.join(OUT, name)
    json.dump(obj, open(path, "w"), indent=1, default=float)
    return path
