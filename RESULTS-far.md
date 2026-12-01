# The far field: results

Technique `far` (`harness/src/techniques/tf_far*.rs|wgsl`). Session webgpu-far, 2 December 2026.
1920 x 1080, RTX 5080, Edge 158, under the GPU lock; pack `temperate8` from the webgpu-base
worktree. Every row's run is in `far-results/<name>.json` (summary, the median of every timed
pass per station, the technique's counters, the picture differences per station); `results/`
holds the captures and is not in git. Run any row again with
`python tools/far_run.py <name> --scene <s> --far "<settings>"`.

## What the technique is

- **Which trees.** A tree is the far field's while its crown frame is narrower than the handover
  size `hand` (default 2 px), each tree switching at its own size within +-25% of it (`xf`), so
  there is no line on the ground. Hazel dissolves at 650 m, before any hazel is that small, so
  it is never in the far-field records: 2.52 M of the 4.0 M trees at 4m, 10.2 M of the 15.9 M
  at 16m. Everything else is drawn by a **stand-in** for the nearer band (a quad per plant
  running the far field's own sample test, the baseline's quads for the plants that lie on a
  slope). The stand-in is only here so that a capture is a whole picture; another session builds
  the real march.
- **Records.** Sorted into 256 m tiles, each tile in a thinning order. 8 bytes: x and z in
  2048 steps of the tile (12.5 cm), height in 1024 steps of the tile's own height range (under
  0.6 m on this terrain), then variant (6 bits), tint seed (13, exact), scale (6 bits over the
  scene's range 0.85..1.15: 5 mm steps), yaw (7 bits). A tile record (32 bytes) per tile.
- **Per frame.** (1) Tile cull, one thread per tile: frustum, "is any tree of the tile small
  enough to be far field", optionally the prefix the thinning needs and the terrain's depth
  pyramid; survivors are appended with `atomicAdd` as items of 64 records, and the
  rasteriser's indirect dispatch is sized with `atomicMax`. (2) **depth pass**: one workgroup
  per item, a thread per record; it unpacks the tree, works out the view rectangle of its
  crown frame on screen, and for every pixel whose sample point lies in it looks up one of the
  three views round the view direction (by chance with the desktop's sharpened weights), reads
  depth and coverage at the desktop's level for that size, decides coverage by chance as
  `impostor.rint` does, and keeps the nearest with `atomicMax` on the float's bits, in a buffer
  that starts as a copy of the frame's depth (terrain and nearer trees hide points for free).
  (3) **tree pass**: the same code again writes the record's id where its depth won.
  (4) **resolve**: a full-screen pass lights each pixel's tree once (visibility buffer) with
  `shade_plant`, writing colour and depth into the frame's targets.
- **Estimator.** A tree under a pixel holds the pixel's sample point with probability equal to
  its area, and the sample is stopped with probability equal to the texel's coverage, as the
  desktop's ray is. So a still camera with the sample point jittered over the pixel
  (`jit:1`) converges, frame by frame, to the area- and coverage-weighted mix of crowns and
  ground that the desktop's accumulated picture is. **The far field matches only in the
  converged average.** The harness presents single frames; `acc:N` averages N frames while the
  camera stands still (a stand-in for the desktop's temporal accumulation, not a proposal for
  how to do it in the browser), and the converged rows below use `acc:64`, the same count as
  the references.

## Experiments

Columns as `README.md` asks. GPU ms and fps are the whole frame (sky, terrain, stand-in, far
field, present): worst station. **Far ms** is the sum of the far field's own passes at the
worst station for them (`high`); it is the number that belongs to this technique. Picture
difference is `compare.py` against the desktop reference (mean of the six stations); **vs run**
is against the named run, for changes that should not alter the picture.

### 1. The rasteriser: 1, 4 and 16 million points

Every tree as a bare point (`all:1`, `rec:16`, no culling, no thinning, no stand-in): the
rasterisers' own cost per pass. Two stations (`high`, `far`), 100 frames; median per pass at
`high`. One run per scene draws the five in turn, a frame each (`r_sweep_*`); single runs per
rasteriser on the 4m scene give the pictures (`r_*_4m`).

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| r_sweep_1m | far (`rast:c2v+c2c+c1p+hwp+hwq`) | 1m | 1920x1080 | c2v 0.028 + 0.025 + 0.039; c2c 0.028 + 0.032 + 0.019; c1p 0.031 + 0.037; hwp 0.071; hwq 0.465 | 286 / - | - (timing run) | per pass: depth + tree + resolve |
| r_sweep_4m | same | 4m | 1920x1080 | c2v 0.107 + 0.118 + 0.061; c2c 0.108 + 0.134 + 0.025; c1p 0.110 + 0.055; hwp 0.215; hwq 2.042 | 256 / - | - | |
| r_sweep_16m | same | 16m | 1920x1080 | c2v 0.373 + 0.401 + 0.077; c2c 0.373 + 0.444 + 0.029; c1p 0.385 + 0.071; **hwp 0.610**; **hwq 7.609** | 250 / - | - | 15.9 M points; 255 MB of 16 byte records (default WebGPU limits would refuse this buffer) |
| r_c2v_4m | far (`rast:c2v`) | 4m | 1920x1080 | 0.96 / - | 256 / - | 23.88 | two-pass 32-bit atomics, depth then tree, visibility-buffer resolve. The reference for the four below. |
| r_c2c_4m | far (`rast:c2c`) | 4m | 1920x1080 | 0.62 / - | 222 / - | 23.88; vs r_c2v_4m **0.020** | depth, then the lit colour written by the second pass (rgb9e5 in the id word); no resolve lighting. Same picture; the colour pass lights every sample that ties the depth, not one per pixel, so it costs more than the resolve saves. |
| r_c1p_4m | far (`rast:c1p`) | 4m | 1920x1080 | 0.52 / - | 270 / - | 23.92; vs r_c2v_4m **1.03** | one pass: 8 bits of log depth (3% steps) + 24 bits of index in one `atomicMax`. Fastest compute form but **not the same picture**: ties within 3% of depth are won by the larger index. 24 bits of index also stop at 16.7 M records. Loser. |
| r_hwp_4m | far (`rast:hwp`, control) | 4m | 1920x1080 | 0.71 / - | 256 / - | 23.88; vs r_c2v_4m **0.000** | hardware `point-list`, one vertex per record, the same sample test in the fragment shader. Identical picture. |
| r_hwq_4m | far (`rast:hwq`, control) | 4m | 1920x1080 | 2.47 / - | 244 / - | 23.88; vs r_c2v_4m **0.000** | hardware one-pixel quads (instanced triangle strips). Identical picture, 9 to 12 times the compute passes' cost. |

**Finding.** At 16 M bare points the two-pass compute rasteriser costs 0.77 ms plus a 0.08 ms
resolve; hardware points cost 0.61 ms for the *bare-point* case, so for one pixel per tree the
hardware point list is as good as compute on this card (the survey's "an order of magnitude"
is for the native 64-bit form and much larger counts). Compute wins once a tree covers more than
one pixel (a point list cannot) and quads are 10 times slower. Hardware points were kept as the
control, not the technique, because the far field has to write up to `(2 x hand)^2` samples per
tree, which a point cannot.

### 2. What a sub-pixel tree contributes, and the handover

Converged pictures (`jit:1,acc:64`), all six stations, 34 measured frames (the last 64 averaged),
the default far field (`c2v`, 8 byte records, GPU tile culling, no thinning). Masks: runs with
`mask:1` (white where the far field drew the pixel), used by `tools/far_compare.py`.

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| base_4m | baseline | 4m | 1920x1080 | 3.41 / - | 192 / - | 31.12 | control: the baseline, same frames |
| e_ref_4m | far (`jit:1,acc:64`) | 4m | 1920x1080 | 3.54 / - (far 0.54) | 182 / - | 31.15 | converged far field. The whole picture's difference is the same as the baseline's: it is dominated by what neither draws (shadows, the ground, near meshes). |
| e_ref_4m_d3 | same, `--debug 3` (albedo) | 4m | 1920x1080 | 3.37 / - | 167 / - | **7.19** (baseline 8.66) | albedo view: no lighting, so this isolates coverage and texel choice. Against the desktop's albedo view (`reference/temperate8/4m/debug3`, captured in this session). |
| base_16m | baseline | 16m | 1920x1080 | 9.61 / - | 85 / - | 36.17 | control |
| e_ref_16m | far (`jit:1,acc:64`) | 16m | 1920x1080 | 9.40 / - (far 0.96) | 85 / - | 36.16 | converged; 8.5 of the 9.4 ms is the stand-in for the nearer band |
| e_ref_16m_d3 | same, `--debug 3` | 16m | 1920x1080 | 9.17 / - | 85 / - | **6.84** (baseline 8.53) | albedo view |
| e_mean_4m / e_mean_16m | far (`col:mean`) | 4m / 16m | 1920x1080 | 3.58 / 9.26 | 169 / 86 | 31.06 / 36.07; vs e_ref **0.31 / 0.39** | colour from the view's mean texel (coverage-weighted mean of albedo, normal, visibility at the coarsest level), lit once: lighting a mean normal is not the mean of lit texels |
| e_table_4m / e_table_16m | far (`col:table`) | 4m / 16m | 1920x1080 | 3.57 / 9.44 | 175 / 87 | 31.19 / 36.22; vs e_ref **0.15 / 0.20** | colour from a per-variant table over (view, sun direction round the tree in 32 bins) of the view's mean *lit* colour, split as A + tint x B so each tree keeps its tint. Baked on the GPU at start from the coarsest level, 0.6 MB. Closer than `mean`, no faster here: the far field's cost is not its texture reads. |
| e_prob_4m / e_prob_16m | far (`est:prob`) | 4m / 16m | 1920x1080 | 3.40 / 8.82 (far 0.17 / 0.30) | 182 / 89 | 31.25 / 36.45; vs e_ref **0.91 / 1.28** | the survey's proposal: one point at the tree's centre, written with probability area x the view's mean coverage. Three times cheaper, but not the same converged picture: a tree is one pixel or nothing, so edges of stands and crowns straddling pixels are wrong (5.4 levels at `high`). Loser as a default. |
| e_near_4m / e_near_16m | far (`view:nearest`) | 4m / 16m | 1920x1080 | 3.43 / 9.09 | 179 / 87 | vs e_ref **0.88 / 0.86** | always the nearest of the three views instead of the desktop's choice by chance: a different converged picture (most of it in the stand-in's larger trees) |
| h1_4m / h1_16m | far (`hand:1`) | 4m / 16m | 1920x1080 | 3.45 / 8.99 (far 0.17 / 0.53) | 185 / 90 | vs e_ref **0.14 / 0.18** | hand over at 1 px of crown width |
| h4_4m / h4_16m | far (`hand:4`) | 4m / 16m | 1920x1080 | 3.80 / 9.45 (far 0.72 / 1.20) | 167 / 85 | vs e_ref **0.27 / 0.27** | hand over at 4 px |
| h2x0_4m / h2x0_16m | far (`xf:0`) | 4m / 16m | 1920x1080 | 3.54 / 9.20 | 179 / 86 | vs e_ref **0.06 / 0.07** | every tree switches at exactly 2 px (no band) |

**The handover.** The far field and the stand-in run the same per-sample test, so moving the
handover from 1 to 4 px changes the converged picture by 0.14 to 0.27 levels (mostly at `high`,
under 1 level): **no seam at the handover in the converged picture**. Those 0.1 to 0.3 levels
are the far field's lower texture level and its rectangle (the view's frame, not the box the
desktop marches). I recommend **handing over at 2 px of crown frame width** with the +-25% band.
The far field's cost grows with the handover size (0.17 / 0.54 / 0.72 ms at 1 / 2 / 4 px at 4m;
0.53 / 0.96 / 1.20 at 16m) and the march's shrinks; the march session should take trees from
`2 px x (1 + 0.25 (2 h - 1))`, `h = pcg(seed * 7919 + 11)` as in `tf_far_core.wgsl
in_far_field`, judged with the scale the 8 byte record holds (`far_scale`), so both sides decide
each tree alike. A real march will differ from this stand-in, so the seam has to be measured
again against it.

