# Results: the near field and the temporal pass (technique `near`)

Real tree meshes near the camera, handed over to impostors the way the desktop does it, leaves
whose transparency needs no sorting, and a temporal pass that makes the picture hold still. All
at 1920x1080 on this machine's RTX 5080, Edge 158, pack `temperate8`, measured as
[README.md](README.md) says, every timed run and capture under the GPU lock. The run files
(`results.json`, `compare/compare.json`, `near.json`) are kept in [results-near/](results-near/).

- **Code:** `harness/src/techniques/t5_near.rs` and `t5_near.wgsl` (the technique),
  `harness/src/techniques/near/temporal.rs` and `temporal.wgsl` (the temporal pass, usable by any
  technique), `near/data.rs` (loading), `near/msaa.wgsl`, `near/bluenoise64.bin`.
  `tools/near_lods.py` builds the reduced meshes; `harness/www/near.html`, `near.js` and
  `tools/near_bench.py` make the measurements the benchmark protocol does not (convergence,
  pops, shimmer, visibility).
- **No shared file was changed.** The technique fetches the files it needs beyond the harness's
  pack itself (a synchronous request in `near/data.rs`, since `Technique::create` is synchronous),
  and its switches are URL parameters: `?technique=near&leaf=hashed&k=2`, or
  `run_bench.py --technique "near&leaf=hashed"`. The temporal pass needs no harness hook: it puts
  its sub-pixel jitter into the `Frame` uniform's matrix before the frame is submitted (the
  harness's terrain, already recorded, is drawn with it too) and leaves its result in the HDR
  target. See "For other sessions" below.

## How to get the files and run it

```powershell
cd web
python tools\near_lods.py --pack <a temperate8 pack> --out packs\temperate8 --link   # ~1 min, CPU; --link hard-links the rest of the pack
$env:SI_WEB_PACKS = "$PWD\packs"
python tools\build.py
python tools\run_bench.py --technique near --scene 1m
python tools\near_bench.py --run near_converge --test converge --args "stop=60&frames=64"
```

