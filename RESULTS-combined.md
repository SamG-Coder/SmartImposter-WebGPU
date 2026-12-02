# Results: the five techniques as one renderer (technique `forest`)

The forest of `temperate8` drawn in the browser by one technique that uses each of the five
WebGPU experiments for the band it was built for, at 1, 4 and 16 million trees, against the
desktop engine's 64-frame reference pictures. 1920 x 1080, RTX 5080, Edge 158, every timed run
and capture under the GPU lock (`tools/gpulock.py`, through `run_bench.py`). Pack: `temperate8`
from the near session's worktree (`SI_WEB_PACKS`), which adds the near technique's reduced meshes
(`near_NN.bin`, `tools/near_lods.py`) to the foundation's pack by hard links.

Run any row again with `python tools/forest_run.py <name> --scene <s> --fo "<switches>"`; each
row's summary (per-pass medians at every station and on the path, counters, comparison) is in
`forest-runs/<name>.json`. `tools/forest_classes.py results/<run>` splits a run's picture
difference by what the desktop's pixel shows.

## The answer in one table

`?technique=forest` with its defaults (shadows traced through the grid over the whole forest,
the canopy model's gap fraction for the ground's sky light, meshes within 50 m, the march down to
2 px, far points below, one temporal pass). GPU ms: worst station median / path 95th percentile.
fps: worst station / path (the page waits for the GPU after every frame, README "fps").
Picture difference: `compare.py` against the desktop's 64-frame references, mean of the six
stations (SSIM in brackets).

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| f20_final_1m | forest | 1m (994,854 trees) | 1920x1080 | 10.06 / 13.67 | 82 / 110 | **12.46** (0.792) | baseline 1.56 ms, 33.4; best single technique `shadows` 17.6 |
| f20_final_4m | forest | 4m (4,007,012 trees) | 1920x1080 | 9.86 / 15.60 | 84 / 89 | **11.41** (0.836) | baseline 3.24 ms, 31.1; `shadows` 17.8 |
| f20_final_16m | forest | 16m (15,929,825 trees) | 1920x1080 | 12.52 / 15.14 | 61 / 68 | **11.71** (0.817) | baseline 9.31 ms, 36.2; `shadows` 18.3 at 14.9 ms |
| f22_final_small_maps_16m | forest | 16m | 1920x1080 | 12.53 / 15.27 | 64 / 69 | 11.71; **0.00 against f20_final_16m** | the defaults as committed: the canopy height maps, never read when the whole forest is traced, built 256 texels wide instead of 8192 (GPU 867 -> 18 MB, build 10 s -> 1.4 s). Same pixels |

### Per station (the final runs), against the desktop

| station | 1m diff / SSIM | 4m diff / SSIM | 16m diff / SSIM | 1m GPU ms | 4m GPU ms | 16m GPU ms |
|---|---|---|---|---|---|---|
| floor | 20.19 / 0.639 | 21.55 / 0.681 | 22.82 / 0.598 | 10.06 | 9.00 | 12.52 |
| canopy | 9.08 / 0.812 | 7.67 / 0.867 | 10.18 / 0.809 | 8.72 | 8.67 | 12.48 |
| ridge | 9.56 / 0.894 | 10.13 / 0.891 | 10.69 / 0.883 | 6.68 | 8.28 | 10.34 |
| aerial | 11.30 / 0.835 | 9.91 / 0.859 | 9.19 / 0.864 | 7.93 | 9.63 | 11.18 |
| high | 11.07 / 0.793 | 9.80 / 0.821 | 9.08 / 0.837 | 7.23 | 9.86 | 12.05 |
| far | 13.57 / 0.779 | 9.39 / 0.901 | 8.29 / 0.912 | 0.55 | 6.80 | 8.95 |
| path (p95) | | | | 13.67 | 15.60 | 15.14 |

