# Results

One row per experiment and scene. How the numbers are measured and where each column comes from
is in [README.md](README.md) ("The benchmark protocol", "Recording a result"). All at 1920x1080
on this machine's RTX 5080, pack `temperate8`.

- **GPU ms**: worst station (median of its 120 frames) / camera path (95th percentile of its
  600 frames). Timestamp queries. Stable to a few hundredths of a millisecond from run to run.
- **fps**: worst station / camera path, from frame times with the page waiting for the GPU after
  every frame. Conservative, and noisy: the browser's round trip is 3 to 5 ms of every frame and
  moves from run to run (the same baseline at 1 million trees has read 215 and 294 fps). Compare
  techniques by GPU ms; use fps for the 60 fps bar.
- **picture difference**: mean absolute difference from the desktop reference in 8-bit levels,
  mean of the six stations (0 = identical). SSIM in brackets (1 = identical).

| name | technique | tree count | resolution | GPU ms | fps | picture difference | notes |
|---|---|---|---|---|---|---|---|
| baseline_1m | baseline | 1m (994,854 trees, 1,160,326 plants) | 1920x1080 | 1.56 / 1.41 | 294 / 294 | 33.4 (0.47) | Edge 158. One instanced draw of every plant, no culling. No shadows, no near meshes, no anti-aliasing: the picture difference is mostly the missing shadows (the unshadowed forest is too bright) and the stand-in ground. Plants pass 0.94 ms, sky and terrain 0.27 ms. |
| baseline_4m | baseline | 4m (4,007,012 trees, 4,181,643 plants) | 1920x1080 | 3.24 / 2.99 | 185 / 227 | 31.1 (0.44) | As above. Plants pass 2.4 ms. Over the 60 fps bar in speed; not a result until the picture is right. |
| baseline_16m | baseline | 16m (15,929,825 trees, 16,103,734 plants) | 1920x1080 | 9.31 / 8.72 | 88 / 101 | 36.2 (0.40) | As above. Plants pass 7.9 ms; a 386 MB instance buffer. Over the 60 fps bar in speed. |

## What the baseline says

Drawing the count is not the hard part on this card: 16 million camera-facing impostor quads in
one draw cost about 8 ms. The floor to beat is therefore a fast picture that is wrong. The work is the picture: the trees'
shadows on each other and on the ground, real geometry near the camera, the desktop's depth
march, and a stable image without the desktop's temporal accumulation, inside the time that
is left (about 13 ms at 4 million trees and about 7 ms at 16 million, by GPU time alone, before
the browser's own share of a 16.7 ms frame).
