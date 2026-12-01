# Results: the desktop's march, rasterised (technique `march`)

The middle distance of the forest drawn as the desktop draws it: each plant's box (or a
rectangle around it) is rasterised, and the fragment shader runs a WGSL port of the desktop's
parallax octahedral march (`shaders/impostor.rint`, primary rays). It uses the same box clip and
picks one frame by chance from the three around the ray, with weights to the fourth power. It
takes the same 6 to 40 steps, keeps the 0.12 R shell and refines each crossing with six halvings.
Coverage is decided by chance once per crossing, and the atlas level comes from the ray's
footprint with the desktop's -0.75 bias. The random numbers are seeded per pixel, frame and plant
by the same formulas. The hit writes its own depth, so the depth test finds the nearest hit of all
boxes, as the ray tracer's closest hit does. While the camera is still the frames are averaged,
as the desktop averages them.

Files: `harness/src/techniques/tm_march.rs`, `tm_march.wgsl`, `tm_march_acc.wgsl`;
`tools/march_run.py` (one experiment), `march_reference.py` (desktop pictures for a like-for-like
comparison: impostors only, debug views, no DLSS, a chosen frame count), `march_compare.py`,
`march_opaque.py` and `march_sky.py` (comparisons restricted to the plants). Each run's
`results.json` and comparison files are in `march-runs/<run>/`. No shared file was changed.

Options ride in the address, `&mo=key:value,...` (`Config` in `tm_march.rs`). The recommended
setting is the default plus a hand-over, `mo=skip:1,slabs:4,px:4,far:2`. The defaults are
`proxy:auto` (boxes within 192 m, rectangles beyond) and nearest-first order.

All at 1920x1080 on the RTX 5080, Edge 158, pack `temperate8`. Columns as in `RESULTS.md`:
GPU ms = worst station / path p95; fps = worst station / path; picture difference = against the
desktop reference of the scene (SSIM in brackets). The `against` figure in the notes compares a
run with another run's captures, where the expected difference is zero.

