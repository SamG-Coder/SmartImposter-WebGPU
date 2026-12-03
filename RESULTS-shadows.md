# Sun shadows in WebGPU: results

The desktop engine's sun shadows, trees on trees and trees on the ground, without ray-tracing
hardware. Technique `shadows` (`harness/src/techniques/ts_shadows.rs` and `shadows/`), on top of
the baseline's primary visibility. All at 1920x1080 on this machine's RTX 5080, Edge 158, pack
`temperate8`. Columns as in [RESULTS.md](RESULTS.md); how each number is measured is in
[README.md](README.md).

## The answer in one table

`shadows` with its defaults (2.5D grid of 8 m cells, the tree-top pyramid, the layered march of
one sun-facing frame per tree, 16 coverage thresholds per march, the shadow term averaged while
the camera stands still), against the baseline it is built on:

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| sxp_1m_grid8 | shadows | 1m (994,854 trees) | 1920x1080 | 4.80 / 4.55 | 154 / 192 | **17.63** (0.658) | baseline_1m: 1.56 / 1.41, 33.4 (0.47). Shadow pass 3.22 ms at the worst station, 2.10 on the path. |
| sxp_4m_grid8 | shadows | 4m (4,007,012 trees) | 1920x1080 | 7.73 / 6.83 | 106 / 141 | **17.84** (0.670) | baseline_4m: 3.24 / 2.99, 31.1 (0.44). Shadow pass 4.35 / 2.60 ms. Grid 103 MB, built once in WASM in 0.8 s. |
| sxp_16m_grid8 | shadows | 16m (15,929,825 trees) | 1920x1080 | 14.89 / 13.44 | 61 / 75 | **18.28** (0.633) | baseline_16m: 9.31 / 8.72, 36.2 (0.40). Shadow pass 5.28 / 2.95 ms. Grid 412 MB, built once in WASM in 3.6 to 4.2 s. Just over the 60 fps bar at the worst station (`high`). |

The picture difference against the desktop roughly halves (31-36 down to 18) for 3.2 / 4.5 /
5.6 ms more GPU at the worst station and 3.1 / 3.8 / 4.7 ms on the path (1m / 4m / 16m): the
shadow pass, plus the G-buffer's wider writes. What is left is mostly not the shadow:
the `floor` station (34-38; the desktop draws meshes there, see below), the stand-in ground,
the missing anti-aliasing and the baseline's primary visibility.

### The shadow term on its own (debug view 5)

The same runs in the sun-visibility view against the desktop's (`reference/<scene>/debug5`),
measured by `tools/shadow_compare.py` on the pixels both renderers agree are ground, and on
those both agree are an impostor (from the two LOD views, `debug1`). "8x8": both pictures
averaged over 8 x 8 pixel blocks first, which takes out pixel-scale sampling (the desktop
renders 1281 x 720 and DLSS Ray Reconstruction builds 1920 x 1080 out of 64 frames).

| scene | ground: diff / 8x8 / bias | plants: diff / 8x8 / bias | whole view (compare.py) |
|---|---|---|---|
| 1m | 6.11 / 2.74 / +0.40 | 41.0 / 11.7 / +9.1 | 24.20 (0.726) |
| 4m | 8.14 / 3.10 / +0.78 | 43.5 / 12.3 / +8.3 | 30.87 (0.681) |
| 16m | 13.96 / 8.54 / -5.32 | 42.8 / 11.0 / +7.1 | 34.47 (0.630) |
| the desktop against itself (16 frames vs 64, 1m) | 2.41 / 0.44 / 0.00 | 12.4 / 3.5 / -0.45 | 8.21 |

Per station, on the ground at 1m and 4m, 8x8: `aerial` 0.63 / 0.46, `canopy` 1.05 / 3.78,
`high` 1.31 / 2.60, `far` 1.66 / 1.77, mean bias within +0.4 to +2.4 levels. Two stations are
off for reasons that are not the tree shadow, both checked:

