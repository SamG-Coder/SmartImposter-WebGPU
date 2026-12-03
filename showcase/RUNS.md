# The showcase runs

Made on 2026-12-03 from this repository as committed, to check that the published site is the
renderer the results describe. RTX 5080, Edge 158.0.4370.45, 1920 x 1080, every run under the GPU
lock through `tools/run_bench.py`. The run files are in `runs/`; `make.py` makes this folder's
pictures and clip from them.

| run | what | command |
|---|---|---|
| `show_site_4m` | the built site as served, its compressed pack, 4 million trees | `python tools/run_bench.py --site site --technique forest --scene 4m --run show_site_4m` |
| `show_raw_4m` | the same build on the uncompressed pack (stations only) | `python tools/run_bench.py --packs <pack folder> --technique forest --scene 4m --run show_raw_4m --no-path` |
| `show_site_16m` | the built site, 16 million trees | `... --site site --technique forest --scene 16m --run show_site_16m` |
| `show_views_4m` | the README's views, and the path's 600 frames for the clip | `... --site site --technique "forest&views=-900,400,500,120,-5;1500,600,-1200,250,-12;0,1800,4200,0,-22&pathshots=1" --stations view1,view2,view3 --scene 4m --run show_views_4m` |
| `show_views_16m` | the overview at 16 million | `... --technique "forest&views=<as above>" --stations view3 --no-path --scene 16m --run show_views_16m` |

## Is the site's picture the measured one?

`python tools/compare.py <run> --against <other run>`, mean absolute difference in 8-bit levels
over the six stations:

| run | against | difference |
|---|---|---|
| `show_site_4m` (compressed pack) | `show_raw_4m` (uncompressed, same build) | **0.00** at every station (PSNR infinite) |
| `show_site_4m` | `f20_final_4m`, the run RESULTS-combined.md reports (uncompressed pack, the combined branch's build) | **0.00** at every station |
| `show_site_16m` | `f20_final_16m` | **0.00** at every station |

So the brotli pack decodes to the pack's own bytes, and the merges into this repository (the
asset, paper, splat and later shadow branches, and the shader declaration the shadow branch's
last commit needed) left the `forest` picture as it was.

## The timings, this time

| run | GPU ms, worst station / path p95 | fps, worst station / path | against the desktop |
|---|---|---|---|
| `show_site_4m` | 9.66 (`high`) / 15.35 | 84.0 / 90.9 | 11.41 (SSIM 0.836) |
| `show_raw_4m` | 9.66 (`high`) / - | 84.8 / - | 11.41 |
| `show_site_16m` | 12.31 (`floor`) / 14.81 | 68.0 / 77.5 | 11.71 (SSIM 0.817) |

RESULTS-combined.md's runs read 9.86 / 15.60 ms and 84 / 89 fps at 4 million, 12.52 / 15.14 ms and
61 / 68 fps at 16 million. The GPU times agree within 0.2 to 0.3 ms; the fps at 16 million came out
higher this time (68 against 61 at the worst station), which is the browser's round trip moving
from run to run (HARNESS.md, "fps"), not a faster renderer. The README quotes the write-up's
lower figures.

## The clip

`path-4m.mp4`: the benchmark's 600-frame camera path at 4 million trees, every frame as the page
showed it (captured after the timed run, in a second flight, so the capture did not touch the
timing), at 60 frames a second, scaled to 1280 x 720 and encoded with the machine's ffmpeg (H.264,
CRF 27). The video encoding is lossy; the frames it was made from are the renderer's.

## From a clean clone

`git clone` of this repository into a new folder, the submodule filled, `python tools/build_site.py`
there (the compressed pack copied in, not rebuilt), the site served by `python -m http.server`:
the demo loaded the 4 million tree forest in the browser pane with no console errors, and a
headless Edge with WebGPU turned off showed the page's no-adapter message. Then
`python tools/run_bench.py --site site --technique forest --scene 4m --run clean_site_4m` in that
clone: worst station 86.2 fps (9.65 ms, `high`), path 91.7 fps (p95 15.26 ms), and **0.00** against
`show_site_4m` at every station (`runs/clean_site_4m`).