**Far distance against the desktop, at every station.** `tools/far_compare.py`, over the pixels
the far field drew (`m_4m`, `m_16m`; share of the picture: `floor` 0%, `canopy` 0%, `ridge` 1.5 /
2.9%, `aerial` 4.6 / 9.2%, `high` 17.8 / 27.6%, `far` 1.1 / 3.5% at 4m / 16m). "diff far" is the
mean absolute difference over those pixels, "contrast" the standard deviation of luminance in
4 x 4 blocks (desktop in brackets).

| station | 16m albedo: far / baseline | 16m albedo contrast: far / baseline (desktop) | 16m lit: far / baseline | 4m albedo: far / baseline | 4m lit: far / baseline |
|---|---|---|---|---|---|
| floor | - (no far field) | | | - | |
| canopy | - (no far field) | | | - | |
| ridge | 3.06 / 9.03 | 4.36 / 10.33 (3.78) | 28.8 / 30.7 | 3.10 / 8.54 | 33.3 / 34.9 |
| aerial | 2.90 / 8.95 | 3.96 / 10.22 (3.62) | 6.4 / 9.0 | 3.03 / 8.46 | 8.5 / 10.6 |
| high | 3.61 / 8.90 | 3.94 / 10.02 (3.50) | 18.6 / 21.3 | 3.90 / 8.50 | 22.0 / 24.1 |
| far | 3.67 / 9.03 | 4.58 / 10.08 (4.22) | 19.3 / 21.3 | 3.82 / 8.40 | 32.9 / 33.2 |