Side by side (desktop, forest, difference x4) for every station and scene:
`forest-pictures/<scene>/<station>.jpg` (from `results/f20_final_<scene>/compare`).

### Where the time goes (median GPU ms per pass, final runs)

| station | environment | meshes | march | far (cull + depth + tree + resolve) | light | temporal | total |
|---|---|---|---|---|---|---|---|
| 4m floor | 0.26 | 3.81 | 2.09 | 0.24 | 2.34 | 0.13 | 9.00 |
| 4m canopy | 0.25 | 1.63 | 3.62 | 0.23 | 2.68 | 0.13 | 8.67 |
| 4m ridge | 0.31 | - | 4.50 | 0.29 | 2.93 | 0.13 | 8.28 |
| 4m aerial | 0.37 | - | 4.63 | 0.36 | 4.00 | 0.14 | 9.63 |
| 4m high | 0.33 | - | 3.25 | 0.50 | 5.53 | 0.14 | 9.86 |
| 4m far | 0.19 | - | 3.01 | 0.15 | 3.20 | 0.12 | 6.80 |
| 4m path (median frame) | 0.27 | - | 4.28 | 0.26 | 3.10 | 0.10 | 9.09 |
| 16m floor | 0.25 | 4.79 | 3.61 | 0.59 | 2.99 | 0.14 | 12.52 |
| 16m canopy | 0.25 | 3.85 | 5.00 | 0.54 | 2.50 | 0.13 | 12.48 |
| 16m ridge | 0.30 | - | 5.84 | 0.66 | 3.25 | 0.13 | 10.34 |
| 16m aerial | 0.37 | - | 5.41 | 0.77 | 4.34 | 0.14 | 11.18 |
| 16m high | 0.32 | - | 3.68 | 0.94 | 6.83 | 0.14 | 12.05 |
| 16m far | 0.18 | - | 4.27 | 0.55 | 3.67 | 0.12 | 8.95 |
| 16m path (median frame) | 0.27 | - | 5.47 | 0.63 | 3.38 | 0.10 | 11.12 |

The rest of each total (0.3 to 0.6 ms) is the depth copies before the march's four slabs and
the far field's depth copy, which have no timestamps of their own, and the present pass (0.02).
CPU time per frame 0.2 ms (1m, 4m) to 0.5 ms (16m). Counters at 16m: 3.3 to 4.9 M plants
submitted to the march per frame (whole quadtree cells; the vertex shader drops those the far
field takes), 31 to 57 M mesh triangles at floor and canopy, 45,000 far-field items of 64 records
at `high`.

## Every configuration tried