- **`floor`** (ground bias -9 to -45): within 50 m the desktop draws real meshes (grass blades,
  near trunks and crowns, and their shadows); here everything is an impostor. Against the
  desktop with its mesh distance at 0 (`reference/1m/debug5_imp`, impostors only) the floor's
  ground bias goes from -9.7 to -1.3 and its 8x8 error from 4.6 to 2.5. The 16m forest has a
  different stand of trees around the start clearing, whose near-mesh shadows differ more.
- **`ridge`** (ground +4 to +6): the desktop's shadow ray also meets the terrain, and the far
  mountains' ravines are in their own shadow (checked by a difference map: the light blocks
  are the ravines). Tracing the terrain too (`terr=1`) is in the table below as a loser.

**Plants are about 8 levels too light**, and that is mostly primary visibility, not the shadow:
where the desktop's camera ray goes through a crown's gaps to a deeper, shadier layer or to the
next tree, the baseline's quad shows a texel of the front. With the camera ray continued through
the grid wherever the desktop's own march lets it through (30% of plant pixels; `miss=3`), plant
pixels go from 43.5 to 27.1 levels of difference and the bias from +8.3 to -6.0, and the whole
view from 30.87 to 23.23. That is the depth-march session's territory (primary rays); it costs
+6.3 ms here and is not the default.

## Every experiment