## The experiments

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| t_first | march | 1m | 1920x1080 | 4.99 / - | 143 / - | 38.3 (0.46) | First light: boxes, all eight variants, canopy station only. Ran first time. The picture is the desktop's forest, unshadowed. |
| m02_all_box_4m | march | 4m | 1920x1080 | 10.73 / - | 76 / - | 30.3 (0.48) | **The faithful port.** Every plant in view (1.3 to 2.4 M) as a box, marched, depth written, nearest first. The whole-picture difference is the missing shadows, near meshes and stand-in ground (baseline 31.1). Primary visibility is checked below. |
| m03_quad_4m | march | 4m | 1920x1080 | 73.93 / - | 13 / - | 30.3 (0.48) | **Loses.** Camera-facing rectangles for every plant: same picture (0.00 against m02) but a near tree's rectangle covers much of the screen (canopy 73.6 ms). Far stations are cheaper than boxes (ridge 5.7 against 9.0 ms): fewer vertices. |
| m04_count_4m | march | 4m | 1920x1080 | (counting) | - | - | Counters, boxes: 9 to 33 M fragments per frame, nearly all inside their box. One in five marched fragments hits. 10.5 depth reads and 8.1 steps per marched fragment. Not timed (atomics). |
| m05_skip_4m | march | 4m | 1920x1080 | 10.09 / - | 83 / - | 30.3 (0.48) | Skip the march samples outside the box that holds everything the frame has at that level (bounds per variant, level and frame, decoded from the BC5 atlas on load in 0.2 s). The same samples are tested inside, so the hit is unchanged: **0.00 against m02.** 6% faster. |
| m06_slabs4_4m | march | 4m | 1920x1080 | 10.68 / - | 77 / - | 30.3 (0.48) | Four groups of draws by distance; before each, the depth is copied and a fragment whose box entry is already behind it is discarded before marching. 0.00 against m02. Floor 8.7 → 3.7 ms, canopy 8.2 → 4.5; no gain where little is hidden (high). |
| m07_skip_slabs4_4m | march | 4m | 1920x1080 | 10.48 / - | 80 / - | 30.3 (0.48) | Both. 0.00 against m02. |
| m08_auto_4m | march | 4m | 1920x1080 | 8.12 / - | 81 / - | 30.3 (0.48) | Boxes for the cells within 192 m, rectangles beyond (`proxy:auto`). 0.00 against m02. Best of both: worst station 10.7 → 8.1 ms. |
| m09_auto_slabs4_4m | march | 4m | 1920x1080 | 7.57 / - | 83 / - | 30.3 (0.48) | Hybrid proxies with four slabs. 0.00 against m02. **The reference for the cost experiments.** Floor 2.6, canopy 3.6, high 7.0 ms of march. |
| m10_auto_slabs8_skip_4m | march | 4m | 1920x1080 | 7.81 / - | 102 / - | 30.3 (0.48) | **Loses.** Eight slabs: no better than four (more copies and passes, little more hidden). 0.00 against m02. |
| m11_auto_slabs4_16m | march | 16m | 1920x1080 | 17.07 / - | 51 / - | 36.0 (0.43) | Every plant marched at 16 M: 4.9 to 6.9 M plants in view, high station 16.6 ms of march. **Too slow without a hand-over:** most are under a few pixels. |
| m12_auto_slabs4_path_4m | march | 4m | 1920x1080 | 3.33 / 7.53 | 182 / 119 | (path only) | The camera path with every plant marched. No picture difference: the path has no reference. |
| h01_px2_far2_4m | march | 4m | 1920x1080 | 5.47 / - | 122 / - | 30.3 (0.48) | Hand-over at 2 px of crown: smaller plants go to the stand-in (below). **0.05 against the full march (m09)**. |
| h02_px4_far2_4m | march | 4m | 1920x1080 | 4.63 / - | 152 / - | 30.3 (0.47) | **Recommended.** Hand-over at 4 px: 0.10 against m09. 2,600 to 406,000 plants marched (high: 2,600). |
| h03_px8_far2_4m | march | 4m | 1920x1080 | 3.79 / - | 172 / - | 30.4 (0.47) | Hand-over at 8 px: 0.15 against m09. 0 to 231,000 marched. |
| h04_px16_far2_4m | march | 4m | 1920x1080 | 3.64 / - | 182 / - | 30.4 (0.47) | Hand-over at 16 px: 0.28 against m09; ridge 0.60. Little more time saved than at 8 px. |
| h05_px8_far1_4m | march | 4m | 1920x1080 | 3.88 / - | 175 / - | 30.3 (0.48) | Hand-over at 8 px to a flat stand-in (no parallax step): 0.27 against m09, almost twice h03's 0.15 for no saving. |
| h06_px8_far2_band_4m | march | 4m | 1920x1080 | 4.16 / - | 167 / - | 30.4 (0.47) | Hand-over at 8 px dissolved by chance per pixel over ±25%: 0.15 against m09, the same as the hard switch, and slower. **Loses:** with averaged frames a hard switch shows no seam to dissolve. |
| m13_px4_16m | march | 16m | 1920x1080 | 7.84 / - | 100 / - | 36.0 (0.43) | 4 px hand-over at 16 M. **March 0.01 to 3.2 ms per station, the same as at 4 M**; the rest (3.7 to 6.1 ms) is the stand-in drawing millions of far plants as quads, the far field's job. |
| m14_px4_path_4m | march | 4m | 1920x1080 | 4.42 / 4.64 | 154 / 175 | (path) | Recommended setting, all stations and the path, 4 M. |
| m14_px4_path_16m | march | 16m | 1920x1080 | 6.51 / 8.26 | 119 / 108 | (path) | Recommended setting, high station and the path, 16 M (stand-in far field included). |
| m15_backfront_4m | march | 4m | 1920x1080 | 7.53 / - | 103 / - | 30.3 (0.48) | Farthest first (with slabs): 0.00 against m09 (the depth test resolves any order), floor 2.6 → 4.4 ms. **Nearest-first matters near the camera.** |
| m16_nochance_4m | march | 4m | 1920x1080 | 7.50 / - | 105 / - | 30.1 (0.48) | **Rejected:** the heaviest frame and coverage over a half instead of chance: 3.37 against m09. It changes the picture and is no faster. |
| m17_count_skip_4m | march | 4m | 1920x1080 | (counting) | - | - | Counters with the skip, against `m17b` without: depth reads −15 to −17%, march steps −21 to −24% at every station, hits identical. Slabs discard 21 of 33 M box fragments at the floor station, 0.6 of 8.9 M at high. Rectangles make about twice the fragments of boxes (64 M against 33 M at floor). |
| a_alb_4m, a_nrm_4m | march | 4m | 1920x1080 | 7.43 / - | 105 / - | see below | **Like for like.** Albedo (debug 3) and shading normal (debug 2) against the desktop with every plant an impostor (`--views ...,0,N`), no DLSS, 64 frames, no supersampling. |
| b_alb_baseline_4m | baseline | 4m | 1920x1080 | - | - | 8.35 (albedo) | The baseline in the same albedo comparison, for contrast. |