Rows f01 to f16 ran with the first defaults: traced shadows to 2 km fading to the canopy's by
3 km (`dist:2000,fade:3000`), the harness's stand-in sky light on the ground (`gnd:0`). Rows
without a path figure ran the six stations only (`--no-path`). "vs" = against the named run's
captures; both runs use the same random numbers (they are keyed by pixel, frame and plant), so a
picture-neutral change reads 0.00.

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| f01_default_1m | forest | 1m | 1920x1080 | 10.16 / 13.76 | 79 / 111 | 13.92 (0.724) | first combination: trace to 2 km, canopy beyond, stand-in sky light |
| f01_default_4m | forest | 4m | 1920x1080 | 9.09 / 15.54 | 85 / 97 | 13.54 (0.737) | the same |
| f01_default_16m | forest | 16m | 1920x1080 | 12.63 / 15.23 | 67 / 83 | 14.17 (0.705) | the same |
| f02_gnd1_4m | forest (`gnd:1`) | 4m | 1920x1080 | 9.12 | 90 | 13.41 | the canopy model's gap fraction as the ground's sky light instead of the stand-in's `1 - 0.6 cover`: 0.13 closer, free. **Kept** |
| f03_noshadow_4m | forest (`shadow:0`) | 4m | 1920x1080 | 6.78 | 111 | 29.23 | no sun shadows: plants +40.6 levels too bright, meshes +41.9 (forest_classes). The shadows are worth 15.7 levels for 2.3 ms here |
| f04_canopyonly_4m | forest (`shadow:1`) | 4m | 1920x1080 | 7.14 | 106 | 17.39 | the canopy height map everywhere, no trace: plants 10.5 levels off at 8x8 (traced: 2.5), meshes +14.7 too bright. Cheapest shadows (light pass 0.5 to 1.4 ms) and 6 levels worse than tracing everything. Loser |
| f05_trace1k_4m | forest (`dist:1000,fade:2000`) | 4m | 1920x1080 | 9.08 | 91 | 14.10 | traced to 1 km: same cost as 2 km, 0.56 worse |
| f06_trace4k_4m | forest (`dist:4000,fade:5000`) | 4m | 1920x1080 | 9.16 | 88 | 12.36 | traced to 4 km: 1.18 closer than 2 km for 0.07 ms more at the worst station |
| f12_traceall_4m | forest (trace everywhere) | 4m | 1920x1080 | 9.74 | 84 | 11.52 | **traced over the whole forest: 2.02 closer than the 2 km handover**, +0.65 ms at the worst station (`high`: light pass 1.3 -> 5.4 ms). The canopy's far shadows are further from the desktop than the trace at every distance measured. **Kept** |
| f13_traceall_16m | forest (trace everywhere) | 16m | 1920x1080 | 12.44 / 15.10 | 66 / 74 | 11.88 | the same at 16 M: 2.29 closer than f01, no slower at the worst station |
| f14_traceall_gnd1_4m | forest (trace everywhere, `gnd:1`) | 4m | 1920x1080 | 10.05 / 15.57 | 82 / 90 | 11.41 | both kept: the defaults of f20 |
| f07_nomesh_4m | forest (`lod:0`) | 4m | 1920x1080 | 8.97 | 91 | 15.12 | no meshes (the march draws everything): 1.58 further from the desktop. The meshes cost 3.8 ms at floor and 1.6 at canopy (f01) and pay their way there |
| f08_hand1_4m | forest (`hand:1`) | 4m | 1920x1080 | 10.60 | 79 | 13.54; vs f01_default_4m **0.07** | far field from 1 px: the march takes the 1-2 px trees: no visible seam, 1.5 ms dearer |
| f09_hand4_4m | forest (`hand:4`) | 4m | 1920x1080 | 9.00 | 90 | 13.55; vs f01_default_4m **0.16** | far field from 4 px: the far points take the 2-4 px trees: 0.16 levels (the far session's own seam was 0.27 against its stand-in), and only 0.09 ms cheaper. The 2 px default is kept; no stand-in is needed between 2 and 4 px |
| f10_notaa_4m | forest (`taa:0`) | 4m | 1920x1080 | 8.97 | 90 | 20.92 | no temporal pass: one frame of every band's stochastic sampling, 7.4 levels further from the desktop's accumulated picture |
| f11_slabs1_4m | forest (`slabs:1`) | 4m | 1920x1080 | 10.33 | 80 | 13.54; vs f01_default_4m **0.00** | the march in one group instead of four: the same pixels (the slabs are picture-neutral, and the frame's random numbers are deterministic), 1.2 ms dearer |
| f15_thin_4m | forest (`thin:1`) | 4m | 1920x1080 | 8.67 | 91 | 13.75 | the canopy's thinning (trees the far field could have, kept 2.5 -> 4.5 km by a ramp, prefix-thinned in the far field, by a fixed number per plant in the march) with its geometric-optical model filling in on the ground: 0.21 further from the desktop, whose forest scene does not thin, for 0.42 ms. Loser on this benchmark |
| f16_thin_16m | forest (`thin:1`) | 16m | 1920x1080 | 12.02 | 71 | 14.38 | the same at 16 M: 0.21 worse, 0.61 ms saved. Loser |
| f21_ns1_4m | forest (`ns:1`) | 4m | 1920x1080 | 8.52 / 14.89 | 82 / 88 | 11.45; vs f20_final_4m 0.65 | one coverage threshold per shadow march (the desktop's single sample) instead of 16: light pass 1.3 to 1.7 ms cheaper; the converged still picture as close to the desktop (11.45 against 11.41), 0.65 from f20, the size of two independent 64-frame estimates (the thresholds are drawn differently, so the runs are not paired). Single moving frames are noisier (`shadows` measured 17.5 against 12.6 levels per pixel on the ground in one frame); not measured here. Not the default |
| f21_ns1_16m | forest (`ns:1`) | 16m | 1920x1080 | 11.72 / 14.37 | 64 / 83 | 11.76; vs f20_final_16m 0.72 | the same at 16 M: 0.8 ms at the worst station, 2.1 at `high` |
| f20_final_1m, 4m, 16m, f22 | forest (defaults) | | | | | | the table at the top |

## The four questions

### 1. Does it hold 60 fps at 1920 x 1080?

**At 4 million trees: yes.** Worst station 84 fps, path 89 fps by the README's measure (the page
waits for the GPU after every frame); 9.86 ms of GPU at the worst station (`high`), 15.6 ms at the
path's 95th percentile (frames on the forest floor with the meshes), 9.1 ms at its median.

**At 16 million trees: yes, but only just.** Worst station 61 fps (f20; 64 and 66 in f22 and f13,
the same work: the browser's round trip moves from run to run), path 68 fps; 12.5 ms of GPU at the
worst stations (`floor`, `canopy`), 15.1 ms at the path's 95th percentile. That is 4.2 ms of
headroom against a 16.7 ms frame on this RTX 5080, measured with the browser waiting for every
frame. It is a pass, not a margin: a slower GPU, a busier camera path or a larger near band would
not hold it. With one shadow threshold (f21, not the default) the worst station is 11.7 ms.

### 2. How far is its picture from the desktop, and what is left?

**11.4 levels at 4 M, 11.7 at 16 M, 12.5 at 1 M** (mean absolute difference, 8-bit; SSIM 0.84 /
0.82 / 0.79). Every single technique was 17.6 or further; the baseline 31 to 36. Split by what the
desktop's pixel shows (`tools/forest_classes.py`, the desktop's LOD view; "share" adds up to the
whole-picture number):

| scene | ground: share / diff / bias / 8x8 | impostor plants: share / diff / bias / 8x8 | meshes: share / diff / bias / 8x8 | sky |
|---|---|---|---|---|
| 1m | 5.4 / 19.6 / +5.4 / 15.6 | 3.1 / 9.5 / +1.1 / 2.5 | 3.4 / 26.3 / -3.8 / 12.0 | 0.0 |
| 4m | 3.4 / 22.8 / +14.3 / 21.1 | 4.4 / 9.8 / +0.8 / **2.5** | 2.8 / 28.7 / -1.9 / 12.4 | 0.0 |
| 16m | 2.7 / 20.4 / +13.2 / 18.6 | 4.1 / 8.6 / +0.2 / **2.2** | 4.1 / 29.2 / -7.4 / 15.8 | 0.0 |
| 4m, no shadows (f03) | 4.7 / 31.6 / +14.8 / 24.3 | 18.4 / 41.9 / +40.6 / 40.9 | 4.2 / 51.5 / +41.9 / 42.6 | 0.0 |

(The rest, under a level, is pixels the LOD view's colours do not classify.) Over the impostor
plants (half the picture: the march and the far points, shadowed) the forest is within a level in
tone and 2.2 to 2.5 levels at 8 x 8 blocks; the per-pixel 9 to 10 levels that remain there are
sampling: the desktop's 64 frames are rendered at 1281 x 720 and rebuilt by DLSS Ray
Reconstruction, ours at 1920 x 1080 averaged plainly. The three largest remaining causes:

1. **The ground** (the harness's stand-in): 18% of the pixels at 4 M but a third of the
   difference; 13 to 14 levels too bright on average and still 19 to 21 levels off at 8 x 8, so it
   is structural, not noise: flat colours mixed by the far mask against the desktop's scanned
   materials painted by moisture, slope and height; no roads; river banks and water a flat tint;
   the far mountains beyond the forest warmer and browner on the desktop (the red band in
   `forest-pictures/4m/high.jpg`, `ridge.jpg`). The trees' shadows on it match: `shadows` measured
   the ground's shadow term within 0.5 to 1.8 levels at 8 x 8 on four stations.
2. **The near field at `floor`** (20 to 23 levels at that station, the worst of the six): mesh
   pixels 26 to 29 levels off per pixel, 12 to 16 at 8 x 8, and too dark at 16 M (-7.4). Most of
   those pixels are grass: the desktop has its lawn layer and real lawn blades (`lawn.glsl`) that
   the harness has neither of; the near trees are `near`'s reduced levels (`k = 1`, 6 levels from
   finer ones at floor by its own measurement) with occlusion borrowed from the impostor bake
   (22 levels from the desktop's traced occlusion in its debug view), and their shadows come from
   the trees' impostors in the grid, not from the meshes.
3. **Pixel-scale sampling of the crowns**: the 9 to 10 levels per pixel on the plants against 2.5
   at 8 x 8 above, and SSIM; the desktop's DLSS reconstruction of a 1281 x 720 render against our
   native-resolution average. Not a defect of either, but it keeps the whole-picture number from
   going much under 8 even with a perfect ground.

**Porting the desktop's ground**: not done. The split above already makes the comparison mean
something for the forest: the plants' own error is separated from the ground's, and the ground's
error is a fixed property of the harness that is the same for every technique. Porting
`tri.rchit`'s terrain materials would need the scanned ground textures in the pack (an export
change) and the lawn; it would move the whole-picture number, by up to the ground's 3.4-level
share at 4 M, without telling anything new about the forest. It is the obvious next step if the
whole-picture number itself is the goal; it is a separate piece of work and was not started.

### 3. Where the frame time goes, and the three cuts most likely to help without changing the picture

At 16 M (the tight case): the **march** 3.6 to 5.8 ms (the largest everywhere but `high`), the
**lighting pass** 2.5 to 6.8 ms (the shadow trace; largest where much of the screen is far forest:
`high`, `aerial`), the **meshes** 3.9 to 4.8 ms at `floor` and `canopy` only, the **far field** 0.5
to 0.9 ms, sky and terrain 0.3, the temporal pass 0.13. The tree count matters through the march
(it submits 3.3 to 4.9 M plants at 16 M against 1.3 to 2.4 M at 4 M) and the far field; the
lighting pass grows with the trees in a ray's way, not their number. Three cuts, most likely
first:

1. **One coverage threshold per shadow march** (`ns:1`, measured, f21): 0.8 to 2.1 ms at 16 M, the
   converged still picture as close to the desktop as with 16 (11.76 against 11.71). It is the
   desktop's own single sample, but a single moving frame is noisier; whether the temporal pass
   hides that in motion was not measured, which is why it is not the default.
2. **Compacting the march's plants per frame on the GPU**: the march draws whole quadtree cells and
   its vertex shader drops the plants the far field takes, 36 vertices for every plant in a box
   cell; a compute pass that writes only the plants the march keeps (the same test) into an
   indirect draw would leave every pixel as it is and remove most of the 3 to 5 M plants'
   vertex work at 16 M. Not built; the saving is not measured (the march's time was not split
   into vertex and fragment work).
3. **Occlusion culling of the mesh parts**: `near` counted that 15 to 35% of the triangles drawn
   at `floor` and `canopy` belong to parts that show no pixel (at most about 1.4 ms at floor); a
   depth pyramid of the previous frame or of a first pass would cull some of them with no change to
   the picture. Not built here either.

Already in and measured as picture-neutral: the march's depth slabs (1.2 ms, f11, 0.00) and frame
bounds skip, the far field's GPU tile culling, the canopy maps made small when unused (f22, 0.00).
Not a cut: handing the 2-4 px trees to the far points (f09: 0.09 ms for 0.16 levels).

### 4. Memory and download

**GPU memory**, the forest's own resources (the harness's targets and terrain mesh besides):

| | 1m | 4m | 16m |
|---|---|---|---|
| impostor atlases (texture arrays, padded to the largest variant) | 715 MB | 715 MB | 715 MB |
| near meshes (vertices, indices) and their BC7 materials | 773 MB | 773 MB | 773 MB |
| plant records for the march and the shadow trace (24 + 4 bytes a plant) | 32 MB | 117 MB | 451 MB |
| shadow grid (8 m cells, references, tops) | 27 MB | 103 MB | 412 MB |
| far-field records (8 bytes) and its per-pixel buffers | 21 MB | 36 MB | 98 MB |
| canopy maps (stand density; height maps small when unused) | 18 MB | 18 MB | 18 MB |
| terrain data for the lighting pass, far mask | 78 MB | 78 MB | 78 MB |
| G-buffer, depth copy, temporal history (1920 x 1080) | 130 MB | 130 MB | 130 MB |
| **total** | **about 1.8 GB** | **about 2.0 GB** | **about 2.7 GB** |

(The meshes measure 773 MB here against the 590 MB `near` reported: it counts the vertex and
index buffers and the BC7 textures as uploaded; the reason for the difference was not looked into.
With the first defaults the canopy height maps added 217 / 867 / 867 MB.) The largest single
bindings at 16 M are the plant records (386 MB) and the grid's reference list (297 MB): over
WebGPU's default 128 MiB binding limit, under this machine's 2 GiB (`shadows` has the options).

**Download** (the files the page fetches; raw, then compressed losslessly with Python's own
`zlib` level 9 and `lzma` preset 6 as stand-ins: no brotli module is installed here, and none was
fetched):

| files | raw | zlib-9 | lzma-6 |
|---|---|---|---|
| atlases (8) | 294 MB | 66 MB | 61 MB |
| near meshes `near_NN.bin` (8) | 625 MB | 340 MB | 194 MB |
| mesh textures `tex_*.bin` (BC7) | 148 MB | 114 MB | 97 MB |
| terrain | 46 MB | 19 MB | 14 MB |
| scene 4m / 16m | 118 / 404 MB | 104 / 366 MB | 88 / 308 MB |
| **total at 4 M / 16 M** | **1.23 / 1.52 GB** | **0.64 / 0.91 GB** | **0.45 / 0.67 GB** |

The near meshes are the largest part and compress worst for their size after the scenes; the
scene files (float positions) barely compress, and the far field's own 8-byte records (20 / 82 MB,
0.11 levels from exact) would be a smaller way to ship the far trees if the export wrote them.
The page builds in WASM after the download: at 16 M about 6 s for the meshes (a synchronous fetch
that blocks the page), 2.8 s the grid, 2.1 s the far records, 1.3 s the march's sort, 1.4 s the
canopy maps.

## What does not match, or was not verified

- **The ground is the harness's stand-in** (above): the largest single structural difference.
  Not ported.
- **Grass and lawn at the floor**: the desktop's lawn layer and blades are not drawn.
- **Mesh shadows come from impostors**: within 50 m the desktop's shadow rays meet the meshes;
  here every tree in the grid is its impostor, the near ones included. The meshes' shadow ray
  starts off the shading normal (the G-buffer keeps no geometric normal); the desktop's starts off
  the geometric one.
- **The march to far handover is exact only up to the far record's quantisation of position and
  yaw**: the march judges a tree's size from its exact position and the record's quantised scale,
  the far field from the quantised position (12.5 cm) and yaw. A tree within about 1e-4 of the
  handover size could be drawn by both bands or neither for a frame. No per-pixel count of double
  coverage was made; the hand rows (0.07 / 0.16 levels) and f11 (0.00) are the evidence that the
  bands are consistent.
- **The far field keeps its own random numbers** (keyed by its record, the desktop's white noise),
  not the plant's number in the pack: it shares no plant with another band, so nothing needs them to
  agree, but it is not the one key the other bands use.
- **The canopy technique has a smaller role than planned**: its far shadows (height map and model)
  were measured worse than tracing the whole forest (f01, f04 to f06, f12, f13), so the default
  traces everything and uses the canopy only for the ground's sky light; its thinning with the
  model filling in is a switch that loses on this benchmark (f15, f16) because the desktop's forest
  scene does not thin.
- **Motion**: the camera path is timed, not compared (no desktop reference for moving frames); the
  temporal pass's behaviour in motion is `near`'s measurement, not re-measured with all bands.
- **The source techniques' own pictures were not re-measured** after their small changes (builders
  made crate-visible, the far field's text constructor, resolve switch and ramp schedule); by
  construction their defaults run the same code.
- `f22` (the small canopy maps) was compared at 16 M only (0.00); at 1 M and 4 M the same code path
  was not re-run.
- One browser (Edge 158, D3D12) on one machine, with other sessions sharing the card through the
  GPU lock. fps includes the browser's 3 to 5 ms round trip and moves from run to run (16 M worst
  station read 61, 64 and 66 fps for the same GPU work).
- Download sizes are with `zlib` / `lzma`, not brotli; GPU memory is from the sizes the technique
  allocates, not read back from the driver.


## How it is put together

`harness/src/techniques/tz_forest.rs` and `forest/` (`shared.wgsl`, `march.wgsl`, `mesh.wgsl`,
`far_gbuf.wgsl`, `light.wgsl`, `near.rs`). Per frame:

| pass | from | what it does here |
|---|---|---|
| (begin) | near's `Temporal` | puts this frame's sub-pixel offset into the `Frame` block's matrix: the harness's terrain, the meshes, the march's boxes and the far field's points are all drawn with it |
| meshes | `near` | the plants within the desktop's mesh distance (50 m, band 12 m, scaled per variant), its reduced levels at `k = 1`, blue-noise leaves; writes the G-buffer. This pass clears the G-buffer |
| march | `march` | every plant the far field does not take, nearest first in four depth slabs, boxes within 192 m and rectangles beyond, with the frame-bounds skip; writes the G-buffer and its hit's depth |
| far tile cull, far depth, far tree | `far` | its own records (8 bytes, 256 m tiles), GPU tile culling, the two atomic passes into a copy of the frame's depth so far (what the meshes and the march hide costs nothing) |
| far gbuffer | `far` | its visibility-buffer resolve, writing the won texel into the G-buffer and its depth |
| light | `shadows` + `canopy` | one full-screen pass: every plant pixel (mesh, marched, far point) and every ground pixel lit once, with the sun's visibility traced through the 2.5D grid (default: over the whole forest; `dist`/`fade` hand over to the canopy height map and its model beyond a distance), and the ground's sky light from the canopy model's gap fraction |
| temporal | `near` | the desktop's TAA while moving; while still, the plain average of the still frames in 32-bit floats |

### The conventions that hold the bands together

- **One G-buffer, one depth.** Every band writes the same four targets (`forest/shared.wgsl`:
  the atlas's albedo texel or a mesh's linear albedo with occlusion, the world normal, the
  visibility texel or a mesh's leaf transmission and flags, and the plant's data word with a kind
  and band tag) into the harness's one reverse-Z depth buffer (1 at the near plane, 0 at
  infinity, `near / distance along the view axis`). The march writes the depth of its hit, the
  far field the depth of its sample, the meshes their rasterised depth: the depth test between
  bands is the desktop's closest hit, and the lighting pass rebuilds every pixel's point from the
  depth and this frame's ray.
