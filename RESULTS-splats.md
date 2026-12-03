# Points and splats instead of impostors: results

Technique `splats` (`harness/src/techniques/ts_splats*.rs|wgsl`) and the offline tools in
`splat-study/`. Session webgpu-splats, 2 December 2026. 1920 x 1080, RTX 5080, Edge 158, pack
`temperate8` (the webgpu-base export, hard-linked into this worktree's `web/packs` with the surfel
files added), every timed run and capture under the GPU lock. The run files (`results.json`,
`compare.json`, the solo analyses) are kept in `splat-study/runs/`.

**Verdict.** Surfels should not replace impostors in any distance band. Their converged picture
differs from the desktop's impostor in every band, by 6 to 16 levels on the species' own pixels
in the 4 million tree scene, where the impostor against itself (another random sequence) differs
by 1.0 to 1.9 levels. More points do not close the gap: it is the representation, not the count.
Cost is not the problem (all 4 million trees as one surfel species: 4.3 ms of GPU at the worst
station). The download saving is smaller than hoped once both are compressed (12.6 MB against
15.0 MB for the full set). The one place they come close is trees of about 2 px, which the far
session's atlas-driven compute points already cover at a lower cost.

## What the technique is

- **Surfels** (`splat-study/surfels.py`, 12 s per variant). One variant (European beech, variant
  4: 1.23 M of the 4 M trees, 27 M triangles, a 49 MB atlas) sampled to 1,048,576 points on its
  full mesh, area-weighted (each point stands for 371 m^2 / N of surface). Position and the mesh's
  interpolated normal. **Albedo, baked occlusion and directional visibility come from the
  desktop's own atlas**: each point is projected into all 144 frames and takes the texels of the
  frame that sees it most square-on (`--tol` 0.02 radii behind the baked surface still counts as
  seen; every point was seen by some frame). 16 bytes a point: position 3 x 16 bits over the box,
  octahedral normal 2 x 8 bits, rgba8 sqrt(albedo) + occlusion, rgba8 visibility texel. The file
  also holds each frame's covered share (for the size rules).
- **Order.** Progressive stratified (the sequential-point-tree idea): a 3D grid halved level by
  level, each level adds one point to every cell that has none, random within a level, so any
  prefix is an even sample. A shuffled copy of the same points (`splats_04_rand.bin`) is the
  control. Level of detail = the first `n = ceil(k x w x h)` points, w x h the tree's frame on
  screen in pixels.
- **Size of a point** when only n of N are drawn (`rule:`): `none` the full set's own size;
  `area` area kept (each point A/n, Cook's stochastic simplification); `cov` coverage kept (n
  discs dropped at random in the frame cover what the atlas covers for this view); `union` the
  same in an effective area chosen so that n = 1 and n = N are both exact; **`mix`** the
  geometric mean of `area` and `cov` (the default, chosen by experiment 7). Screen-aligned discs
  of that area (`orient:1` uses |n.v| instead of 1/2; no measurable difference, row 2).