## Primary visibility against the desktop

The harness's ground is a stand-in, so a whole-picture difference mostly measures the ground and
the shadows. Three measures that leave them out (4M scene, all six stations, desktop impostors
only, 64 frames, no DLSS, native resolution):

| measure | march | baseline | desktop against itself (16 vs 64 frames) |
|---|---|---|---|
| albedo, whole picture | 5.73 | 8.35 | 1.50 |
| albedo, plants' pixels (`march_compare`) | 3.40 | 6.34 | 1.90 |
| albedo, opaque crown pixels (`march_opaque`) | **1.24** | - | 1.03 |
| albedo, crowns against the sky, floor / canopy (`march_sky`) | **2.87 / 1.59** | 12.87 / 7.66 | - |
| sky seen through the crowns, floor / canopy | 0.469 / 0.408 (desktop 0.464 / 0.403) | 0.422 / 0.430 | - |
| normals, plants' pixels | 2.92 | - | - |
| normals, opaque crown pixels | **2.00** | - | - |

Over the crowns themselves the march is within the desktop's own frame-to-frame noise in albedo
(1.24 against 1.03). Crowns against the sky, the one background the two renderers share, show the
same outline and let the same share of sky through. Zoomed crops line up texel for texel,
twigs included (`results/a_alb_4m/crop_cmp.png`, not in git). The baseline is two to four times
further off.

**A desktop finding: its still-camera mean drifts darker with the frame count.** Against the
march's mean, whose 150- and 630-frame pictures agree (0.6 levels, no signed shift), the desktop
is darker by 0.2, 0.9, 3.3 and 8.0 levels at 16, 64, 256 and 1024 frames. The shift is the same
in every channel, in the albedo and the normal views, over crowns against the sky. The sky itself
is identical, so the output path is not the cause. Its accumulation (`taa.comp`) is an exact
running mean, `mix(h, cur, 1 / (still + 1))`, kept in an `rgba16f` history. My reading, not
verified: the conversion to half float when the history is stored loses a little at every one of
the N updates, and the loss grows with N. The march accumulates in `rgba32f`. Reported, not fixed:
the desktop is the reference, and comparisons here use its 64-frame pictures, where the drift is
under a level. The committed references (`reference/<pack>/<scene>`) are 64 frames through DLSS
Ray Reconstruction, a different accumulator.

## Cost

Where the time goes (m04, m17): every plant in view sends about 9 to 33 M fragments into its box
per frame at 4 M plants. One marched fragment in five hits; a march takes about 8 steps and 10.5
depth reads (counting the six halvings and the coverage read); the texture reads are the cost.
What cut it without changing a pixel (each 0.00 against the unchanged run):

| step | worst station (ms) | what |
|---|---|---|
| boxes, every plant (m02) | 10.73 | |
| + rectangles beyond 192 m (m08) | 8.12 | far boxes cost vertices; near rectangles cost fragments |
| + four depth slabs, nearest first (m09) | 7.57 | floor 8.7 → 2.6 ms |
| + skipping samples outside the frame's bounds | 7.43 (a_alb run) | −15% reads, −22% steps |
| + hand-over at 4 px (h02, m14) | **4.63** at 4 M; march ≤ 3.2 ms at 16 M (m13) | the march stops where a crown is under 4 px |

Tried and lost: rectangles everywhere (m03), eight slabs (m10), a dissolve band (h06), the
heaviest frame instead of chance (m16, changes the picture). Not tried: conservative depth
(`frag_depth` with `greater` is not shipped in Chrome or Edge), cone maps (an extra atlas channel;
the skip already removes the empty samples), convex hulls and slabs as proxies (the box is already
within 1.3x of the rectangle's fragment count near the camera, and slabs of depth cut the hidden
fragments instead).