- **One sub-pixel offset.** The temporal pass moves the whole picture by its Halton offset
  through the `Frame` matrix. A point at pixel q then appears at q + (j.x, -j.y), so a fragment
  at pixel centre p shows the ray through p + (-j.x, j.y): the march's ray, the far field's sample
  point (its own jitter is off, its sample is the pixel centre of the moved picture) and the
  lighting pass all use that one offset (`ForestU.jit`).
- **The same random numbers per pixel, frame and plant.** `plant_lod_rand(px, plant, channel)` is
  the desktop's `rt.glsl lodRand` with the frame number of the `Frame` block and the plant's
  number in the pack's order. The mesh pass and the march decide the mesh <-> impostor dissolve
  with channel 1 of the same number, so in the band each pixel shows exactly one of the two
  copies of a plant. The march's draw-distance dissolve is channel 3, its coverage threshold the
  desktop's seed formula with the same plant number. The far field keeps its own per-(pixel,
  frame, tree) numbers (`noise:white`, the desktop's white noise), keyed by its record: it
  shares no plant with another band, so no number has to agree across that handover.
- **No band drawn twice, none dropped.** Between the march and the far field the handover is
  deterministic per tree, not random: the march leaves a tree to the far field exactly when the
  far field's own test (`in_far_field`: crown frame width under 2 px, each tree at its own size
  within +-25% from its tint seed) is true, judged from the scale the far record holds
  (`far_scale`), so both sides decide each tree alike. Variants the far field never has (hazel,
  heather, grass) stay the march's until their draw distance. Between the meshes and the march the
  dissolve above. The far field's depth pass starts from the depth the meshes and the march left,
  so where they drew, its samples lose.