- **Drawing** (`mode:`): `cs` (default) the compute rasteriser of the far session's two-pass
  shape: per plant a lod pass appends items of 64 points (plants of at most 8 points go into a
  list of single points instead, `tiny:8`, experiment X4); a depth pass keeps the nearest disc
  per pixel sample with a 32-bit `atomicMax` on reverse-Z depth bits; an ident pass writes the
  point's number where its depth won; a full-screen resolve shades each pixel's point once with
  `shade_plant` and writes colour and depth. Hardware paths: `quad` (the same disc test per
  fragment), `pt` (point list, a pixel kept with probability = the point's area in pixels), and
  gaussians (`sto` stochastic transparency, `hash` hashed alpha, `wb` weighted blended OIT,
  `sort` CPU-sorted and blended, the reference) of integral = the point's area, peak opacity 0.8.
  The hardware paths shade per point in the vertex shader.
- **The reference and the other plants** are a port of the desktop's primary ray
  (`impostor.rint`) in `ts_splats_imp.wgsl`: box rasterised, one of three frames by chance with
  the desktop's sharpened weights, the 0.12-radius shell, 40 steps and six bisections, coverage by
  chance at the crossing, level bias -0.75, the per-pixel dissolve. No culling (its timings mean
  nothing). Its whole picture is 30.33 levels from the desktop at 4m, the baseline 31.12. A still
  camera shows the running mean of its frames with a Halton sub-pixel jitter (the desktop's
  references are 64 accumulated frames). No shadows anywhere (`sun_vis` 1), as in every harness
  technique so far.

How to run: `python splat-study/surfels.py --pack packs/temperate8 --variant 4 --out
packs/temperate8/splats_04.bin` (and `--order random --out .../splats_04_rand.bin`), set
`SI_WEB_PACKS` to that pack folder, `python tools/build.py`, then
`python tools/run_bench.py --technique "splats&so=k:1,rule:mix" --scene 4m` or a study plan
(`python splat-study/plans.py; python splat-study/run.py solo_k --scene 1m;
python splat-study/analyse.py results/sp_solo_k_1m`).

## Experiments

Columns as README.md asks. **Solo rows** (S) draw five beeches 512, 128, 32, 8 and 2 px tall in
front of the `canopy` camera on black, 68 frames converged, and compare each tree's box with the
same tree drawn by the impostor port (`splat-study/analyse.py`, built on `tools/compare.py`
metrics): **per-tree difference** in 8-bit levels for the five sizes, and **light** (the tree's
summed light over the reference's; 1 = same coverage x brightness). GPU ms there is the whole
small frame. **Scene rows** (C, X) are the benchmark protocol: GPU ms worst station / path p95 of
the whole frame, then the splat passes' own worst station; picture difference against the
desktop (`compare.py`), and against the control in brackets.

### Solo: how many points, and what size

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| S1 imp2 | splats (`mode:imp`) | solo | 1920x1080 | 0.37 | - | per tree 2.07 / 1.77 / 2.04 / 1.50 / 0.56; light 1.00 .. 0.95 | **Noise floor**: the impostor port against itself, another stretch of random numbers. |
| S2 cs_full | splats (`n:1048576,rule:none`) | solo | 1920x1080 | 0.71 | - | 12.24 / 4.17 / 3.49 / 2.05 / 1.59; light 1.01 / 1.01 / 0.93 / 0.90 / 0.69 | **The full set at its own size**: 5.2 M points. 6x the noise floor at 512 px, 3x at 2 px (where it is 31% too dark: discs of total area A on one leaf overlap each other, so they cover less than the leaf). `orient:1`: 11.59 / 3.94 / 3.56 / 2.08 / 1.58, the same within noise. |
| S3 none_k* | splats (`rule:none`) | solo | 1920x1080 | 0.39-0.45 | - | k=1: 18.2 / 20.1 / 21.9 / 15.0 / 5.2; light 0.51 / 0.09 / 0.00 / 0.00 / 0.00 | **No size compensation**: dropped points take their coverage with them; small trees vanish. Loser. |
| S4 area_k* | splats (`rule:area`) | solo | 1920x1080 | 0.39-0.50 | - | k=1: 13.8 / 7.7 / 8.7 / 8.4 / 4.7; light 1.09 / 1.19 / 1.22 / 1.29 / 1.50 | **Area kept** (Cook): too much light, more the fewer the points (to 2.2x the full set's at 2 px). Fewer, bigger discs overlap less than the full set does. Loser. |
| S5 cov_k* | splats (`rule:cov`) | solo | 1920x1080 | 0.39-0.49 | - | k=1: 14.4 / 7.0 / 8.0 / 6.8 / 3.6; light 0.78 / 0.84 / 0.82 / 0.79 / 0.76 | **Coverage kept** (union of discs in the frame): too little light at every size; points cluster in the crown, not over the frame. Loser. |
| S6 union_k* | splats (`rule:union`) | solo | 1920x1080 | 0.39-0.50 | - | k=1: 13.8 / 7.7 / 8.7 / 8.1 / 4.2; light 1.09 / 1.19 / 1.21 / 1.26 / 1.10 | Exact at n = 1 and n = N, but equal to `area` except for the smallest trees. Loser. |
| S7 mix_k* | splats (`rule:mix`) | solo | 1920x1080 | 0.39-0.49 | - | k=1: 13.7 / 6.7 / 7.8 / 7.0 / 4.0; k=4: 12.3 / 4.9 / 4.9 / 5.2 / 1.7; k=16: 12.3 / 4.3 / 3.9 / 3.5 / 0.9. Light 0.90 .. 1.05 at every size for k >= 0.5 | **The default.** The geometric mean of `area` and `cov` keeps the light within 10% of the impostor's at all five sizes. An empirical rule, not derived. |
| S8 rand_* | splats (`file:rand`) | solo | 1920x1080 | 0.39-0.57 | - | against the full set, k=1, `area`: 7.47 / 5.94 / 7.26 / 7.27 / 4.27 (stratified: 7.66 / 6.82 / 9.37 / 8.70 / 5.25) | **The even order is worse.** A random prefix overlaps the way the full set does (what area compensation assumes); an even prefix overlaps less, so enlarged discs over-cover. With `mix` against the impostor: random k=4 12.7 / 5.0 / 4.9 / 3.4 / 1.6, light 0.87 .. 0.95. The prefix property is kept either way. |
| S9 debug3 | splats, `--debug 3` (albedo) | solo | 1920x1080 | 0.68 | - | full set 7.25 / 2.38 / 1.68 / 0.83 / 0.29 (floor 1.40 / 1.05 / 1.06 / 0.56 / 0.18); `union` k=4 7.22 / 3.42 / 3.30 / 2.82 / 0.35 | Without light: coverage and which texel. The full set's albedo is 5x the floor at 512 px: discs of a mesh against a marched height field are different shapes up close. |
| S10 debug4 | splats, `--debug 4` (occlusion) | solo | 1920x1080 | 0.68 | - | with baked occlusion per point 18.1 / 6.1 / 3.8 / 1.7 / 0.5; without (`shade:1`) 31.5 / 14.6 / 9.6 / 4.3 / 1.0 (floor 3.4 / 2.5 / 2.4 / 1.3 / 0.4) | **What a point has to carry**: the baked occlusion and visibility halve the occlusion difference; normal-only lighting makes trees 1.2 to 1.6x too bright in this view. 8 of the 16 bytes are these two texels. |
| S11 debug10 | splats, `--debug 10` (diffuse) | solo | 1920x1080 | 0.68 | - | all under 1.1 levels | **Not usable**: diffuse light alone is mostly under one 8-bit level. Loser (as a measurement). |

**How many points a tree needs** (`mix`, n = k x w x h; "within 10%": per-tree difference within
10% of the full set's own difference from the impostor):

| tree height | w x h (px) | points within 10% of the full set | difference there | full set | impostor floor |
|---|---|---|---|---|---|
| 512 px | 166,800 | ~330,000 (k=2) | 12.6 | 12.2 | 2.1 |
| 128 px | 10,400 | ~83,000 (k=8) | 4.5 | 4.2 | 1.8 |
| 32 px | 650 | ~10,400 (k=16) | 3.9 | 3.5 | 2.0 |
| 8 px | 41 | not reached at 650 (k=16) | 3.5 | 2.1 | 1.5 |
| 2 px | 2.5 | 21 to 41 (k=8 to 16) | 1.2 to 0.9 | 1.6 | 0.6 |

None of them reaches the impostor's own noise at 8 px or more.

### Solo: ways of drawing the points, and splats without sorting

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| S12 quad_k1 | splats (`mode:quad`) | solo | 1920x1080 | 0.43 | - | identical to `cs` (every number) | Hardware quads with the same disc test: the same picture as the compute rasteriser. |
| S13 pt_k1, pt_k4 | splats (`mode:pt`) | solo | 1920x1080 | 0.42 / 0.68 | - | k=1 12.8 / 6.1 / 7.6 / 7.2 / 4.4; light 0.97 .. 1.22 | Hardware points, one pixel kept by chance: right only for sub-pixel points; small trees 10 to 25% too bright. Loser. |
| S14 sort | splats (`mode:sort,n:20000`) | solo | 1920x1080 | 0.38 | - | against the impostor 13.95 / 5.36 / 3.58 / 2.45 / 1.40 | **Sorted gaussians, the reference**: 20,000 isotropic gaussians a tree made from the surfels (not fitted: no fitting library was downloaded), sorted back to front on the CPU, blended. Discs with the same points: 18.0 / 5.7 / 3.9 / 3.0 / 1.6: soft edges help a little. |
| S15 sto | splats (`mode:sto`) | solo | 1920x1080 | 0.46 | - | **against sorted 1.87 / 1.21 / 1.14 / 0.89 / 0.38**; one frame 16.4 / 12.6 / 12.6 / 9.9 / 3.8 | Stochastic transparency with the depth test: **converges to the sorted picture** (what is left is the 68-frame noise, about the impostor's floor). One frame is 10 to 16 levels off: it needs the temporal filter, as the desktop's own coverage by chance does. A sorted frame without jitter averaging is 3.0 / 6.0 / 8.4 / 7.0 / 2.1 from converged (aliasing alone). |
| S16 hash | splats (`mode:hash`) | solo | 1920x1080 | 0.46 | - | against sorted 1.63 / 1.10 / 1.13 / 0.90 / 0.20; one frame 16.4 / 12.4 / 13.6 / 10.3 / 2.2 | Hashed alpha (threshold fixed to the splat's surface, moved each frame): converges like `sto`; the same noise in one frame. Not measured: stability in motion, its point. |
| S17 wb | splats (`mode:wb`) | solo | 1920x1080 | 0.47 | - | against sorted 1.14 / 0.56 / 0.28 / 0.15 / 0.03 | Weighted blended OIT (McGuire and Bavoil eq. 9): nearly the sorted picture here, **but only because** a tree's splats lie within a few metres at 30 m to 10 km, where the weight is clamped and equal: a best case. Biased in general; not run at scene scale. |
| S18 op1 | splats (`op:1`) | solo | 1920x1080 | 0.38 | - | sorted vs `sto`, opacity 1: 2.44 / 1.15 / 1.19 / 1.17 / 0.42 | Peak opacity 1 instead of 0.8: the same conclusions. |

### The 4 million tree scene (beech as splats, everything else as impostors)

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| C1 sc_imp_4m | splats (`mode:imp`) | 4m | 1920x1080 | 16.13 / 17.35 | 56 / 67 | 30.33 | **The control**: every plant by the impostor port (unculled, so slow; its timing is not a result). |
| C2 sc_imp_seed_4m | splats (`mode:imp,seed:100000`) | 4m | 1920x1080 | 16.21 / - | 56 / - | 30.33 (0.94) | **Noise floor of the scene**: another random sequence; 0.6 to 1.5 levels per station. (The same seed twice is bit-identical, 0.00.) |
| C3 sc_default_4m | splats (`k:1,rule:mix`) | 4m | 1920x1080 | 10.16 / 10.78, **splats 1.18** | 77 / 105 | 30.77 (4.22) | **Beech as surfels.** 1.23 M plants, 4.4 to 16.2 M points a frame; splat passes 0.59 to 1.18 ms (lod 0.08-0.18, depth 0.24-0.50, ident 0.25-0.51, resolve 0.03). Identical to the run before `tiny` existed (0.00), 0.15 ms cheaper. |
| C4 sc_mix_k4_4m | splats (`k:4,rule:mix`) | 4m | 1920x1080 | 11.66 / 12.34, splats 2.68 | 73 / 100 | 30.93 (3.42) | Four times the points: 0.8 levels closer to the control, 2.3 times the cost. |
| C5 sc_rand_k1_4m | splats (`file:rand`) | 4m | 1920x1080 | 10.35 / -, splats 1.34 | 81 / - | 30.88 (4.00) | The shuffled order: a little closer to the control than the even order (as S8). |
| C6 sc_quad_k1_4m | splats (`mode:quad`) | 4m | 1920x1080 | 23.69 / 25.74, splats 17.26 | 38 / 48 | 30.77 (vs C3 **0.00**) | Hardware quads: the identical picture, **15 times the cost**. But they shade every point in the vertex shader (15 M shadings against 2 M pixels): this compares the two designs, not the rasterisers. A hardware path writing ids into a visibility buffer was not built. Loser. |
| C7 sc_pt_k1_4m | splats (`mode:pt`) | 4m | 1920x1080 | 22.41 / 24.38, splats 15.85 | 41 / 50 | 30.87 (3.91) | Hardware points (same per-point shading). Loser. |
| C8 sc_sto_k1_4m | splats (`mode:sto`) | 4m | 1920x1080 | 23.69 / 25.67, splats 17.26 | 39 / 48 | 30.87 (3.86) | Gaussians with stochastic transparency over the scene (same per-point shading). Loser on cost. |

**By distance** (`splat-study/bands.py`: pixels where a beech stands, by its height on screen,
from mask captures `sc_mask_*_4m` of both renderings; all six stations; mean absolute difference):

| band | pixels | control vs desktop | splats k=1 vs desktop | splats k=4 vs desktop | **control vs reseeded control** | **splats k=1 vs control** | **splats k=4 vs control** |
|---|---|---|---|---|---|---|---|
| 1-4 px | 510 k | 22.49 | 21.16 | 21.62 | 1.01 | 8.28 | 5.94 |
| 4-16 px | 1.39 M | 30.98 | 34.10 | 33.87 | 1.06 | 10.11 | 8.35 |
| 16-64 px | 1.08 M | 47.66 | 49.46 | 49.91 | 1.21 | 12.50 | 9.65 |
| 64-256 px | 302 k | 49.21 | 53.27 | 53.53 | 1.41 | 12.30 | 10.32 |
| over 256 px | 645 k | 80.38 | 79.17 | 80.97 | 1.88 | 17.98 | 15.68 |

Against the desktop both renderings are 20 to 80 levels off on these pixels, dominated by the
missing shadows (and, over 256 px, the desktop's real meshes). Splats are closer to the desktop
than the control in the 1-4 px and over-256 px bands, but there they are **darker** than the
impostor (tone 18.0 against 21.7 at 1-4 px) in a picture that is too bright without shadows: an
error that happens to point the right way, not a better match. Against the impostor itself, the
like-for-like question, they differ by 6 to 18 levels in every band, 5 to 10 times the floor.

### Scale: every tree as the one species

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| X1 sc_all_k1_1m | splats (`all:1`) | 1m | 1920x1080 | 4.46 / 5.17, splats 3.40 | 156 / 213 | 37.65 (different forest) | 995 k beeches, 9 to 63 M points a frame. |
| X2 sc_all_tiny_4m | splats (`all:1,tiny:8`) | 4m | 1920x1080 | 6.12 / 7.95, **splats 4.30** | 105 / 130 | 38.40; against the same forest as impostors (X5) **7.12** | 4.0 M beeches, 15 to 54 M points. Without `tiny`: 6.61 / 8.30, splats 5.26, identical picture (0.00). |
| X3 sc_all_k1_16m | splats (`all:1`) | 16m | 1920x1080 | 12.64 / 12.58, splats 11.47 | 69 / 72 | **invalid** | **A bug, kept as a loser**: every plant took at least one 64-point item and the item list (4 M) overflowed, so 0.3 to 1.4 M trees per station were not drawn (the technique counts them: "plants over the item capacity"). Found by the next row. |
| X4 sc_all_tiny_16m | splats (`all:1,tiny:8`) | 16m | 1920x1080 | 8.53 / 8.23, **splats 6.99** | 84 / 103 | 42.11 | **Plants of at most 8 points as single points**, one thread each: none dropped, 23 to 90 M points, splat passes 4.8 to 7.0 ms (lod 1.1 to 1.8 of it). |
| X5 sc_all_imp_4m | splats (`all:1,mode:imp`) | 4m | 1920x1080 | 28.50 / - | 33 / - | 37.62 | The all-beech forest as impostors (the unculled port): the control for X2. |

### Memory and download

| | beech surfels | beech atlas |
|---|---|---|
| file, all 1,048,576 points | 16.8 MB (xz 12.6 MB) | 49.0 MB (xz 15.0 MB) |
| prefix for a 512 px tree at k=1 (167 k points) | 2.7 MB (xz 2.2 MB) | - |
| prefix for 128 px at k=4 (42 k) | 0.67 MB (xz 0.57 MB) | - |

(xz with Python's lzma; brotli is not installed here and was not downloaded.) The points are
nearly incompressible: random positions in a shuffled order. GPU memory beyond the harness: the
surfels (16.8 MB, twice with the shuffled control loaded), 24 bytes a splat plant (29 MB at 4m,
382 MB with every tree at 16m), 4 bytes a plant of counts, the item list 32 MB, the single-point
list 256 MB (a fixed cap sized for 16m; could be sized to the plant count), depth and ids 17 MB,
the running mean 33 MB. The impostor port's 32 bytes a plant (134 MB at 4m) is the control's.

## The answers

- **Points per tree** to come within 10% of the full set's own picture: about 330 k at 512 px,
  83 k at 128 px, 10 k at 32 px, none tried was enough at 8 px, 20 to 40 at 2 px. Even the full
  million is 12 / 4.2 / 3.5 / 2.1 / 1.6 levels from the impostor per tree where the impostor's own
  noise is 2.1 / 1.8 / 2.0 / 1.5 / 0.6.
- **Size compensation**: neither textbook rule keeps the light. Area kept over-covers (1.1 to
  2.2 times the full set's light), coverage kept under-covers (0.75 to 0.9). An empirical blend
  keeps it within 10% of the impostor. A random prefix suits area compensation better than an
  even one: the stratified order, the reason for sequential point trees, makes the picture worse
  here.
- **Splats without sorting**: stochastic transparency and hashed alpha converge to the sorted
  picture within the noise left after 68 frames; one frame is 10 to 16 levels off, so they need a
  temporal filter. Weighted blended OIT was close to sorted on single trees, in a best case.
- **Shading**: lit by normal alone, points are 1.2 to 1.6 times too bright in the occlusion view;
  carrying the atlas's baked occlusion and visibility texel per point halves that difference.
  Matching needs at least those 8 bytes a point on top of position and normal.
- **Cost**: compute rasteriser, all trees as one species: 3.4 ms (1m), 4.3 ms (4m), 7.0 ms (16m)
  worst station, of which depth + ident are 80%. Beech alone in the 4m scene: 0.6 to 1.2 ms.
  Hardware quads and points with per-point shading: 13 to 15 times that.

**Where this leaves the question.** Points give a continuous level of detail and real parallax,
and they are affordable. But the picture rule decides: in every band the converged surfels are 5
to 10 times further from the desktop's impostor than the impostor is from itself, and more
points do not fix it (k = 4 to 16 moves the bands by 2 to 3 levels). The difference is in what is
drawn (mesh discs against the bake's height field, per-leaf shading against baked texels), so the
desktop's own picture would have to change to match. Below 4 px, where they come closest, the far
session's compute points read the atlas itself and match the desktop in the converged average at 0.54 ms
(webgpu-far, RESULTS-far.md), which is cheaper and nearer. Keep impostors; this branch does not
need to be merged into the combined renderer.

## What was not verified

- **Per tree against the desktop**: the solo rows compare with my port of `impostor.rint`, not
  with desktop captures of single trees (none exist; making them means running the engine in a
  staging folder with a custom scene). The port's whole picture is 30.33 from the desktop at 4m
  (baseline 31.12, the march session's port is the measured one).
- **One species**: only beech has surfels. Other species, shrubs and grass were not sampled.
- **No shadows** in either rendering; the desktop's real meshes near the camera are in the
  references and in neither rendering.
- **The hardware paths shade per point**; a hardware visibility-buffer path (ids into an R32Uint
  target, one shading per pixel) was not built, so "hardware is 15x slower" holds for this design
  only. The far session's bare hardware points cost 0.61 ms for 16 M.
- **Motion**: every picture is a still camera's running mean; flicker and pops while moving, and
  the level of detail changing count from frame to frame, were not measured. The path's timings
  are measured; its pictures are not compared.
- **Sorted splats** only on the solo trees (a CPU sort of 100 k points a frame); gaussians are
  isotropic and converted from surfels, not fitted to renders (no fitting library was fetched).
  Weighted blended OIT was not tested at scene scale.
- **The `mix` size rule is empirical**, fitted on this one species and view; `union` and the
  other rules are derived but lose. The orientation option (`orient:1`) was tried only on the
  full set.
- **The impostor port is unculled**; its frame times are not a cost of impostors. Compare splat
  costs with the other sessions' impostor numbers (baseline 3.2 ms at 4m for every plant; the
  march 0 to 2.9 ms; the far field 0.54 ms).
- Only Edge 158 on this machine.