**GPU cost of the march itself, recommended setting (4 px hand-over):** 0.01 to 2.9 ms per
station at 4 M (worst whole frame 4.63 ms with the stand-in far field, path p95 4.64 ms), and
0.01 to 3.2 ms at 16 M (worst whole frame 7.84 ms, path p95 8.26 ms, most of it the stand-in far
field). The march's share does not grow with the tree count: it marches only the 100,000 to
400,000 plants over 4 px, whatever the size of the forest.

## Hand-over

How far the march is worth running: the picture difference to the full march falls from 0.28
(16 px) to 0.15 (8 px), 0.10 (4 px) and 0.05 (2 px). The time saved is 2.9 ms going from marching
everything to 4 px, and 0.8 ms more from 4 to 8 px. All of these are far under the desktop's own
noise of 1 to 2 levels, measured against a stand-in that is one atlas frame with one step of
parallax, chosen by the same random number as the march. A flat stand-in (no parallax step)
doubles the difference (h05, 0.27 at 8 px).

**Recommendation: march every plant whose crown is at least 4 px on screen.** Below that, a
representation that reads the same atlas frame (one texel and one parallax step, 4 or 5 reads)
cannot be told apart. The far field built as points should take over where a crown is about 2 px;
a 2 to 4 px band needs at least the one-frame stand-in, unless the points session shows its own
seam is under a level there. At 1080p, 60 degrees, scale 1, 4 px is:

| variant | crown (m) | march to (4 px) | 8 px | 2 px |
|---|---|---|---|---|
| European beech | 11.9 | 2,780 m | 1,390 m | 5,550 m |
| Norway spruce | 10.1 | 2,360 m | 1,180 m | 4,710 m |
| Baltic pine | 5.4 | 1,270 m | 635 m | 2,540 m |
| silver birch | 5.2 | 1,210 m | 605 m | 2,420 m |
| English oak | 4.3 | 1,010 m | 505 m | 2,020 m |
| common hazel | 3.6 | 840 m (draw distance 650 m) | 420 m | 1,680 m |
| wild grass patch | 3.3 | 760 m (draw distance 286 m) | 380 m | 1,520 m |
| heather | 0.9 | 220 m | 110 m | 440 m |

## What does not match, or was not verified

- **No shadows.** `shade_plant` gets a sun visibility of 1. The whole-picture difference (30.3 at
  4 M, 36.0 at 16 M) is mostly that, plus the near meshes the desktop draws within about 50 m and
  the harness's stand-in ground. Primary visibility only, as asked.
- The desktop accumulation drift (above) is the desktop's. It is measured and not fixed, and its
  cause (half-float rounding) is my reading.
- One variant alone was not compared with the desktop: the desktop cannot draw one of the eight
  variants without growing a different forest. The first run had all eight variants.
- About 1,000 horizon pixels at ridge, aerial and far, roughly 0.05% of the picture: the desktop
  has something dark against the sky where the web has nothing. Probably the terrain's far
  silhouette, not the plants; not checked.
- The like-for-like comparison was made at 4 M plants only, against 64-frame desktop pictures with
  no supersampling. The atlas level bias was checked by moving it a level either way. That changed
  nothing measurable on the opaque crowns, even at `high`, where every tree is already on the
  coarsest level.
- Grass patches and heather are drawn by the march like trees (the desktop does the same as
  impostors); the desktop's mesh band within ~50 m was turned off for the comparison (`lod 0`).
- The desktop's 0-to-6 m mesh fade band (`meshFade` with `--lod 0`) still gives a few very near
  plants a mesh on the desktop; not separated.
- Timings: one browser (Edge 158), one machine, with five other sessions sharing the card (every
  timed run held the GPU lock). Counting runs (atomics) are not timings.
- The stand-in far field (`far:2`) is only there to make hand-over measurements whole. It is not a
  far-field technique: at 16 M it costs 3.7 to 6.1 ms drawing millions of quads.
- The bounds skip uses a margin of one texel and two height levels for the filtered reads.
  0.00 against the unskipped runs at all six stations of 4 M; not proven for other packs.
- With no hand-over (`px:0`) every plant in view is marched, which is fine at 4 M (7.4 ms) and not
  at 16 M (17 ms).
