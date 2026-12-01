# Results: the canopy technique (far forest, far shadows, thinned trees)

Technique `canopy` (`harness/src/techniques/t5_canopy*.rs/.wgsl`, `canopy_go.wgsl`). The study
behind it, the fits and their errors are in [canopy-study/REPORT.md](canopy-study/REPORT.md).
Columns as in [README.md](README.md) ("Recording a result"). 1920x1080, RTX 5080, Edge 158,
pack `temperate8`. Runs with `canopy-study/bench.py` (= `tools/run_bench.py` plus the technique's
switches, `--canopy key-value_...`, and the study's own camera packs).

- **GPU ms**: worst station / camera path p95. **fps**: worst station / path (the page waits for
  the GPU after every frame: see README).
- **picture difference**: `tools/compare.py` against the desktop reference, mean of the stations
  (SSIM). Rows marked *(debug 5)* compare the sun-visibility view against the desktop's own
  sun-visibility view of the study's shadow cameras (0.5, 2 and 8 km from one piece of forest).
- **far bands**: `canopy-study/bands.py`, the picture difference split by the distance of the
  ground behind each pixel, pixel-weighted over the six stations: mean difference / mean |signed
  luminance bias| at 0 to 2 km, 2 to 4.5 km, 4.5 to 12 km. This is where a far-field technique
  shows; the whole-picture number is dominated by things this track does not change (the
  harness's stand-in ground, no near meshes, no anti-aliasing, the sky).
- Default switches of the technique: `shadow-2 thin-2 d0-2500 d1-4500 far-2 lit-4 litk-0.15
  col-1 gnd-1 own-0.1 s0-1200 s1-3000 law-0 hier-1`.

## Picture and cost, benchmark stations

| name | technique | tree count | resolution | GPU ms | fps | picture difference | far bands vs desktop (0-2 / 2-4.5 / 4.5-12 km) | notes |
|---|---|---|---|---|---|---|---|---|
| c00_baseline_1m | baseline | 1m | 1920x1080 | 1.56 / 1.41 | 278 / 303 | 33.41 (0.470) | | the harness's baseline, rerun here as the control |
| c00_baseline_4m | baseline | 4m | 1920x1080 | 3.42 / 3.18 | 192 / 222 | 31.12 (0.44) | 46.0/39.4 · 29.2/26.1 · 22.6/15.7 | no shadows: 16 to 39 levels too bright in every band |
| c01_alloff_1m | canopy | 1m | 1920x1080 | 1.52 / - | 256 / - | 0.30 against c00_baseline_1m | | every switch off: the deferred pass reproduces the baseline's picture (0.30 levels: the G-buffer's half-float normal) |
| c02_default_1m | canopy | 1m | 1920x1080 | 1.61 / - | 278 / - | 20.52 (0.526) | | first working version (before the own-crown offset and the lit fits); kept as the first loser |
| c03_shadow_nothin_4m | canopy | 4m | 1920x1080 | 3.37 / 2.85 | 200 / 250 | 20.72 (0.542) | 28.7/6.6 · 22.0/7.6 · 17.2/4.6 | height-map shadows, every tree drawn: the reference for what the far model should reproduce |
| c15_shadow_nothin_16m | canopy | 16m | 1920x1080 | 6.37 / 5.61 | 120 / 179 | 21.89 (0.471) | 30.3/9.6 · 23.2/8.3 · 18.7/7.9 | the same, 16 million trees drawn: darker than the desktop far out |
| c04_globe_flat_4m | canopy | 4m | 1920x1080 | 2.09 / 1.97 | 286 / 294 | 21.12 (0.523) | 28.7/6.6 · 22.0/6.5 · 20.1/10.5 | the desktop globe's thinning and its flat canopy tint (globe.rchit): 10 to 24 levels too dark at 4 to 8 km |
| c05_globe_go_sparse_4m | canopy | 4m | 1920x1080 | 2.05 / 1.94 | 278 / 294 | 20.84 (0.517) | 28.7/6.6 · 22.3/7.6 · 17.8/5.7 | the globe's thinning, the dropped trees from the geometric-optical model (lone-crown colour table) |
| c06_ramp_go_flatcol_4m | canopy | 4m | 1920x1080 | 1.68 / 1.70 | 286 / 286 | 21.33 (0.508) | 28.6/6.9 · 22.6/8.7 · 21.1/13.2 | model proportions but one flat crown colour: worst fill (to -41 on the ridge against unthinned) |
| c07_ramp_go_dense_4m | canopy | 4m | 1920x1080 | 1.67 / 1.70 | 286 / 286 | 20.85 (0.503) | 28.7/6.4 · 22.6/5.5 · 17.6/5.2 | Li-dense lit share |
| c08_ramp_go_sparse_4m | canopy | 4m | 1920x1080 | 1.65 / 1.91 | 286 / 294 | 20.93 (0.501) | 28.7/6.6 · 22.9/8.2 · 17.9/6.0 | Li-sparse ratio = the atlas table of a lone crown |
| c09_default_4m | canopy | 4m | 1920x1080 | 1.71 / 2.04 | 286 / 286 | 21.11 (0.501) | 28.7/6.4 · 23.7/8.6 · 18.4/6.9 | porous stand term fitted to the desktop's sun-visibility counts (k = 0.39): too dark in the lit picture |
| c10_globe_go_porous_4m | canopy | 4m | 1920x1080 | 2.07 / 2.33 | 278 / 286 | 21.20 (0.508) | 28.7/6.4 · 23.8/8.7 · 18.8/7.5 | the same with the globe's thinning curve |
| c11_ramp15_30_4m | canopy | 4m | 1920x1080 | 1.50 / 1.74 | 286 / 286 | 21.15 (0.491) | 28.7/6.4 · 23.7/7.3 · 18.4/6.9 | trees thinned from 1.5 to 3 km (k = 0.39) |
| c12_ramp40_70_4m | canopy | 4m | 1920x1080 | 2.17 / 2.42 | 256 / 286 | 21.18 (0.514) | 28.7/6.4 · 23.7/8.8 · 18.8/7.6 | thinned from 4 to 7 km (k = 0.39) |
| c16_porous_sparse_shadow_4m | canopy | 4m | 1920x1080 | 1.73 / 2.05 | 286 / 323 | 20.93 (0.501) | | `lit-3` built before the counted table had finished: it carried the Li-sparse stand-in, so it repeats c08. Not a result; c18 is the real one |
| c17_porous015_4m | canopy | 4m | 1920x1080 | 1.72 / 2.03 | 286 / 303 | 20.86 (0.502) | 28.7/6.5 · 22.9/7.1 · **17.4/4.7** | porous stand term, k = 0.15: beyond 4.5 km level with drawing every tree (c03), at half its GPU time |
| c18_counted_opaque_4m | canopy | 4m | 1920x1080 | 1.73 / 1.93 | 256 / 313 | 21.23 (0.500) | 28.7/6.6 · 24.1/13.1 · 18.9/10.0 | the opaque-sphere count (`go_table.py`): wrong direction, worst of the model variants |
| c19_default_4m | canopy | 4m | 1920x1080 | 1.66 / 1.72 | 286 / 323 | 20.93 (0.501) | 28.7/6.6 · 22.9/8.2 · 17.9/6.0 | lone-crown table (lit-1) as default, rebuilt: equal to c08 |
| c13_default_16m | canopy | 16m | 1920x1080 | 1.60 / 1.73 | 313 / 323 | 21.66 (0.443) | 30.3/9.6 · 23.2/8.1 · 17.4/6.2 | k = 0.39 on 16 million: already closer to the desktop than drawing all of them (c15) |
| c20_default_16m | canopy | 16m | 1920x1080 | 1.59 / 1.70 | 286 / 323 | 21.41 (0.445) | 30.2/9.5 · 22.6/8.2 · 16.8/7.0 | lone-crown table on 16 million |
| c21_default_1m | canopy | 1m | 1920x1080 | 1.60 / 1.73 | 286 / 323 | 19.79 (0.535) | 27.7/6.3 · 22.7/10.8 · 17.0/8.6 | lone-crown table on 1 million |
| **c23_final_16m** | canopy | 16m | 1920x1080 | **1.60 / 1.51** | 286 / 286 | 21.34 (0.446) | 30.2/9.5 · 22.5/6.8 · **16.2/3.4** | **the default.** Closer to the desktop than drawing all 16 million (c15: 18.7/7.9) at a quarter of the GPU time |
| **c24_final_1m** | canopy | 1m | 1920x1080 | **1.61 / 1.92** | 286 / 323 | 19.76 (0.535) | 27.7/6.2 · 22.7/9.7 · 16.8/7.7 | the default |
| **c25_final_4m** | canopy | 4m | 1920x1080 | **1.69 / 1.98** | 313 / 323 | 20.86 (0.502) | 28.7/6.5 · 22.9/7.1 · 17.4/4.7 | the default; 0.00 against c17 (same switches, rebuilt) |

## Far shadows against the desktop's sun visibility (debug 5, the study's shadow cameras, 4m forest)

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| s10_noshadow | canopy | 4m | 1920x1080 | 3.59 / - | 175 / - | 107.53 (0.270) *(debug 5)* | no shadows at all |
| s11_binary | canopy | 4m | 1920x1080 | 3.86 / - | 179 / - | 56.60 (0.353) *(debug 5)* | height field, crowns solid: crowns almost black (13 against the desktop's 73) |
| s12_transmit | canopy | 4m | 1920x1080 | 4.01 / - | 167 / - | 40.15 (0.581) *(debug 5)* | crowns let light through (extinction fitted to the atlases' coverage); the ray crosses its own crown: crowns 16 to 33 levels too dark |
| s13_transmit_model | canopy | 4m | 1920x1080 | 4.25 / - | 164 / - | 39.23 (0.506) *(debug 5)* | s12 with the ground's shadow handed to the model beyond 1.2 to 3 km |
| s14_transmit_own | canopy | 4m | 1920x1080 | 4.01 / - | 164 / - | 75.01 (0.427) *(debug 5)* | the ray starts past its whole own crown (as the desktop skips its own instance): far too bright |
| s15_binary_own | canopy | 4m | 1920x1080 | 3.85 / - | 164 / - | 73.47 (0.425) *(debug 5)* | the same, crowns solid |
| s16_own_model | canopy | 4m | 1920x1080 | 4.12 / - | 172 / - | 62.17 (0.395) *(debug 5)* | s14 with the model handover |
| s17_own025 | canopy | 4m | 1920x1080 | 4.06 / - | 167 / - | 44.94 (0.604) *(debug 5)* | a quarter of the crown width past it |
| **s18_own010** | canopy | 4m | 1920x1080 | 4.06 / - | 182 / - | **39.36 (0.618)** *(debug 5)* | **a tenth (default)**: crown sun visibility 77/80/92 against the desktop's 73/83/102 at 0.5/2/8 km, ground 85/160/200 against 87/145/186; tone 12.4. Shading pass 0.5 to 0.6 ms |
| s19_own_model | canopy | 4m | 1920x1080 | 4.18 / - | 164 / - | 39.31 (0.524) *(debug 5)* | s18 with the model handover: no gain |
| s20_own_model_law | canopy | 4m | 1920x1080 | 4.12 / - | 156 / - | 39.01 (0.531) *(debug 5)* | gap law g = 0.1 (nearer linear): no gain |
| s21_flat_walk | canopy | 4m | 1920x1080 | 4.46 / - | 154 / - | 39.34 *(debug 5)*; **0.02 against s18** | every level-0 texel walked instead of the maximum mipmaps: the same picture, shading pass 1.0 to 1.2 ms against 0.5 to 0.6 |

(The station GPU times of the s rows are for the study's own cameras, which look across 8 km of
the 4m forest unthinned, not for the benchmark's.)

## The geometric-optical model against the desktop's flat stands

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| c22_wgsl_stand | canopy | 1m | 1920x1080 | 1.11 / - | 208 / - | proportions, not a picture: sunlit crown 0.053 (worst 0.21), shaded crown 0.059, sunlit ground 0.065 (bias +0.064), shaded ground 0.033 mean error of the pixel share | The WGSL function (`canopy_go.wgsl`, porous lit share, k = 0.15) drawn by the technique's show mode for the 28 views of two flat stands at sun 38 degrees, against brute-force counts from the desktop's LOD and sun-visibility views of the same cameras (`canopy-study/stand_wgsl.py`). The offline counts over all 84 views (3 suns) are in REPORT.md section 3 |

## What these say

- **Shadows are the picture.** The baseline is 16 to 39 levels too bright in every band; the
  canopy height map brings the bias to within 5 to 10 everywhere (c03), for 0.3 to 0.7 ms of
  shading at 1080p, the same at 1, 4 and 16 million trees.
- **The model replaces the far trees without a visible change**, and at 16 million trees beats
  drawing them: with trees thinned away between 2.5 and 4.5 km, the far bands are as close to
  the desktop as drawing every tree on 4m and closer on 16m, at 1.5 to 2.0 ms GPU for the whole
  frame at any count (the baseline: 3.2 ms at 4m, 9.3 ms at 16m; every tree with shadows: 6.4 ms
  at 16m).
- **Not verified**: anything but Edge 158 on this machine; any sun but the pack's (38 degrees)
  in the benchmark pictures (the stand counts cover 20, 38 and 62 degrees); the camera path's
  pictures (timed, not compared). See REPORT.md section 7.