- **Shadows on every band.** The march, the far points and the meshes were each built unshadowed.
  Here they are lit in one pass that has the sun's visibility for every pixel: for impostor texels
  (marched or far) from the desktop's impostor shadow origin (`p + L (0.05 + t 2e-4)`), for mesh
  pixels from the desktop's triangle-hit origin (off the surface on the sun's side), for the
  ground from env.wgsl's normal. The visibility is `shadows`' traced march of every tree along the
  ray, the tree's own crown included (the desktop's impostor hit uses mask 0xFF), over the whole
  forest by default; with `dist`/`fade` it fades linearly to `canopy`'s value between the two
  distances (the first default was 2 and 3 km; measured worse, rows f01, f05, f06, f12).
- **One temporal pass.** The march's own frame average, the far field's `acc`, and the shadow
  history of `shadows` are all off; `near`'s temporal pass is the only accumulation.

### What was removed from each technique

- `march`: its stand-in far field (`far:2`), its accumulation, its own jitter, the 4 px handover
  (it now marches down to the far field's 2 px: see the hand rows for 4 px).
- `far`: its stand-in for the nearer band (`mid`), its accumulation and own jitter, its lit resolve
  (`skip_resolve`: the forest resolves into the G-buffer instead).
- `shadows`: its G-buffer of the baseline's quads and the camera-march re-estimate of where a plant
  pixel's texel is (the march now writes the real hit), its shadow history, its BVH / CSM / GPU
  build options (the CPU-built grid over the forest's own plant records is used).
- `canopy`: its draw of the trees (the baseline's quads into its G-buffer); thinning is a switch.
- `near`: its impostor draw (the march draws the impostor copy), alpha to coverage, the occlusion
  measurement.

No shared harness file was changed. The source techniques gained only crate-visible builders
(`ts_shadows` grid module, `tm_march::frame_bounds`, `t5_canopy`'s table and height-map helpers),
a far-field constructor from text with a resolve switch (`Far::with_text`, `skip_resolve`), and a
third far thinning schedule (`sched:ramp`); their own pictures are unchanged.