4m unless named, stations only (no path) unless a path figure is given. "debug5" in the
picture column is the difference of the sun-visibility view from the desktop's; the lit picture
where one was run. Ground and plants as in the table above (8x8 / bias). The 4m variants ran
against the first default (walk starting at the top level), which gives the same pixels as the
final one; their times are within a few tenths of a millisecond of it (`grid8_v1` 7.74 ms,
`grid8_start0_v1` 7.40 ms).

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| sx_4m_grid8_v1 | shadows | 4m | 1920x1080 | 7.74 | 105 | debug5 30.87 (0.681) | The first default: grid 8 m, pyramid, height byte, 16 thresholds, averaged, walk from the top level. Ground 3.10 / +0.78, plants 12.26 / +8.30. Shadow pass 4.40 worst. 10.1 walk steps, 17 tree references, 2.8 trees entered and 38 atlas reads per ray (canopy, 1m). |
| sx_4m_grid8_start0_v1 | shadows | 4m | 1920x1080 | 7.40 | 111 | debug5 30.87 (0.681) | Walk starting at the finest level and climbing: same pixels, 0.34 ms less. **Kept.** |
| sx_4m_grid8_nohmax | shadows | 4m | 1920x1080 | **236.72** | 4 | debug5 30.87 (0.681) | No height bounds at all: the walk follows the ray to the grid's edge or 10 km, every cell's list read. Same pixels. The pyramid and the stop at the highest top are worth a factor of 30. |
| sx_4m_grid8_cellmax | shadows | 4m | 1920x1080 | 8.78 | 97 | debug5 30.87 (0.681) | A top per cell and the forest's top, no pyramid (one level): same pixels, +1.0 ms. |
| sx_4m_grid8_nohbyte | shadows | 4m | 1920x1080 | 7.84 | 101 | debug5 30.87 (0.681) | Without the per-reference height byte: same pixels, +0.1 ms. Kept (free: the top byte of a 24-bit index). |
| sx_4m_grid4 | shadows | 4m | 1920x1080 | 8.36 | 99 | debug5 30.87 (0.681) | 4 m cells: 10.7 references per plant, 294 MB, built in 2.3 s. Same pixels, slower. |
| sx_4m_grid16 | shadows | 4m | 1920x1080 | 7.93 | 100 | debug5 30.87 (0.681) | 16 m cells: 2.4 references per plant, 47 MB. Same pixels, +0.2 ms. |
| sx_4m_grid32 | shadows | 4m | 1920x1080 | 9.20 | 90 | debug5 30.87 (0.681) | 32 m cells: 1.6 per plant, 29 MB. +1.5 ms: long lists per cell. 8 m is the best of the four. |
| sx_4m_bvh4 | shadows | 4m | 1920x1080 | 10.25 | 82 | debug5 30.87 (0.681) | Linear BVH (Morton order on the ground, split at the highest differing bit, stackless walk by skip links), 4 plants a leaf: **pixel-identical to the grid** (checked at 1m: compare.py 0.00), +2.5 ms. 108 MB, built in 0.7 s in WASM. 73 node visits per ray against the grid's 10 cell steps (canopy, 1m). |
| sx_4m_bvh1 | shadows | 4m | 1920x1080 | 8.83 | 97 | debug5 30.87 (0.681) | 1 plant a leaf: the best BVH, still +1.1 ms over the grid, 284 MB. |
| sx_4m_bvh16 | shadows | 4m | 1920x1080 | 12.49 | 68 | debug5 30.87 (0.681) | 16 a leaf: 41 MB, +4.8 ms. |
| sx_16m_bvh4 | shadows | 16m | 1920x1080 | 18.78 / 15.93 | 49 / 68 | 18.28 (0.633); debug5 34.47 | 16m: the BVH 414 MB and 2.6 s to build, +3.9 ms over the grid, under the 60 fps bar. |
| sx_4m_proj1 | shadows | 4m | 1920x1080 | 6.14 | 118 | debug5 34.96 (0.627) | **Per-tree shadow map, projected not marched**: the receiver dropped onto the sun-facing frame along its axis, one depth+coverage read, blocked with probability (coverage - 0.03) / 0.94. -1.6 ms, but ground 13.62 / +13.05, plants 20.13 / +18.39: far too light. A single read sees one leaf layer; the desktop's march meets several, each with its own chance to stop the light. |
| sx_4m_proj2 | shadows | 4m | 1920x1080 | 5.69 | 132 | debug5 33.60 (0.645) | Projected, with as many layers as the depth behind the baked surface holds (one per 0.12 R, the march's own spacing): the mean comes right (ground bias -0.26) but the pattern does not (ground 8x8 10.51 against 3.10): the projection along the frame's axis is not the sun's ray, and the depth behind the first surface is not where the leaves are. -2 ms; loses on picture. |
| sx_4m_csm4k | shadows | 4m | 1920x1080 | 12.27 | 71 | debug5 50.32 (0.537) | **Control: cascaded shadow maps** of the impostors, 4 cascades of 4096^2 to 4 km (5x per cascade), each plant a sun-facing quad with the frame nearest the sun looked up by two parallax steps, coverage over a half, 2x2 PCF. Shadow maps alone 8.7 ms (every plant in every cascade, no culling). Ground 8.64 / **+21.4**, plants 47.5 / **+51.9**. One binary layer per tree: crowns let light through wherever coverage is under a half, and the lit side of a crown cannot shade its own inside. |
| sx_4m_csm2k | shadows | 4m | 1920x1080 | 11.94 | 73 | debug5 52.49 (0.509) | 2048^2 cascades: same verdict, the maps' cost is the vertices, not the texels. |
| sx_4m_csm8k | shadows | 4m | 1920x1080 | 20.54 | 44 | debug5 49.71 (0.546) | 8192^2, 1.07 GB: no better. Resolution is not the shadow map's problem here. |
| sx_1m_csm4k / sxp | shadows | 1m | 1920x1080 | 6.25 / 6.24 | 125 / 143 | 20.08 (0.593); debug5 36.75 | 1m: lit picture 20.08 against the march's 17.63. |
| sx_16m_csm4k / sxp | shadows | 16m | 1920x1080 | 42.27 / 42.07 | 23 / 23 | 21.71 (0.549); debug5 54.72 | 16m: 32 ms of shadow maps. Without per-cascade culling, out of the question; with it, still the wrong picture. |
| sx_4m_grid8_f3 | shadows | 4m | 1920x1080 | 14.91 | 59 | debug5 30.85 (0.681) | All three frames around the sun marched and blended by weight, instead of one picked by weight: the same converged picture (30.85 against 30.87), twice the cost. The desktop's random pick is right. |
| sx_4m_grid8_ns1 | shadows | 4m | 1920x1080 | 6.46 | 123 | debug5 30.94 (0.680) | One coverage threshold per march (the desktop's own single sample) instead of 16, averaged: the same converged picture, -1.3 ms. In one frame: see the noise rows. |
| sx_4m_grid8_pos0 | shadows | 4m | 1920x1080 | 7.23 | 115 | debug5 31.77 (0.667) | Plant pixels' shadow rays from the baseline's parallax estimate of the texel instead of the desktop's camera march: plants 13.41 against 12.26, -0.5 ms. The march is kept. |
| sx_4m_miss3 | shadows | 4m | 1920x1080 | 15.19 | 58 | debug5 **23.23** (0.751) | Camera rays the desktop's march lets through a crown continued through the grid to the next tree or the ground (terrain height bisection), and the shadow taken there: plants 27.1 against 43.5, bias -6.0 against +8.3. Diagnostic: the plants' remaining error is primary visibility. +7.3 ms. |
| sx_4m_skipself | shadows | 4m | 1920x1080 | 7.71 | - | debug5 52.88 (0.537) | The pixel's own plant left out of its shadow ray (`self=1`), as the comment in `main.rgen` says the desktop does: plants 89.8 / **+70.8**, ground unchanged. The desktop does not skip it: impostor hits set the full shadow mask (`impostor.rchit`, `shadowMask = 0xFF`), and the trees are primitives of one instance (`gl_InstanceCustomIndexEXT + gl_PrimitiveID`), which an instance mask cannot leave out one by one. The comment is stale; a crown shades its own inside by the march, as here. |
| sx_4m_grid8_terr | shadows | 4m | 1920x1080 | 12.55 | 71 | 17.85 (0.670); debug5 31.01 | **Terrain's own shadow**: the ray stepped against the height field (2 m, then 3% of the distance, to the highest ground). Ridge ground +6.2 → +4.9, but aerial ground 8x8 0.46 → 3.67 and high 2.60 → 3.95 (false hits on the interpolated heights near the start), +4.6 ms, the lit picture unchanged (17.85 against 17.84). Loser as built; an exact test against the mesh's triangles or a max-height pyramid would be the next try. |
| sx_4m_grid8_gpu | shadows | 4m | 1920x1080 | 14.77 | 59 | debug5 30.87 (0.681) | **The whole-scene grid rebuilt on the GPU every frame** (count, allot, fill with atomics; pyramid): 6.8 ms of compute, pixel-identical (references in another order). Only worth it for a forest that changes. |
| sx_16m_grid8_gpu | shadows | 16m | 1920x1080 | 65.77 / 59.58 | 15 / 17 | 18.28 (0.633) | 16m: 45.7 ms a rebuild. Build once. |
| sx_4m_grid8_gpu_win | shadows | 4m | 1920x1080 | 5.43 | 133 | debug5 52.36 (0.549) | A 3 km window of the grid around the camera, rebuilt on the GPU every frame: 0.27 ms, 1.3 M references, but no shadows beyond the window (plants +51.8 there). The shape a streamed forest would have; with the handover below, a 4-5 km window is enough. |
| sx_4m_dist250 .. dist2000 | shadows | 4m | 1920x1080 | 4.38 / 4.41 / 4.45 / 5.22 | 161 / 164 / 164 / 143 | debug5 71.7 / 65.7 / 57.6 / 46.5 | Traced shadows only within 250 / 500 / 1000 / 2000 m of the camera, the harness's stand-in beyond (sun 1 - 0.8 x canopy cover on the ground, plants fully lit). Shadow pass at the worst station 1.75 / 1.80 / 1.90 / 1.97 ms against 4.40 for the whole forest. The stand-in is no far-field model; the picture beyond is the canopy session's. See the handover section. |
| sx_16m_dist500 / dist1000 / dist2000 | shadows | 16m | 1920x1080 | 11.20 / 10.77 / 13.66 | 77 / 80 / 66 | 25.43 / 23.41 / -; debug5 70.3 / 62.2 / 51.1 | 16m: shadow pass 2.05 / 2.05 ms within 500 / 1000 m. The 2000 m run reads 3.1-4.3 ms at stations where the full trace reads 1.9-3.4: not believable, probably another session's GPU work during the run; not re-run. |
| sx_4m_env / 1m / 16m | shadows | 4m / 1m / 16m | 1920x1080 | 3.15 / 1.53 / 9.85 | 196 / 286 / 87 | 33.40 (1m), 36.15 (16m); debug5 87.5 / 77.3 / 100.3 | No traced shadow: the harness's stand-in through these passes (G-buffer + lighting pass). Reproduces the baseline's picture difference (33.4 / 36.2), so the passes themselves change nothing else. |
| sx_4m_grid8_1frame | shadows | 4m | 1920x1080 | 7.73 | 105 | debug5 41.87 (0.607) | **One frame**, no averaging, 16 thresholds per march: ground 12.58 per pixel but 3.23 at 8x8 (converged 8.14 / 3.10); plants 61.3 / 14.5 (converged 43.5 / 12.3). |
| sx_4m_grid8_1frame_ns1 | shadows | 4m | 1920x1080 | 6.40 | 118 | debug5 47.52 (0.569) | One frame, one threshold (the desktop's single sample): ground 17.54 / 3.51, plants 69.1 / 15.1. |
| sx_1m_grid8_1frame / 16m | shadows | 1m / 16m | 1920x1080 | 4.81 / 4.59; 15.12 / 13.50 | 154 / 196; 59 / 74 | 19.75 (0.619); 21.14 (0.578) | One frame, lit picture: 2-3 levels worse than converged. The path's frames are all single frames. |


## How it works

1. **G-buffer.** The baseline's draw, unchanged in what it shows (one camera-facing impostor
   quad per plant, three frames blended, two parallax steps, coverage over a half), writes the
   texel (albedo, normal, visibility) and the plant's index instead of lighting it.
2. **One full-screen pass** reads depth and G-buffer, sends the desktop's shadow ray from every
   plant and ground pixel to the sun, and lights the pixel: `shade_plant` for plants; for the
   ground, `env.wgsl`'s own lighting with the traced shadow in place of its stand-in (the
   terrain's vertex normals and water rebuilt from the pack on the mesh's own triangles).
3. **The shadow ray** is `main.rgen traceShadow` and `impostor.rint` ported line by line:
   - the origin: ground `p + n (min(0.003, t 2e-3) + t 1.5e-4 + 1.5e-5)`, impostor
     `p + L (0.05 + t 2e-4)`;
   - a plant counts if the ray crosses its box; it picks one of the three atlas frames around
     the sun's direction by the sharpened barycentric weight (`pickFrame`), one level finer
     than the footprint, and runs the layered march (`marchFrame` with `frontOnly` and
     `layered`: a coverage decision at every surface crossing and every 0.12 R of depth inside
     the crown, the threshold moved by the golden ratio each layer);
   - small plants dissolve over the last fifth of their draw distance, as on the desktop.
4. **Where the plant pixel's ray starts.** The baseline's quad only estimates where the texel
   is (two parallax steps); a shadow ray that starts a hand's width off is in or out of the
   crown's own shade. The pass runs the desktop's camera march of the pixel's own plant (the
   frame facing the camera, the 0.12 R shell, one crossing decision) and starts the shadow ray
   there (`pos=1`; `pos=2` draws the frame and threshold at random as the desktop does, used
   while frames are averaged).