`near_lods.py` needs the pack's mesh files and, for the translucency statistics,
`SI_WEB_STAGE` (the species' source textures). The pack must have had `si_web_export textures`
run (mesh materials). The reduced meshes are 600 MB on disk (`near_NN.bin`) and 590 MB of GPU
memory with their textures, on top of the 715 MB of atlases.

## The table

Columns as the README says. **GPU ms**: worst station median / path 95th percentile.
**fps**: worst station / path. **Picture difference**: mean absolute difference from the desktop
reference in 8-bit levels over the stations run (SSIM in brackets). Rows run on two stations
(floor, canopy) compare with the default's 46.06 on the same two stations (`near_1m`, the same
build), not with the six-station figures. Leaf, `k`, culling and draw rows were run before the
fix to the coarse levels' card colour (experiment 22); it changes only cards, which near views
barely use (the default's floor and canopy moved by 0.3 levels).

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| near2_1m | near | 1m | 1920x1080 | 6.79 / 10.50 | 116 / 263 | 31.32 (0.51) | **The default.** Meshes within the desktop's 50 m (band 12 m, scaled per variant), levels at `k=1`, blue-noise leaf thresholds, the desktop's per-pixel dissolve, temporal pass. Floor: 147 plants, 54 M triangles, 57 draws; meshes 5.33 ms, impostors 0.87, temporal 0.13. Baseline 33.41 on the same stations: floor 67.3 -> 56.1, canopy 38.2 -> 36.7, the rest unchanged (no plant within reach). No shadows (the largest remaining difference, as for the baseline). |
| near2_4m | near | 4m | 1920x1080 | 7.15 / 14.20 | 110 / 182 | 29.69 (0.48) | Default. Floor 31 M triangles, meshes 4.14 ms, impostors 2.55. Baseline 31.12; floor 49.1 -> 40.5. Path p95 is the frames on the forest floor (meshes) on top of 3 ms of impostors. |
| near2_16m | near | 16m | 1920x1080 | 13.80 / 17.36 | 64 / 87 | 35.11 (0.46) | Default. Impostors (the baseline's draw of every plant) are 8.2 to 10.7 ms of it; meshes 3.8 to 5.0 ms. **Over 60 fps at every station, but the path's 95th percentile (17.4 ms GPU) is over the 16.7 ms frame.** The far field's cost belongs to the other sessions; the near field's 5 ms has to fit with it. |
| near_imp_1m | near (`lod=0`) | 1m | 1920x1080 | 1.91 / - | 263 / - | 33.52 (0.48) | Control: the same technique with no meshes (impostors only, temporal pass on). Floor 1.68 ms. The meshes cost 5.1 ms at floor and 2.2 at canopy and buy 11.6 and 1.6 levels there. |
| near_k05_1m | near (`k=0.5`) | 1m | 1920x1080 | 11.16 / - | 76 / - | 45.58 (0.45) | Finer levels: a merge grid of at most half a pixel. 135 M triangles at floor, meshes 9.9 ms. 0.5 levels closer to the desktop than `k=1`; against `k=1`'s own captures 6.1 levels at floor (1.9 in tone): **the levels at `k=1` are not invisible.** Kept `k=1` as the default for cost; the difference is listed below. |
| near2_k2_1m | near (`k=2`) | 1m | 1920x1080 | 5.02 / - | 147 / - | 47.22 (0.40) | Coarser: 15 M triangles, meshes 3.7 ms. Against `k=1`: 11.5 levels at floor (SSIM 0.81), 3.6 at canopy. **A loser**: it changes the picture. |
| near_k4_1m | near (`k=4`) | 1m | 1920x1080 | 4.48 / - | 164 / - | 48.51 (0.38) | 5.6 M triangles, meshes 3.1 ms; further from the desktop. Loser. The cost does not fall with the triangles below ~15 M: the fragment work of leaf cards stays. |
| near_nocull_1m | near (`cull=0`) | 1m | 1920x1080 | 17.02 / - | 53 / - | 46.06 (0.44) | No frustum culling of plants and parts: 459 plants, 111 k parts, 286 M triangles, 15.7 ms. Picture identical to culled (difference 0.000). **Culling per part is worth 10.4 ms at floor.** |
| near_direct_1m | near (`indirect=0`) | 1m | 1920x1080 | 6.58 / - | 115 / - | 46.06 (0.44) | The same draws as direct draws. Identical picture (0.000), same cost within noise (6.58 vs 6.60). Indirect draws are kept for the day a compute pass fills them; at 57 draws they save nothing. |
| near_leaf_test_1m | near (`leaf=test`) | 1m | 1920x1080 | 6.29 / - | 123 / - | 47.00 (0.42) | Alpha test at a half (mesh cards and impostor coverage). Cheapest (0.3 ms less). 0.9 levels further from the desktop; the far forest thins (2.1 levels in tone at the ridge, experiment 21). Sharp but aliased when moving (experiment 20). |
| near_leaf_a2c_1m | near (`leaf=a2c`) | 1m | 1920x1080 | 10.69 / - | 79 / - | 47.63 (0.42) | Alpha to coverage, 4x multisampled mesh pass (impostors stay an alpha test). Meshes 9.4 ms (+4 ms: the multisampled targets, the copy in and the depth resolve out). Best while moving (experiment 20). Loser on cost. |
| near_leaf_hashed_1m | near (`leaf=hashed`) | 1m | 1920x1080 | 6.72 / - | 116 / - | 46.53 (0.43) | Hashed alpha testing (Wyman and McGuire 2017), threshold fixed to the surface and shifted every frame. Same cost as blue. Converges to the plain average (experiment 19). |
| near_1m | near (default, `leaf=blue`) | 1m | 1920x1080 | 6.60 / 10.32 | 116 / 250 | 31.21 (0.51) | The default before the card fix (all six stations): floor + canopy 46.06. Blue-noise thresholds (a 64 x 64 void-and-cluster tile, shifted by the golden ratio every frame). The default because it is the closest to the desktop's converged picture among the cheap modes, and the far forest's coverage is exact on average (experiment 21). |
| near_leaf_white_1m | near (`leaf=white`) | 1m | 1920x1080 | 6.54 / - | 118 / - | 46.07 (0.44) | White noise per pixel and frame (the desktop's own threshold). Same converged picture as blue (0.01 apart), more noise per frame. |
| near_notaa_1m | near (`taa=0`) | 1m | 1920x1080 | 6.44 / - | 119 / - | 47.56 (0.36) | No temporal pass: one noisy sample per pixel, as the harness shows a frame. The pass costs 0.13 ms and buys 1.5 levels and 0.08 of SSIM against the desktop's accumulated picture. |
| near_first | near | 1m | 1920x1080 | 6.63 / - | 116 / - | 50.25 (0.43) | The first build: the leaves' translucency mean taken from a resized texture (Pillow weights colour by alpha when it shrinks RGBA): beech came out 0.00 instead of the desktop's 0.77, birch 0.17 instead of 0.41. Fixed (`near_lods.py nt_mean_blue`, now as `textures.rs stats` does it); the desktop's log of the same numbers agrees. Loser. |

### Measurements that are not station benchmarks

These ran with `tools/near_bench.py` (pictures read back from the GPU as 16-bit floats, or
captured as shown), under the GPU lock, untimed. Each is an experiment of its own.

| # | name | what | result |
|---|---|---|---|
| 17 | near_converge_1m | **The temporal pass against the plain average.** Fly 40 frames of the path, stop at path frame 60, stand 64 frames. After n still frames, compare what the pass shows (HDR, before tonemap) with the unfiltered average of the n frames as drawn (summed in 64-bit floats in the page). | From 17 still frames on: **mean 0.013, largest 0.068 levels** after the tonemap (linear: mean 5e-5, largest 0.03 on radiance up to 70 at the sun). That is the 16-bit target's rounding: the average is kept in 32-bit floats, and the picture shown is it. Before frame 17 the pass fades out the history the camera stopped with, by design (n = 1: 15.1 levels, 9: 5.5, 16: 0.6). The default `fade_frames` is 16. |
| 18 | near_converge_white | The same with every leaf stochastic: white-noise and hashed thresholds, stop at path frame 200. | Both: mean 0.016, largest 0.068 levels from 17 frames on. A fully stochastic picture converges to its plain average just as well. |
| 19 | near_band (floor) | **The handover, with nothing else moving.** The camera stands at floor; the mesh distance sweeps from 25 to 75 m over 240 frames, so every plant from 25 to 90 m crosses the band. Per frame: the difference from the frame before, and the same after shrinking both 16x16 (what a pop changes and noise does not). No temporal pass, so the raw frames are judged. | Hard switch (`dissolve=hard`): largest 16x16 block changes by up to **161 levels** in one frame (a tree jumps), median 21.5. Desktop dissolve per pixel and frame: largest **27 levels**, median 19.8: the handover is lost in the frame's own noise. Per pixel, fixed (`dissolve=still`): 29 / 19.6. With the temporal pass on: largest block 0.84 levels in the whole sweep. **No pop.** |
| 19b | near_band_canopy | The same from the canopy station. | Hard: 93.7 levels largest block; dissolve: 18.4 (median 12.0). |
| 20 | near_shimmer | **Shimmer while the camera moves.** A pan of 0.05 degrees per frame for 160 frames at floor, then 48 frames held: the last moving frame against the held (converged) picture of the same camera, and frame-to-frame differences. | Last moving frame against held, levels: alpha test without TAA 1.1 (sharp, nothing accumulated, aliased), alpha test + TAA 15.3, **alpha to coverage + TAA 10.6**, hashed 18.0, blue 18.0, white 18.9, blue without history clip 18.1. Frame to frame (the move's own change included): alpha test without TAA 36.4, with TAA 19.3, a2c 16.2, hashed 19.6, blue 19.9, white 20.1. The temporal pass halves the frame-to-frame change; the stochastic modes leave more noise in a moving picture than a2c. Not measured: shimmer apart from the move itself (the metric mixes the two). |
| 20b | near_handover | A dolly of 8 cm a frame from floor for 300 frames, both dissolve modes, with and without TAA. | Not usable for pops: half the picture changes every frame (the grass at the feet), 42 levels frame to frame, which buries any pop. Replaced by 19. Loser (as a measurement). |
| 21 | thin2_mesh_* vs thin_imp | **Thinning of foliage at distance.** The canopy and ridge stations with every plant within 300 m as a mesh (`lod=250`), against impostors only, per leaf mode (16x shrunk "tone" difference, levels). | Canopy, meshes against impostors: 11.6 (blue), 12.0 (test), 12.4 (a2c), 11.9 (hashed): **the same for every leaf mode**, so the reduced meshes do not thin with distance by leaf mode; the gap is the meshes' brighter crowns (no self-shadow, below). Ridge (few meshes in reach: the impostors' coverage rule alone): blue 0.23, hashed 0.40, white 0.39, **alpha test at a half 2.1**: a fixed cutoff thins the far forest; stochastic thresholds keep its coverage. |
| 22 | thin_mesh_* (first) | The same before the card colour fix: a card took its colour from an affine fit of texture coordinates over its twig. | Pine (whose leaf texture has no alpha and is mostly brown twig around the needles) turned orange-brown as cards. Fixed: a card shows the texture at one point of its own twig's surface, chosen by area. Loser. |
| 23 | near_occl_1m, near_occl_4m | **Is occlusion or cluster culling worth it?** Every part drawn, drawn again into an image of part numbers against the finished depth, and the numbers counted (`occl=1`). | 1m floor: 24.0 k parts, 54.2 M triangles; parts that show at least one pixel: 16.0 k with 39.2 M (72%). Canopy 9.0 k of 11.6 k, 25.7 of 31.8 M (81%). 4m floor 26.5 of 31.3 M (85%); canopy 10.0 of 15.5 M (65%). **A perfect occlusion test per part would remove 15 to 35% of the triangles, about 1.4 ms at floor at best; a real one (a depth pyramid) removes less. Not built.** Occlusion queries would be the usual tool; this wgpu's WebGPU backend rejects them ("occlusionQuerySet is not set"), hence the image. |
| 24 | levels | Triangles a tree is, by level (`near_lods.py`): full detail, then merge grids of 1, 2, 4, 8, 16, 32, 64, 128 mm. | Oak 17.0 M placed -> 12.6 / 8.5 / 5.1 / 2.7 / 1.1 M / 290 k / 89 k / 28 k. Birch 120 M -> 61.9 / 28.8 / 12.2 / 6.3 / 2.8 M / 584 k / 157 k / 53 k. Spruce 82 M: the grid does nothing until 2 mm (needles are 1 mm), then 36 / 12.9 / 2.7 M / 846 k / 247 k / 138 k. The desktop draws all 3 to 120 M per tree; at 1080 rows and `k=1` a tree at 15 m uses the 4 to 8 mm levels. |

## The GPU cost at the six stations (the default, `near2_*`)

GPU ms, median of 120 frames; in brackets the meshes' pass and the mesh triangles drawn.

| station | 1m | 4m | 16m |
|---|---|---|---|
| floor | 6.79 (5.33 ms, 54.2 M) | 7.15 (4.14 ms, 31.3 M) | 13.80 (4.96 ms, 50.1 M) |
| canopy | 3.86 (2.05 ms, 31.8 M) | 4.62 (1.66 ms, 15.5 M) | 12.76 (3.83 ms, 56.9 M) |
| ridge | 1.70 (none) | 2.99 (none) | 8.69 (none) |
| aerial | 1.91 (none) | 4.01 (none) | 10.22 (none) |
| high | 1.85 (none) | 3.91 (none) | 11.27 (none) |
| far | 0.87 (none) | 2.64 (none) | 8.51 (none) |
| path median / p95 / max | 1.57 / 10.46 / 17.06 | 3.34 / 14.17 / 16.83 | 9.53 / 17.35 / 19.56 |

(The plants near floor and canopy differ between scenes: each scene's forest is grown to its own
radius and the start clearing's neighbours differ.) The temporal pass is 0.11 to 0.14 ms
everywhere. CPU time per frame is 0.1 to 0.3 ms; finding the near plants and their parts' levels
(`gather`) is 0.5 ms mean, 1.2 ms worst, done only when the camera moves.

## Cluster or meshlet culling: is it worth it?

Not now. Each placed branch (a "part", 2,000 triangles on average at floor) is already culled
against the frustum on the CPU, and that is the big win (17.0 -> 6.6 ms at floor). What is left
is mostly visible: 72 to 85% of the triangles drawn belong to parts that show (experiment 23),
so occlusion culling per part could save at most ~1.4 ms at floor. Meshlets of 64 to 128
triangles inside a part might find more to cull (a part's own far side); that was not measured.
The cost does not follow the triangle count down either: `k=4` draws a tenth of `k=1`'s
triangles for 60% of its mesh time (3.1 against 5.3 ms, experiment `k4`), because the leaf cards' fragments remain.

## For other sessions: the temporal pass

`near/temporal.rs` works for any technique, with no change to the harness:

```rust
use super::t5_near::temporal::Temporal;                // (it is a public module of t5_near)
let mut t = Temporal::new(ctx);                        // in create
t.begin(ctx, frame);                                   // first thing in render: jitters the Frame matrix
// ... draw into ctx.targets.hdr_view / depth_view, taking random numbers from frame.counters.x ...
t.resolve(ctx, frame, enc);                            // last: leaves the result in the HDR target
```

- Moving: the desktop's `taa.comp` (32 Halton jitter points, reprojection from depth and the
  previous view matrix, distance check, Catmull-Rom history, YCoCg clip at 1.25 sigma, 10%
  blend). Still: an unweighted running average in 32-bit floats, shown exactly after
  `fade_frames` (16) frames. Same resolution in and out: nothing is rendered small or scaled.
- It needs depth for every pixel the technique draws (reprojection); a technique that writes
  no depth gets no history where it draws (it shows its current frame there).
- Stochastic techniques must vary their noise with the frame number (`frame.counters.x`), and
  should keep the noise per pixel independent from frame to frame for the average to converge
  to the expectation.

## What does not match the desktop, or was not verified

- **No sun shadows.** Meshes and impostors are unshadowed, as the baseline; the floor station is
  still 56 levels from the desktop (the baseline 67). The desktop traces every tree's shadow on
  every other one and on itself. Without it, a mesh crown's inner leaves are fully sunlit, and
  meshes are brighter than their impostors (11.6 levels in tone at the canopy with everything
  within 300 m a mesh, experiment 21): at the 50 m handover that is a soft brightness step across
  the band, not a pop (experiment 19), but it is a mismatch. It should shrink when the shadows
  session's shadows are used for meshes as well.
- **Ambient occlusion is the impostor bake's**, not traced: a mesh takes the occlusion its own
  impostor atlas holds at that point (one view, a level and a half coarser than the pixel). In
  the occlusion debug view (4) this is 22 levels from the desktop at floor and canopy (the
  desktop's traced occlusion darkens leaves deep in the crowns much more); albedo (view 3) is 4.2
  and diffuse light (view 10) 2.7 levels from the desktop at the same stations.
- **The levels of detail are mine**, built by `near_lods.py` (vertex merging per leaf, cards for
  what merging loses, stochastic thinning of cards with area kept). The desktop draws every
  modelled triangle. At `k=1` they still differ from finer levels by 6.1 levels at floor
  (against `k=0.5`, which costs 11.2 ms): the default trades that for cost, which the user's
  rule says needs saying. The full-detail level was not drawn at the stations (up to 120 M
  triangles a tree).
- **The level is chosen per part, not per pixel**, with no blend between levels: a part switches
  level from one frame to the next as the camera moves. Not measured separately; the dolly
  measurement (20b) could not separate it from the move.
- **Leaf transparency**: the desktop's meshes are opaque except grass cards; here a reduced leaf
  card has a cover under one. The cover is the piece's area over the card's area, so the mean
  coverage is kept, but the shape inside the card is not the leaf's.
- **Grass blades near the camera**: the desktop places real lawn blades and a lawn layer in the
  terrain shader (`lawn.glsl`); the harness has neither. Grass patches here are the pack's
  `Wild_Grass` plant only.
- **Impostor shading is the baseline's** (three frames blended, two parallax steps), not the
  desktop's depth march; the dissolve against it is the desktop's (the same channel, `lodRand`
  channel 1, same smoothstep band). The hash is not bit-identical to the desktop's (it takes the
  pixel, frame and plant number; the desktop's tree number is its own record index).
- **Thinning at distance by leaf mode** was measured only through tone differences at two
  stations, not as a coverage measurement along a sweep of distances.
- **Shimmer** was measured as the difference of a moving frame from its own converged picture and
  as frame-to-frame change during a pan; neither isolates shimmer from the motion itself.
- **Alpha to coverage** multisamples only the meshes; impostors stay alpha-tested in that mode.
- Only Edge 158 on this machine. GPU memory: +590 MB (meshes and BC7 textures), not checked
  against a limit on other devices. The technique fetches 600 MB of mesh files at start (5 s
  here, synchronously, blocking the page).
- The 16-million-tree path's 95th percentile is 17.4 ms of GPU, over a 60 fps frame; most of it
  is the impostor draw of every plant, which other sessions are replacing.