In the albedo view (coverage, texel choice, tint: everything this technique decides) the
converged far field is 3 to 4 levels from the desktop where the baseline is 8.5 to 9, and its
local contrast is the desktop's (3.9 against 3.5) where the baseline's is three times too high
(the baseline's single frame of half-threshold coverage). The 16 x 16 block means agree within
1.5 to 2.4 levels. **Lit, the far field is 15 to 45 levels too bright** (`high` at 16m: 181 197
204 against 153 182 203 over the far-field blocks) for the reason the README gives for the
baseline: no shadows. Shadows are another session's; `shade_plant`'s `sun_vis` is 1 here. The
table bake can carry a statistical self-shadow term (`ss:1`, the view facing the sun as a shadow
map) but it was not measured and is off.

### 3. Thinning without popping

Prefix thinning: a tile's records are in an order whose every prefix is evenly spread, and a
tile drawn at distance d needs only its first `u(d) (1 + t)` records, `u = 4^-thinLevels(d)` (the
desktop's curve, `rt.glsl thinLevels`), the last `2 t u` of them shrinking linearly to nothing
(`fade:shrink`, t = 0.3) so the kept weight is exactly u and nothing pops. `thin:desk` copies
the desktop instead: whole-level 1/4^k subsets and a per-(pixel, frame) dissolve for the rest.

**Evenness of the orders** (`tools/far_order.py`, CPU only; 30 full tiles of about 1,200 far
trees; spacing = mean nearest-neighbour distance over a perfect lattice's, 1 is perfect, random
0.46; clumping = count variance in boxes of 4 over random's, 0 is perfectly even):

| order | first 1/4: spacing, clumping | first 1/16 | first 1/64 |
|---|---|---|---|
| scene (the growth order) | 0.48, 3.71 | 0.33, 3.12 | 0.14, 1.97 |
| hash (= the desktop's random subset) | 0.52, 1.56 | 0.49, 1.38 | 0.51, 1.06 |
| bayer (ordered dither of 4 m cells) | 0.55, 1.44 | 0.57, 1.16 | 0.60, 0.86 |
| **elim** (weighted sample elimination, Yuksel 2015, halving) | **0.78, 0.50** | **0.84, 0.31** | **0.97, 0.16** |
| a fresh jittered grid thinned by chance (the desktop's coarser tile) | 0.61, 0.54 | 0.64, 0.50 | 0.66, 0.45 |
| (the whole tile, no thinning) | 0.67, 1.15 | | |

(4m; 16m within 0.03.) Sample elimination is the only order whose prefixes are more even than
the forest itself; the desktop's subsets are clumped like random points.

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| t_desk_4m / t_desk_16m | far (`thin:desk,order:hash`) | 4m / 16m | 1920x1080 | 3.50 / 9.05 (far 0.28 / 0.33) | 182 / 88 | 30.92 / 36.05; vs e_ref **0.85 / 1.66** | the desktop's thinning. Converged picture changes where trees are dropped (`high`: 4.1 / 7.3 levels): the dropped canopy is the terrain's to paint, which the harness's stand-in ground does only beyond the grown forest |
| t_hash_4m / t_hash_16m | far (`thin:prefix,order:hash`) | 4m / 16m | 1920x1080 | 3.46 / 8.81 (far 0.22 / 0.21) | 182 / 87 | vs e_ref 0.88 / 1.71 | prefix of a random order |
| t_bayer_4m / t_bayer_16m | far (`thin:prefix,order:bayer`) | 4m / 16m | 1920x1080 | 3.47 / 8.98 | 169 / 89 | vs e_ref 0.86 / 1.68 | |
| t_elim_4m / t_elim_16m | far (`thin:prefix,order:elim`) | 4m / 16m | 1920x1080 | 3.30 / 8.79 (far 0.21 / 0.25) | 179 / 90 | vs e_ref **0.84 / 1.66**; vs t_desk **0.37 / 0.58** | prefix of the sample-elimination order: the same distance to the unthinned picture as the desktop's thinning; against it directly 0.37 / 0.58 levels, which is of the order of what 64 frames leave of the noise (section 5, e_gr against e_ref) plus a different set of trees standing. Far passes 4 times cheaper than unthinned at 16m (0.19 against 0.86 ms for depth + tree at `high`), and the item count is a sum of prefixes (9,900 items against 60,000 at `high`, 16m) |
| t_pop_4m / t_pop_16m | far (`fade:pop`) | 4m / 16m | 1920x1080 | 3.18 / 8.79 | 189 / 90 | vs e_ref 0.85 / 1.67 | no fade band: the same converged mean; popping is a matter of motion (see stability) |
| t_size_4m / t_size_16m | far (`sched:size,tbase:1`) | 4m / 16m | 1920x1080 | 3.38 / 9.21 | 179 / 87 | vs e_ref 0.15 / 0.23 | thin by size, not by distance: only trees under 1 px are thinned, kept in proportion to area. Close to unthinned, and saves nothing (the tile's prefix is sized for its largest tree) |
| t_cook_4m / t_cook_16m | far (`sched:size,tbase:1,comp:1`) | 4m / 16m | 1920x1080 | 3.46 / 9.25 | 185 / 89 | vs e_ref **0.15 / 0.23** | stochastic simplification (Cook et al. 2007) under a pixel: kept trees grow by 1/u in area. Preserves the converged picture (0.15 / 0.23, the same as without compensation at this schedule) and saves nothing either |
| t_cookc_4m / t_cookc_16m | far (`... col:table,contrast:1`) | 4m / 16m | 1920x1080 | 3.40 / 9.25 | 169 / 86 | vs e_table **0.12 / 0.20** | plus Cook's contrast term: each tree's tint pulled to the mean by sqrt(u) |
| t_cookd_4m / t_cookd_16m | far (`thin:prefix,order:elim,comp:1`) | 4m / 16m | 1920x1080 | 3.43 / 9.95 (far depth + tree 0.61 / 1.31) | 172 / 85 | vs e_ref **0.77 / 1.15** | Cook on the desktop's distance curve: kept trees grow by 1/u in area so the dropped ones' coverage is kept. Closer to the unthinned picture than uncompensated thinning (0.84 / 1.66) but **not equal** (`high` 3.5 / 4.8 levels: a crown grown 4 to 16 times covers whole pixels, the stand's edges and gaps change), and **dearer than not thinning at all** (0.61 against 0.43 ms at 4m, 1.31 against 0.84 at 16m): fewer trees, but each writes 1/u as many samples. Loser. |
| t_cookdc_4m / t_cookdc_16m | far (`... col:table,contrast:1`) | 4m / 16m | 1920x1080 | 3.52 / 9.53 | 169 / 84 | vs e_table **0.75 / 1.10** | the same with the contrast term: no better |

### 4. Culling, submission and the record

Single frames (`jit:0`), all stations, 60 frames. Pictures against `c_gpu_*`, the default.

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| c_gpu_4m / c_gpu_16m | far (default) | 4m / 16m | 1920x1080 | 3.43 / 9.97 (far 0.49 / 0.91) | 182 / 80 | 31.51 / 36.41 | tile frustum + far-field distance culling on the GPU, atomic append, indirect dispatch. Tile cull 0.005 ms for 10,728 tiles. Items drawn at `high`: 20,453 of 40,767 (4m), 59,954 of 165,053 (16m) |
| c_none_4m / c_none_16m | far (`cull:none`) | 4m / 16m | 1920x1080 | 3.51 / 10.26 (far 0.50 / 1.37) | 182 / 81 | vs c_gpu **0.000** | every item: at 16m depth + tree 0.55 + 0.74 against 0.41 + 0.43 |
| c_cpu_4m / c_cpu_16m | far (`cull:cpu`) | 4m / 16m | 1920x1080 | 3.43 / 9.46 | 196 / 84 | vs c_gpu **0.000** | the same test on the CPU, items uploaded each frame: CPU 0.3 to 0.4 ms against 0.2 |
| c_hiz_4m / c_hiz_16m | far (`cull:hiz`) | 4m / 16m | 1920x1080 | 3.53 / 9.47 | 172 / 85 | vs c_gpu **0.000** | plus a depth pyramid of the terrain (0.022 ms) tested per tile: hides no work at these stations (no far tile is wholly behind terrain in view; the atomic depth test already rejects hidden samples). Not worth it here. |
| c_rec24_4m | far (`rec:24`) | 4m | 1920x1080 | 3.27 | 167 | vs c_gpu **0.110** | the pack's own records, exact. So the 8 byte record is 0.11 levels from exact (`high` 0.49): the quantised scale and yaw |
| c_rec16_4m | far (`rec:16`) | 4m | 1920x1080 | 3.27 | 179 | vs c_gpu 0.057 | float position, quantised look |
| c_rec4_4m / c_rec4_16m | far (`rec:4`) | 4m / 16m | 1920x1080 | 3.49 / 9.50 | 167 / 86 | vs c_gpu **0.69 / 0.90** | 4 bytes: 50 cm position, height from a 17 x 17 grid per tile (up to 5.9 / 8.9 m off), 8 scales, 16 yaws, 4 x 4 tints. Visibly different. Loser. |
| c_cookd_4m / c_cookd_16m | far (`thin:prefix,order:elim,comp:1`) | 4m / 16m | 1920x1080 | 3.45 / 9.51 | 182 / 87 | vs c_gpu 1.42 / 2.12 | single-frame timing of Cook on the distance curve (see t_cookd) |
| c_thin_4m / c_thin_16m | far (`thin:prefix,order:elim`) | 4m / 16m | 1920x1080 | 3.33 / 9.08 (far 0.21 / 0.25) | 182 / 87 | vs c_gpu 1.14 / 2.01 (single frames; converged: t_elim) | items at `high` 16m: 9,885 |

**Record size and memory** (16m: 10,222,837 far-field trees; 4m: 2,523,857):

| record | 16m | 4m | picture vs exact | fits WebGPU defaults (128 MiB binding, 256 MiB buffer)? |
|---|---|---|---|---|
| desktop `PlantRec`, 52 B | 532 MB (all 15.9 M: 828 MB) | 131 MB | - | no |
| pack upright, 24 B | 245 MB | 61 MB | exact | no |
| 16 B (float position + look word) | 164 MB | 40 MB | 0.05 | no |
| **8 B (tile-relative position + look word)** | **82 MB** | **20 MB** | **0.11** | **yes** |
| 4 B (+ a 17 x 17 grid of ground heights per tile, 1.2 KB a tile) | 41 + 12 MB | 10 + 3 MB | 0.69 to 0.90 | yes, but changes the picture |

Plus 32 bytes per tile (0.34 MB at 16m), the item list (4 bytes per 64 records, 0.66 MB),
two 8 MB per-pixel buffers and 0.6 MB of tables. Building the records in the page (sort into
tiles, order, pack, from the pack's 24 byte records) takes 0.5 s at 4m and 2.3 s at 16m with
the `bayer` order, **11.9 s at 16m with `elim`**: the elimination order must be precomputed
in the export, not built in the browser. Upload is one `writeBuffer` in 32 MB pieces; its time
was not measured separately (it is inside the page's load).

Generating the records on the GPU from (tile, index) was not done: the forest is the desktop's,
grown with land cover, species fields and per-tree random numbers on the CPU
(`forest.rs grow_tile`), and a GPU generator would have to reproduce that growth exactly or
change the forest. 8 bytes already fits the defaults with room to spare.

### 5. Stability

`metric:1` measures, per frame, the mean change of displayed luminance from the previous frame
at the reprojected position (`tf_far_metric.wgsl`), over the far field's pixels and over all
pixels; along the 600 frame path the motion itself contributes too, so path numbers compare
runs with each other, not with zero. Stations `high` and `far` held 90 frames, then the path.

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| s_white_4m | far (`jit:1,noise:white,metric:1`) | 4m | 1920x1080 | 3.39 / 3.80 | 164 / 182 | still: far 25.8, all 14.2; path: far 23.1, all 19.3 | the desktop's white noise per (pixel, frame, tree), jittered sample point |
| s_static_4m | far (`noise:static`) | 4m | 1920x1080 | 3.44 / 3.68 | 185 / 192 | still 24.1 / 11.7; path 23.0 / 19.3 | the coverage and view choice fixed per (pixel, tree) |
| s_gr_4m | far (`noise:gr`) | 4m | 1920x1080 | 3.24 / 3.63 | 196 / 185 | still 26.0 / 15.2; path 23.2 / 19.3 | golden-ratio sequence in time from a random start per (pixel, tree) |
| s_ign_4m | far (`noise:ign`) | 4m | 1920x1080 | 3.39 / 3.79 | 179 / 182 | still 26.3 / 15.2; path 22.9 / 19.2 | that, started from interleaved gradient noise over the pixels |
| s_elim_4m | far (`noise:gr,thin:prefix,order:elim`) | 4m | 1920x1080 | 3.25 / 3.49 | 185 / 200 | still 26.5 / 14.3; path **26.0** / 19.3 | prefix thinning, shrinking fade |
| s_desk_4m | far (`noise:gr,thin:desk,order:hash`) | 4m | 1920x1080 | 3.34 / 3.60 | 179 / 196 | still **30.1** / 14.3; path **27.9** / 19.3 | the desktop's thinning: the per-pixel dissolve adds 4 levels of noise in the far field still and 2 moving, against prefix thinning |
| o_white_4m | far (`jit:1,noise:white`, one frame) | 4m | 1920x1080 | 3.52 | 172 | vs e_ref_4m (converged) **8.22** | one frame against the converged picture |
| o_gr_4m | far (`noise:gr`, one frame) | 4m | 1920x1080 | 3.56 | 175 | vs e_ref_4m 8.29 | |
| o_ign_4m | far (`noise:ign`, one frame) | 4m | 1920x1080 | 3.55 | 179 | vs e_ref_4m 8.29 | |
| o4_white_4m / o4_gr_4m | far (`acc:4`, white / golden ratio) | 4m | 1920x1080 | 3.30 / 3.47 | 182 / 182 | vs e_ref_4m **3.85 / 3.72** | 4 frames averaged |
| o16_white_4m / o16_gr_4m | far (`acc:16`) | 4m | 1920x1080 | 3.39 / 3.49 | 196 / 167 | vs e_ref_4m **2.19 / 2.31** | 16 frames. The error falls as 1 / sqrt(frames) (8.2, 3.8, 2.2) for both: the golden-ratio sequence does not converge faster |
| e_gr_4m / e_ign_4m | far (`acc:64`, golden ratio / gradient noise) | 4m | 1920x1080 | 3.55 / 3.56 | 179 / 182 | 31.14 / 31.14 (e_ref 31.15); vs e_ref **1.57 / 1.57** | the mean is unchanged (same distance to the desktop to 0.01). 1.57 against e_ref is two independent 64-frame estimates (about 1.1 levels of noise each, from the 1/sqrt(n) line above), spread evenly over all stations: no bias. **So two converged runs with different random numbers differ by about 1.5 levels by chance; the "vs run" numbers above under that are between runs that share their random numbers (paired), except t_elim vs t_desk.** |
| c_gpu_4m vs e_ref_4m | far (`jit:0`, one frame, against converged) | 4m | 1920x1080 | 3.43 | 182 | vs e_ref_4m **7.76**; over the far field's 16 x 16 blocks 5.5 levels at `high` | no jitter: the sample point at the pixel centre. Stable, but the far field's block means are 5 to 13 levels darker than converged: sampling only pixel centres does not give a tree its area. Jitter is required for the right mean |
| s_nj_static_4m | far (`jit:0,noise:static,metric:1`) | 4m | 1920x1080 | 3.61 / 3.61 | 169 / 192 | still: far **0.06**, all 0.05; path: far 20.8, all 18.2 | no jitter, fixed noise: a still camera shows a still picture |
| s_nj_gr_4m | far (`jit:0,noise:gr,metric:1`) | 4m | 1920x1080 | 3.60 / 3.71 | 169 / 189 | still: far 9.4, all 11.7; path 20.9 / 18.2 | no jitter, coverage noise only: 9.4 of the 25 levels are the coverage and view noise, the rest the jitter |
| s_nj_static_mid0_4m | far (`jit:0,noise:static,mid:0,metric:1`) | 4m | 1920x1080 | 1.30 / 1.10 | 256 / 286 | still: far 0.06; path: **far 22.8**, all 1.8 | the far field alone (no stand-in): with nothing random at all it still changes by 22.8 levels a frame along the path |
| s_white_mid0_4m | far (`jit:1,noise:white,mid:0,metric:1`) | 4m | 1920x1080 | 1.28 / 1.11 | 278 / 263 | still: far 24.0; path: **far 24.6**, all 2.0 | the same with jitter and white noise: 1.8 levels more than with nothing random |

**Findings.**

- With the camera moving, the far field changes by 21 to 25 levels a frame **whatever the
  noise**: 22.8 with nothing random at all. That is one sample per pixel of a forest with 2 to 8
  trees per pixel: which tree a pixel centre lands on changes with any motion. It is aliasing,
  not noise, and no choice of threshold removes it; only more samples or a temporal filter
  (which the desktop has: DLSS Ray Reconstruction) do. The harness has neither, so the far field
  flickers in motion in every variant tried, as the baseline does.
- With the camera still, jitter is required for the right mean (without it the far field is 5 to
  13 levels too dark in its block means), and jitter is most of the still-camera noise (24 of 26
  levels; the coverage and view noise alone is 9.4).
- Golden-ratio and gradient-noise sequences keep the mean (e_gr, e_ign) but neither lowers the
  noise of one frame (8.29 against 8.22) nor converges faster (4 frames 3.72 against 3.85, 16
  frames 2.31 against 2.19). Hashed or blue-noise thresholds are not worth it in the far field;
  what would be is a per-pixel sequence for the **jitter** (the sample point), which was not tried.
- Prefix thinning with the shrinking fade is 4 levels steadier still and 2 levels steadier
  moving than the desktop's per-pixel dissolve (s_elim against s_desk).

## What I recommend

- **Rasteriser:** two compute passes with 32-bit atomics, depth (`atomicMax` on the float's bits,
  into a copy of the frame's depth), then the record id where the depth won, then one
  full-screen resolve that lights each pixel's tree (`rast:c2v`, the default). Same picture as
  hardware points (0.000) and as writing colour in the second pass (0.02); the packed one-pass
  form changes the picture (1.03) and stops at 16.7 M records.
- **What a tree contributes:** its view rectangle's pixel samples, each covered with the
  coverage of the texel it lands on, one of the three views chosen by chance with the desktop's
  weights, at the desktop's texture level, lit by `shade_plant` (`est:sample`, `col:texel`).
  Converged, that is the desktop's estimator. The lit table (`col:table`) is 0.15 to 0.20 from
  it and is the cheaper choice if texture reads ever matter; here they do not.
- **Handover:** at 2 px of crown frame width, each tree at its own size within +-25%, judged
  from the scale in the 8 byte record (`tf_far_core.wgsl in_far_field`, `far_scale`).
- **Record:** 8 bytes, tile-relative (layout under "What the technique is"), 32 bytes a tile.
  82 MB at 16m, 20 MB at 4m, inside WebGPU's default limits, 0.11 levels from exact.
- **Thinning order:** sample elimination per tile (every prefix evenly spread: spacing 0.78 to
  0.97 of a lattice against the desktop subsets' 0.5), **computed in the export**, not the page
  (12 s in WASM at 16m). Thinning by prefix count with the shrinking fade is 4 times cheaper in
  the far passes and steadier than the desktop's per-pixel dissolve, and its converged picture
  is the desktop's thinned picture (same distance to unthinned). **But the benchmark's desktop
  references are the forest scene, which does not thin** (`impostor.rint` thins only on the
  globe: `g.planet.w > 0.5`), so on this benchmark thinning changes the picture by 0.8 / 1.7
  levels (4 / 7 at `high`), and unthinned costs only 0.5 / 0.9 ms. **Default: no thinning.**
  Thinning is for the globe, where it would need the desktop to adopt the same order (the user's
  decision, as the paper survey noted).
- **Stochastic simplification** (area and contrast compensation) does not pay: on the
  desktop's curve it is closer to unthinned than plain thinning but still 0.8 / 1.2 levels off
  and costs more than not thinning; under a pixel it keeps the picture (0.15 / 0.23) but saves
  nothing.
- **Culling:** tiles on the GPU (frustum, far-field distance, prefix length), atomic append,
  indirect dispatch: 0.005 ms, and it halves the passes at 16m. No depth pyramid: it hid
  nothing at these stations.

**Cost of the far field** with all of that, worst station (`high`), converged configuration:
**0.54 ms at 4m and 0.96 ms at 16m** (tile cull 0.005, depth 0.21 / 0.41, tree 0.23 / 0.43,
resolve 0.06 / 0.07; plus 0.04 for the frame average, which is a harness stand-in). Whole frame
at 4m with the far field alone and no stand-in: 1.30 ms. Whole frames with the stand-in
(3.5 / 9.4 ms) are mostly the stand-in, which is the march session's to replace.

## What does not match, and what was not verified

- **The lit picture is brighter than the desktop's in the far field** by 15 to 45 levels: no
  shadows (`sun_vis` = 1), as for the baseline. The comparison that this technique owns, the
  albedo view, is 3 to 4 levels from the desktop where the far field is (baseline 8.5 to 9).
- **The far field matches only converged** (64 frames averaged by the harness while the camera
  stands still). A single frame is 8.2 levels from converged; in motion the far field flickers
  by 21 to 25 levels a frame in every variant (aliasing at one sample per pixel, not noise). The
  browser has no temporal filter in this harness; making one is not part of this work.
- **The stand-in for the nearer band is not the march.** The handover was checked against the
  stand-in only (0.14 to 0.27 levels between handover sizes); it has to be checked again
  against the real march.
- Far-field captures were compared with the desktop only at the six stations and only where
  the far field drew (0% of `floor` and `canopy`, 1 to 28% elsewhere). The canopy beyond the
  grown forest and the ground are the harness's, not this technique's.
- `col:table` with the crown's self-shadow (`ss:1`) was built but not measured.
- Record upload time was not measured on its own; the page's build of the records was
  (0.5 s at 4m, 2.3 s at 16m with the dither order).
- GPU generation of records from (tile, index) was not tried (it would have to regrow the
  desktop's forest exactly).
- The rasteriser timings are one browser (Edge 158, D3D12) on one card, sharing the GPU with
  five other sessions under the lock; pass times repeat within about 0.01 to 0.03 ms between
  runs here. 1 / 4 / 16 million is measured as bare points at two stations; the full far field
  at 4m and 16m at all six.
- The 64-frame converged runs carry about 1.1 levels of their own noise; "vs run" differences
  between runs that do not share random numbers are only meaningful above about 1.5.
- The `acc:N` frame average and the `metric:1` pass are measurement aids, not part of the
  technique's cost (`far average` 0.04 ms is listed in the converged rows' passes).