5. **Sixteen thresholds at once.** The march's path does not depend on the coverage threshold,
   only where it stops. So one march carries 16 thresholds spread evenly from one random offset
   (`ns=16`; `ns=1` is the desktop's single sample) and returns the share that get through.
   The expectation is the desktop's; the variance per frame is lower.
6. **Averaging while the camera stands still** (`acc=1`, the default): the shadow term is kept
   in a history target and averaged over the frames the camera has not moved, each frame's ray
   from a new point in the pixel and with new random draws, as the desktop's frames are. Reset
   on any camera move (the path's frames are single frames).

### Options (address parameters after `technique=shadows`)

`sv=grid|bvh|csm|env|none` (structure; default grid), `cell=8`, `hmax=2` (0 none, 1 per cell,
2 pyramid), `hbyte=1`, `start=0` (level the walk starts at; -1 the top), `ns=16`, `f3=0`,
`proj=0|1|2`, `acc=1`, `pos=1|2|0`, `miss=0|1|2|3`, `terr=0`, `dist=<m>`, `leaf=4` (BVH),
`build=cpu|gpu`, `window=<m>` (GPU build), `cascades=4`, `csmsize=4096`, `csmfar=4000`,
`csmbias=0.3`, `count=1` (counters; costs about 3.5 ms of atomics, never on in a timed row).

### The structure: a 2.5D grid with a pyramid of tree tops

Square cells on the ground (8 m by default), each listing the plants whose boxes overlap it
(about 4.3 references per plant at 8 m). A ray walks the cells under it with a DDA. A
reference counts only in the cell where the ray enters its box, so a plant listed in several
cells is marched once. On top: the highest tree top per cell, and a pyramid of maxima (each
level 4 x 4 of the one below). A shadow ray only climbs, so a block whose top is under the ray
where it enters is skipped whole, and the walk climbs to the coarsest level that allows it.
The ray ends where it passes the forest's highest top. Each reference also carries one byte,
how far its plant's top is under its cell's, so a plant wholly under the ray is passed over
without being read. None of these skips changes a pixel: grid with and without them, BVH and
the grid built on the GPU give **identical pictures** (compare.py difference 0.00, checked).

## Building the structure, and the buffer limits

| scene | grid (8 m) | references | per plant | built in WASM | built on the GPU | BVH (4 a leaf) |
|---|---|---|---|---|---|---|
| 1m | 915^2 cells, 26.7 MB | 4.9 M | 4.3 | 0.18-0.26 s | - | 30 MB, 0.18 s |
| 4m | 1865^2, 103 MB | 18.6 M | 4.5 | 0.72-1.0 s | 6.8 ms (+42 MB scratch) | 108 MB, 0.7 s |
| 16m | 3727^2, 412 MB | 74.3 M | 4.6 | 3.6-4.2 s | 45.7 ms (+167 MB scratch) | 414 MB, 2.6 s |

- **Built once for the whole scene.** The forest does not move, so nothing is rebuilt when the
  camera moves. The CPU build is a two-pass counting sort, the GPU build the same with atomics
  (both give the same pictures, checked).
- **Buffer limits.** The largest single binding at 16m is the reference list, 297 MB (74.3 M x 4
  bytes); the instance buffer, which the baseline already needs, is 386 MB. Both are over
  WebGPU's default `maxStorageBufferBindingSize` (128 MiB) and under the 1 GiB that about 92% of
  devices report (the papers session's figures) and this machine's 2 GiB. At 4m the list is
  75 MB, under the default. A reference is a 24-bit plant index and an 8-bit height byte:
  16,103,734 plants is 96% of 2^24, so a larger scene needs 32-bit indices (or a split list).
- To fit the default limits at 16m: split the list in two bindings by region, or keep a
  window of the grid around the camera (`window=`; a 4-5 km window would hold about 2.5 M
  references) and rebuild it on the GPU as the camera moves (0.27 ms for 3 km).

## How far the traced shadows are affordable: the handover

The trace's cost is set by the pixels and how far their rays have to walk, hardly by the tree
count: the shadow pass costs 3.2 / 4.4 / 5.3 ms at the worst station for 1 / 4 / 16 million
trees, while the baseline's own draw grows 0.9 → 2.7 → 9.1 ms. Measured by limiting the trace
to a distance from the camera (4m):

| traced within | shadow pass, worst station | the stations that pay for the rest |
|---|---|---|
| 250 m | 1.75 ms (canopy) | |
| 500 m | 1.80 ms | ridge 0.8 |
| 1000 m | 1.90 ms | ridge 1.4, aerial 0.6, far 0.7 |
| 2000 m | 1.97 ms | aerial 1.9, ridge 1.7, far 1.5 |
| the whole forest | 4.40 ms (high) | high 4.4, aerial 3.2, far 2.6, ridge 2.5 |

At 16m the same: 2.05 ms within 1 km, 5.35 ms to the forest's edge.

A pixel here covers 1.07 mrad: 1 m at 1 km, 2 m at 2 km, 5 m at 5 km. The dapple of leaf gaps in
a shadow (decimetres) is under a pixel beyond about 300 m; a single crown's shadow (5-15 m)
stays several pixels wide to 2-3 km and goes under two pixels around 5 km.

**Recommendation: trace to 2 km, cross-fade to the statistical far-field model over 2 to 3 km.**
Within 2 km the trace costs at most 2 ms on any station at 4m and 16m, and every tree's shadow
is still several pixels wide, which a statistical model would not reproduce. Beyond 3 km the
trace is mostly what costs the far stations their 2.5 to 3.4 ms, for shadows a canopy model can
stand in for. If the far-field model proves good from 1 km (its session should check against
this technique's traced result, which runs to the forest's edge), hand over at 1 km and save
about 0.1 ms more on these stations; the saving is small because the near pixels are the costly
ones. The harness's stand-in is not a far-field model: with it, the debug5 difference grows
from 30.9 (traced everywhere) to 46.5 (traced to 2 km).

## Noise and stability

The desktop takes one stochastic sample per pixel per frame (one frame of the three around the
sun, one coverage threshold per layer, per tree) and DLSS Ray Reconstruction converges it over
frames; its reference pictures are 64 frames. Measured here (4m, debug view 5, ground / plants,
per pixel and at 8x8):

| | ground | plants | whole view |
|---|---|---|---|
| one frame, 1 threshold (the desktop's sample) | 17.5 / 3.5 | 69.1 / 15.1 | 47.5 |
| one frame, 16 thresholds per march (`acc=0`) | 12.6 / 3.2 | 61.3 / 14.5 | 41.9 |
| averaged over the station's 150 still frames (default) | 8.1 / 3.1 | 43.5 / 12.3 | 30.9 |
| the desktop, 16 frames against its own 64 (1m) | 2.4 / 0.4 | 12.4 / 3.5 | 8.2 |

- In one frame the shadow is a pattern of single-pixel light and dark: every tree's ray is lit
  or blocked, and 16 thresholds only soften that on partly covered texels. At 8x8 the single
  frame is already within 0.1-0.4 levels of converged: the noise is all at pixel scale, the
  structure is right from the first frame.
- Averaging converges to the same picture whatever the per-frame sampling: 1 or 16 thresholds,
  one frame picked or all three blended give 30.87 / 30.94 / 30.85. So the converged picture is
  the desktop's march's expectation, and the sampling choices only trade per-frame noise for
  time. 16 thresholds cost 1.3 ms and take a third off the single-frame error; kept, because the
  path's frames are single frames.
- The averaging is a plain running mean while the camera is still, reset on any move, with no
  reprojection: a moving camera shows single frames (the path's numbers). A temporal filter with
  reprojection (what the desktop's DLSS does) is not built; it is the obvious next step for
  motion, and it belongs with the anti-aliasing, which the harness has none of.
- Even converged, the run's ground is 8.1 per pixel against the desktop's own 2.4 from 16 to 64
  frames: the remainder is sampling (the desktop's 1281 x 720 render, upscaled, against one
  sample per 1920 x 1080 pixel) and the differences listed below. At 8x8 it is 0.5-1.8 levels
  on the stations without near meshes or terrain shadow, against the desktop's own 0.1-0.5.

## What does not match, or was not verified

- **Plants are 7-9 levels too light** in the shadow term, from the baseline's primary
  visibility (shown by `miss3` above), not from the shadow ray. Fixing it means primary rays
  that march like the desktop's: the depth-march session.
- **Near meshes**: within 50 m the desktop's shadows come from real geometry (grass blades,
  trunks, crowns); here from impostors. The `floor` station is 34-38 levels off in the lit
  picture. Checked against the desktop with meshes off: the shadow itself is then within 1.3
  levels of bias there.
- **Terrain shadows** are missing (the distant mountains' ravines at `ridge`, up to 6 levels on
  the ground). Tracing them as built costs 4.6 ms and adds false hits; not the default.
- **The 16m ground** is 5 levels too dark on average, nearly all of it the floor station
  (-45, the near-mesh band around a different stand of trees). The other 16m stations are within
  0.4-3.6 levels at 8x8.
- **Matching within the noise**: on the ground, at 8x8, the shadow is within 0.5-1.8 levels of
  the desktop on four of six stations, 2-3 times the desktop's own 16-against-64-frame
  difference. Per pixel it is 3 times the desktop's own noise even converged, attributed to
  sampling (above) but not proven.
- **Grass and heather** cast shadows as impostors lying on the slope, and the desktop's grass
  near the camera is meshes. Not checked separately.
- **The desktop's dissolve between mesh and impostor** (a 12 m band at 50 m) is not reproduced:
  impostors everywhere.
- **The desktop's still-camera mean drifts darker with the frame count** (the march session's
  finding: 0.9 levels at 64 frames, against a converged mean). Part of the small positive ground
  bias here (+0.4 to +0.8) may be that, not the shadow. Not separated.
- **Meshes cast and receive no traced shadow**: the near session draws meshes within 50 m
  without shadows and asks for them. This pass takes any pixel with a world position, a normal
  and (for plants) an id, so mesh pixels can be lit by it as receivers if their G-buffer is
  written; meshes as *occluders* (the desktop's near shadows) need triangles in the structure
  or a mesh shadow map, which is not built.
- **Cloud shadows**: off in the references and here.
- **Motion**: the path is measured for time only; there is no desktop reference for moving
  frames, and no temporal filter here.
- **One browser** (Edge 158, D3D12) on one machine. GPU times were taken with five other
  sessions sharing the card through the lock; one run (16m `dist2000`) is suspect and not
  re-run.
- The CPU build times are from the page's `performance.now()` inside the WASM call; the page's
  load of the 1.4 GB pack is not included.
- Shadows of plants outside the grid (beyond the grown forest) do not exist: there are none in
  the scenes.

## Files

- `harness/src/techniques/ts_shadows.rs`: the technique, its options (`?technique=shadows&sv=...`).
- `harness/src/techniques/shadows/gbuffer.wgsl`: the baseline's draw into a G-buffer.
- `harness/src/techniques/shadows/resolve.wgsl`: the shadow ray (grid, BVH, shadow maps), the
  desktop's march, the lighting of plants and ground.
- `harness/src/techniques/shadows/build.rs`, `build.wgsl`: the grid (CPU and GPU) and the BVH.
- `harness/src/techniques/shadows/csm.rs`, `csm.wgsl`: the cascaded shadow maps.
- `tools/shadow_reference.py`: desktop reference pictures with a debug view and a mesh distance.
- `tools/shadow_compare.py`: the shadow term by class (ground, plants, 8x8).
- `tools/shadow_matrix.py`, `shadow_table.py`, `shadow_runs.py`: the experiments and their summary.
- `reference/temperate8/<scene>/debug5`, `debug1`; `1m/debug5_imp`, `debug1_imp` (meshes off),
  `1m/debug5_f16` (16 frames): the desktop's pictures used here.
- `shadow-runs/<run>/`: each run's `results.json` (per-frame arrays dropped), `compare.json`,
  `shadow_compare.json`.

No shared file of the harness was changed.

