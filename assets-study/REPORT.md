# Getting the tree impostors into a browser download

What it takes to ship SmartImposter's impostor atlases to a WebGPU build, measured on the
desktop engine's own cache (`assets/cache/impostors`: 221 variants, 6.33 GB of BC blocks).
The tool that measured everything is in this folder (`src/`, `neural.py`, `recipes.py`);
the full tables are in `results/`, the comparison pictures in `images/`.

## The short answer

- **Nine tenths of every atlas is empty.** The plant covers 10 to 23% of the texels of its
  frames. The engine already crops all frames of a plant to one rectangle; inside it the plant
  is still small in most views.
- **Plain HTTP compression of the blocks as they are, picture unchanged, gets the set of 8
  plants from 455.6 MB to 77.9 MB (17%)** with brotli -11 after splitting the block fields into
  planes, 81.1 MB without that step, 84.5 MB with zstd -19, 88.4 MB with gzip -9. The blocks
  that do hold plant hardly compress at all (they are noise to a byte compressor); the gain is
  the empty space.
- **All 33 variants of the six tree species, the heather and the tall grass: 243 MB, picture
  unchanged.** That is the 300 MB recipe. The 100 MB and 30 MB recipes are the same blocks with
  fewer plants or fewer mip levels; see [Recipes](#recipes).
- **What the picture depends on is the depth and coverage, not the colour.** Halving the
  resolution of depth+coverage changes the picture as much as halving everything (21 to 24 dB,
  clearly softer). Halving albedo+AO and normal while keeping depth+coverage changes it by
  41 dB (median; 33 worst) at the nearest distance an impostor is shown and by nothing from
  twice that distance, and takes 45% off the download. It is the one cheap reduction found,
  and it is an option, not the default: it changes the picture.
- **Nothing that exploits similarity paid.** A neighbouring view predicts a view to 0.5 to 5 dB;
  AV1 video across the views is 6% smaller than the same frames as stills; a principal-component
  basis over the views is far worse than keeping every fourth view at the same size; a learned
  decoder equals half-resolution blocks of the same size and costs 3.6x per lookup; variants of a species share nothing a compressor can find (0.0% saved).
  Image codecs (WebP, AVIF) are *larger* than the brotli-compressed blocks at the quality where
  they stop changing the picture.
- **Phones need another block format** (no BC). ETC2 + EAC at the same size costs 33 to 35 dB
  when made from the cache's blocks (it would cost less made from the uncompressed bake, which
  the cache does not hold). ASTC is poor for the depth; EAC for depth+coverage with ASTC 6x6
  for the rest is 60% of the bytes at the same 32 to 34 dB.

Not measured: Basis Universal / KTX2 (the encoder is not on this machine; see
[What was not verified](#what-was-not-verified)). Nothing here ran in a browser or on the GPU.

## What is in the cache

`src/atlas.rs`: one file per variant, a header and the bake's BC block stream. Per mip level,
three atlases of 12 x 12 frames (hemi-octahedral views): albedo+AO as BC3, normal (octahedral
x, y) as BC5, depth+coverage as BC5; then the visibility atlas (mean visibility, normal spread,
sky term) as BC3 at half resolution. 26 bits per level-0 texel; level 0 is 75% of a file.

The set the experiments ran on (one variant per species; the engine's numbers for each are
rebuilt from the species packs as `renderer.rs` computes them):

| variant | frame (texels) | of square | levels | radius m | texel cm | cache MB | texels the plant covers |
|---|---|---|---|---|---|---|---|
| Tree_English_Oak_Forest_01_A | 192x320 | 320 | 5 | 9.38 | 5.9 | 38.3 | 10% |
| Tree_European_Beech_01_A | 320x448 | 448 | 5 | 16.16 | 7.2 | 89.3 | 16% |
| Tree_Silver_Birch_01_A | 192x320 | 320 | 5 | 8.61 | 5.4 | 38.3 | 17% |
| Tree_Norway_Spruce_01_A | 192x448 | 448 | 5 | 16.08 | 7.2 | 53.6 | 23% |
| Tree_Baltic_Pine_01_A | 320x448 | 448 | 5 | 15.46 | 6.9 | 89.3 | 14% |
| Tree_Common_Hazel_01_A | 448x448 | 448 | 5 | 5.18 | 2.3 | 125.1 | 16% |
| Shrub_Heather_01_A | 96x96 | 96 | 4 | 0.73 | 1.5 | 5.7 | 20% |
| Tall_Grass_Patch_A | 160x160 | 160 | 4 | 2.55 | 3.2 | 15.9 | 10% |

Together 455.6 MB. The whole cache: 83 tree variants 4.49 GB, 53 shrubs 0.88 GB, 85 others
0.96 GB.

What the shaders read (`impostor.rint`, `impostor.rchit`), which decides what precision matters:

- depth, coverage: at every step of the march (up to 41 steps and 6 refinements per ray), one
  mip level, bilinear. Depth decides where the ray hits and the parallax; coverage decides,
  against a random threshold, whether a ray hits at all.
- albedo+AO, normal, visibility: once per hit, trilinear. Visibility's fourth channel is never
  read.

## How it was measured

- **Reference**: the cache's blocks, decoded as a GPU decodes them. Every error is against that.
  The cache does not hold the uncompressed bake, so anything re-encoded here (other block
  formats, image codecs) pays BC's loss and then its own; a pack baked for the web from the
  uncompressed bake would pay only its own. "BC again" in the tables (the engine's encoder on
  its own output: 0.6 steps on albedo, about nothing on the rest) shows the size of that.
- **Error per channel**: RMS in 8-bit steps (1/255) over the texels the plant covers, the test
  atlas read through the shader's sampler at the reference's texel centres; normals as the mean
  angle in degrees; coverage over all texels.
- **Error in the picture**: `src/render.rs` is a CPU port of the camera-ray path of
  `impostor.rint` (frame choice, mip choice with its -0.75 bias, the march with its shell,
  stochastic coverage) and of what `impostor.rchit` reads, lit by one sun and a sky term, 32
  rays a pixel, the same random numbers for reference and test. PSNR is over the pixels the
  plant is in, sRGB 8-bit, the mean of two directions between baked frames (near the horizon
  and about 30 degrees up).
- **Where**: at 1080 rows and 60 degrees, at the distances where the shader picks level -1
  (clamped to 0: one pixel is 0.84 texels, about where the mesh takes over), 0, 0.4, 0.6 (either
  side of the march switching from level 0 to 1), 1, 2 and 3:

| variant | L-1 | L0 | L1 | L2 | L3 |
|---|---|---|---|---|---|
| English oak | 51 m | 97 m | 189 m | 374 m | 743 m |
| European beech | 65 m | 122 m | 235 m | 462 m | 916 m |
| Silver birch | 47 m | 89 m | 174 m | 343 m | 681 m |
| Norway spruce | 64 m | 121 m | 234 m | 460 m | 911 m |
| Baltic pine | 62 m | 116 m | 225 m | 442 m | 876 m |
| Common hazel | 21 m | 39 m | 75 m | 148 m | 294 m |
| Heather | 12 m | 24 m | 48 m | 95 m | 190 m |
| Tall grass | 26 m | 51 m | 101 m | 202 m | 402 m |

  These distances scale with the rows of the picture: at 720 rows they are two thirds of this,
  at 2160 rows twice.
- **The noise floor**: the reference drawn twice with different random numbers differs by 31 to
  33 dB (32 rays a pixel). A change well above that is smaller than the frame-to-frame noise TAA
  removes anyway; a change near or below it is not thereby invisible (noise averages out, a
  consistent loss of detail does not), which is why the interesting ones have pictures.
- **Sizes**: MB = 10^6 bytes. "Disk" is what is downloaded; "GPU" is what the textures occupy.

Every comparison picture is: the cache's atlas, the option, their difference x 4, at L-1; then
the same three at L0.

## Every experiment

Sizes for the set of 8. Picture error as median (worst) over the variants, dB, at L-1 / L0 / L1;
"same" = identical.

| # | experiment | disk MB | GPU MB | picture L-1 | L0 | L1 | verdict |
|---|---|---|---|---|---|---|---|
| 0 | the cache, raw | 455.6 | 455.6 | same | same | same | |
| 1 | gzip -9 of the blocks | 88.4 | 455.6 | same | same | same | free |
| 1 | zstd -19 of the blocks | 84.5 | 455.6 | same | same | same | free |
| 1 | brotli -11 of the blocks | 81.1 | 455.6 | same | same | same | free |
| 1 | brotli -11, block fields split into planes | **77.9** | 455.6 | same | same | same | **the default** |
| 1 | the same, endpoints as differences | 81.2 | 455.6 | same | same | same | worse than not |
| 2 | each frame cropped to its own plant | (as 1) | 200 (44%) | same | same | same | computed, not built |
| 2 | only blocks with plant in or next to them | (as 1) | 96 (21%) | same | same | same | lower bound |
| 3 | levels 1 and up (half resolution) | 22.8 | 113.4 | 21 (18) | 23 (20) | 62 (57) | visibly soft near |
| 3 | levels 2 and up (quarter) | 6.7 | 27.9 | 18 (16) | 20 (18) | 24 (22) | soft to L2 |
| 3 | levels 3 and up (eighth) | 1.9 | 6.5 | 18 (16) | 18 (17) | 20 (18) | soft to L3 |
| 4 | normal at 1/2 | 58.3 | 350.3 | 46 (42) | 50 (46) | same | not visible |
| 4 | normal at 1/4 | 52.7 | 324.0 | 44 (38) | 48 (42) | 54 (48) | not visible |
| 4 | albedo+AO at 1/2 | 62.6 | 350.3 | 46 (39) | 50 (42) | same | not visible |
| 4 | depth+coverage at 1/2 | 62.6 | 350.3 | 21 (18) | 23 (20) | same | as bad as halving all |
| 4 | albedo+AO and normal at 1/2, depth whole (recipe B) | 43.0 | 245.0 | 41 (33) | 44 (36) | same | the cheap option |
| 4 | the same, visibility at 1/4 too (recipe C) | 38.1 | 218.7 | 40 (33) | 44 (36) | 62 (57) | the cheap option |
| 4 | albedo+AO at 1/2, normal at 1/4 | 37.4 | 218.7 | 39 (32) | 42 (34) | 54 (48) | a little worse than C |
| 4 | visibility at 1/4 (now 1/2) | 73.0 | 429.3 | 59 (52) | 60 (54) | 62 (57) | not visible, saves 6% |
| 4 | no visibility atlas (its mean) | 71.0 | 420.6 | 49 (42) | 51 (45) | 53 (47) | small, at all distances |
| 4 | sky visibility folded into AO, spread as BC4 | 74.4 | 438.1 | 64 (62) | 65 (64) | 66 (62) | not visible, saves 4% |
| 4 | no normal atlas (normals from the depth) | 50.3 | 315.4 | 30 (26) | 33 (28) | 36 (30) | visible: flat, wrong shading |
| 5 | depth to 6 / 5 / 4 bits | | | 29 / 25 / 21 | 31 / 27 / 23 | 32 / 29 / 25 | depth needs its 8 bits |
| 5 | coverage to 4 / 2 / 1 bits | | | 40 / 32 / 23 | 41 / 34 / 26 | 42 / 33 / 25 | 4 bits are enough |
| 5 | normal x, y to 6 / 5 / 4 bits | | | 61 / 57 / 52 | 63 / 60 / 56 | 65 / 61 / 58 | 4 bits are enough |
| 5 | albedo to 5 / 4 bits a channel | | | 52 / 44 | 55 / 46 | 56 / 49 | 5 bits are enough |
| 5 | AO to 4 / 3 bits, visibility to 4 | | | 62 / 59, 63 | 64 / 61, 65 | 66 / 62, 68 | 3 bits are enough |
| 6 | 36 of 144 views (every 2nd) | 19.5 | 113.9 | 18 (16) | 19 (17) | 22 (19) | another picture |
| 6 | 16 of 144 views (every 3rd) | 8.7 | 50.6 | 17 (15) | 19 (17) | 21 (19) | another picture |
| 6 | 9 of 144 views | 4.9 | 28.5 | 16 (15) | 18 (16) | 19 (17) | another picture |
| 7 | BC7 for albedo+AO (engine's encoder) | (not measured) | 455.6 | 55 (50) | 57 (52) | 60 (51) | no gain over BC3 |
| 7 | ETC2 RGBA8 + EAC RG11 | (not measured) | 455.6 | 33 (30) | 35 (32) | 34 (32) | the phone format |
| 7 | ASTC 4x4 / 5x5 / 6x6 / 8x8, everything | | 100 / 64 / 44 / 25% | 29 / 24 / 23 / 20 | 31 / 26 / 24 / 22 | 31 / 27 / 25 / 24 | depth suffers |
| 7 | EAC depth+coverage, ASTC 6x6 albedo, normal, 8x8 visibility | (not measured) | 60% | 32 (30) | 34 (32) | 34 (31) | the smaller phone format |
| 7 | KTX2 / Basis Universal (UASTC, ETC1S) | | | | | | not measured |
| 8 | level 0 shipped, mips rebuilt in the browser | 57.1 | 455.6 | (level 0 is the cache's) | | 30 to 37 | changes the mid distance |
| 8 | PNG / WebP lossless of level 0, then BC | 2.1x / 1.6x the blocks | 455.6 | 38 to 45 | 38 to 46 | (as rebuilt mips) | larger than the blocks |
| 8 | WebP q95 / q85 / q70, then BC | oak: 4.00 / 3.02 / 2.51 (blocks: 3.50) | 455.6 | 31 / 27 / 25 | 32 / 29 / 27 | (as rebuilt mips) | larger or worse |
| 8 | AVIF crf 10 / 20 / 30 / 40, then BC | oak: 3.83 / 3.07 / 2.51 / 1.96 (blocks: 3.50) | 455.6 | 30 / 28 / 26 / 23 | 32 / 30 / 27 / 25 | (as rebuilt mips) | larger or worse |
| 9 | AV1 video over the views, crf 20 | oak: 2.99 (every view a key frame: 3.17) | 455.6 | 27 | 29 | (as rebuilt mips) | 6% from prediction |
| 9 | a view predicted from its neighbour through the depth | | | | | | 0.5 to 5 dB of gain |
| 9 | principal components over the views, k = 36 | 25% | 25% | | | | albedo 6 to 9 steps, depth 11 to 18 |
| 9 | learned decoder (8 latents at 1/4 resolution) | oak: 4.4 of latents for 17.7 of albedo+AO and normal blocks | 4.4 uncompressed | about 44 | about 47 | | equal to blocks at 1/2, 3.6x the lookup |
| 10 | variants compressed together | 0.0% saved | | same | same | same | nothing shared |
| 10 | a table of unique blocks | 0 to 2% saved | | same | same | same | nothing shared |
| 10 | snow fork sharing depth with the plain tree | | | | | | depth differs by 15 to 26 steps |
| 11 | far only: levels 3+, 144 / 36 / 16 views | 1.9 / 0.47 / 0.21 | 6.5 / 1.6 / 0.7 | | | | see section 11 |

Disk sizes of rows 3, 4 and 6 are brotli -11 of the blocks kept, fields split. Rows 5 have no
size: BC has no mode with fewer bits; they say where precision is spare.

### 1. General-purpose compression of the blocks (picture unchanged)

`results/lossless.md`. The set of 8, 455.6 MB of blocks:

| form | gzip -9 | zstd -19 | zstd -22 (128 MB window) | brotli -9 | brotli -11 |
|---|---|---|---|---|---|
| blocks as stored | 88.4 MB (19%) | 84.5 MB (19%) | 84.2 MB (18%) | 84.8 MB (19%) | 81.1 MB (18%) |
| fields split | 85.7 MB (19%) | 81.8 MB (18%) | 81.5 MB (18%) | 82.9 MB (18%) | 77.9 MB (17%) |
| fields split, endpoints as differences | 88.1 MB (19%) | 83.9 MB (18%) | 83.6 MB (18%) | 85.1 MB (19%) | 81.2 MB (18%) |

"Fields split": every block's endpoint bytes in one plane and its index bytes in another, per
half block (`lossless.rs split`, undone exactly by `unsplit`; a few lines of code in the
browser). Worth 4%. A larger zstd window is worth nothing, and browsers limit a zstd
`Content-Encoding` to 8 MB anyway (the -19 column uses that).

By variant the result is 13% (oak) to 25% (spruce) of the BC bytes, tracking how much of the
frame the plant covers. By image: albedo+AO 11 to 22%, depth+coverage 12 to 23%, normal 14 to
28%, visibility 15 to 28%.

By level (brotli -11, fields split): level 0 55.1 MB, level 1 16.1, level 2 4.8, level 3 1.5,
level 4 0.4.

Decoding, one CPU thread, native code, per MB of blocks produced (mostly empty space, so fast):
zstd 3.3 GB/s, brotli 0.8 GB/s, putting the fields back 3.7 GB/s. WebAssembly was not timed. A browser does the brotli or zstd part
itself when the server sends it as `Content-Encoding`.

### 2. The empty space on the GPU (picture unchanged)

`results/crop.md`. Compression removes the empty space from the download, not from GPU memory.

| | share of the GPU bytes of today's atlas |
|---|---|
| square frames (before the engine's crop) | 100 to 233% |
| the engine's crop: one rectangle for all 144 frames | 100% |
| each frame cropped to its own plant (2 texels of margin, whole 16-texel steps) | 44% (37 to 63%) |
| only the blocks with plant in them or next to them | 21% (16 to 30%) |

A per-frame rectangle needs a table of 144 offsets and sizes per variant and one more lookup in
the shader; it was computed from the coverage, not built or drawn. The last row is what a
sparse (virtual) texture could reach at best.

### 3. Fewer mip levels

`results/reduce.md`, `results/reduce_summary.md`. A pack that starts at level 1 draws the same
picture as the cache from L1 outward (the 62 dB there is the visibility atlas, which this
recipe halves too: keep its top level, 4.9 MB for the set, and L1 is identical). Nearer than
that it is the next level stretched: 21 to 24 dB, clearly softer.

![levels 1 and up, spruce](images/levels1_norway_spruce.png)

Each level dropped divides the bytes by about 3.4 after compression (4 before: coarse levels
have relatively less empty space).

One caveat that was not measured: shadow rays march one level finer than camera rays
(`impostor.rint`: `lodExact - 1.0`), so a pack without level 0 also changes the shadows of
plants out to L2.

### 4. Images at different resolutions, channels dropped

The march reads depth+coverage; the hit reads the rest. Giving the two groups different
resolutions is free in the shader (the visibility atlas is already at half).

- depth+coverage at half, the rest whole: 21 (18) dB at L-1. The same as halving everything.
- albedo+AO and normal at half, depth+coverage whole (**recipe B**): 41 (33) dB at L-1, 44 (36)
  at L0, identical from L1. 45% off the download (77.9 to 43.0 MB), 46% off the GPU bytes.
  The worst case is the Baltic pine (33 dB: its bark and needle clumps have the sharpest
  albedo); the others are 37 to 51 dB.

![albedo+AO and normal at half resolution, spruce](images/shade_half_norway_spruce.png)
![albedo+AO and normal at half resolution, oak](images/shade_half_english_oak.png)
![depth+coverage at half resolution, spruce](images/depth_half_norway_spruce.png)

  Why it costs so little: at L-1 a pixel is already 0.84 texels and from L0 it is 1.7; the
  engine picks a level 0.75 finer than the pixel and lets TAA average it. The average of 2 x 2
  texels of colour is close to what the pixel shows anyway, while the outline and the gaps
  between leaves come from depth and coverage.
- Visibility at a quarter instead of half: 59 (52) dB, 6% off. Dropping it altogether (its mean
  everywhere): 49 (42) dB at every distance, 9% off.
- The sky term of the visibility multiplied into the AO at bake time, leaving only the normal
  spread (one BC4 channel): 64 (62) dB, 4% off. This is the only reduction that is practically
  free, and it needs a change to the bake.
- No normal atlas, normals from the slope of the depth: 30 (26) dB. The baked normal is the
  mean leaf normal; the depth's slope is the envelope of the crown, 70 degrees away on average.

![normals from the depth, birch](images/normal_from_depth_silver_birch.png)

### 5. Fewer bits

Depth is the only channel that uses its precision: 6 bits already cost 29 dB (BC4's 8-bit
endpoints with interpolation are worth keeping; a 16-bit depth was not available to test
whether more would help). Coverage needs about 4 bits, normals 4 to 5 a channel, albedo 5, AO
and visibility 3. This matters for choosing formats on phones (below), not for BC.

### 6. Fewer views

`results/views.md`. Two measurements.

Against the bake itself: a frame the pack leaves out is the bake's own picture of the plant
from that direction. Drawing that direction from the frames kept (every 2nd: the left-out
frame is midway, the worst direction of a grid twice as coarse):

| frames kept | horizon views dB | silhouette RMS | SSIM | views 20 to 40° up dB |
|---|---|---|---|---|
| (the frame itself, other random numbers) | 28.9 | 0.017 | 0.994 | 30.8 |
| every 2nd: 36 | 16.9 (13.6) | 0.085 | 0.915 | 14.1 |
| every 3rd: 16 | 16.8 (13.5) | 0.098 | 0.907 | 13.7 |
| every 4th: 9 | 14.9 (12.6) | 0.124 | 0.867 | 12.1 |

![a left-out frame from every 2nd frame, spruce](images/views_every2_norway_spruce.png)

(the bake's view, the same view from its neighbours 16 degrees apart, difference x 4). The
marched neighbour is a thinner, paler tree: each ray picks one of two views that do not agree
about where the leaves are.

Against today's picture (all 144 frames), from directions between frames: 18 to 19 dB at L-1
and L0, 22 at L1, 25 at L2, 30 at L3. Fewer views is a different picture of the plant at every
distance up to where it is a few pixels tall (section 11).

![36 views against 144, oak](images/views_every2_vs_all_english_oak.png)

What the cache cannot say is how far today's 144 views are from the true tree between frames:
that needs a bake from directions off the grid, on the GPU. The slow fall with spacing above
(16.9, 16.8, 14.9 dB for 16, 25, 33 degrees) suggests the error is already large at 8 degrees.

### 7. Block formats

`results/formats.md`, five of the variants.

| format | GPU bytes | albedo | AO | normal ° | depth | coverage | L-1 | L0 | L1 |
|---|---|---|---|---|---|---|---|---|---|
| BC3 + BC5 again (the engine's encoder on its own output) | 100% | 0.59 | 0.00 | 0.01 | 0.03 | 0.00 | 56 (49) | 53 (51) | 51 (50) |
| BC7 albedo+AO (engine's mode 5/6 encoder) | 100% | 2.84 | 4.75 | | | | 55 (50) | 57 (52) | 60 (51) |
| ETC2 RGBA8 + EAC RG11 | 100% | 2.44 | 1.92 | 1.64 | 0.68 | 0.87 | 33 (30) | 35 (32) | 34 (32) |
| ASTC 4x4 | 100% | 2.61 | 3.92 | 4.40 | 2.35 | 1.42 | 29 (27) | 31 (29) | 31 (29) |
| ASTC 5x5 | 64% | 4.97 | 6.72 | 11.12 | 4.91 | 3.06 | 24 (22) | 26 (24) | 27 (24) |
| ASTC 6x6 | 44% | 5.94 | 11.55 | 14.84 | 6.61 | 5.72 | 23 (20) | 24 (22) | 25 (23) |
| ASTC 8x8 | 25% | 6.73 | 20.58 | 19.10 | 8.31 | 9.74 | 20 (19) | 22 (20) | 24 (20) |
| ASTC albedo 6x6, normal 6x6, depth 4x4, visibility 8x8 | 60% | 5.94 | 11.55 | 14.84 | 2.35 | 1.42 | 29 (27) | 31 (29) | 30 (29) |
| EAC depth+coverage; ASTC albedo 6x6, normal 6x6, visibility 8x8 | 60% | 5.94 | 11.55 | 14.84 | 0.68 | 0.87 | 32 (30) | 34 (32) | 34 (31) |

- BC7 for albedo+AO: no better than BC3 here (BC3 already gives AO a block of its own; the
  engine's BC7 encoder only has modes 5 and 6). A full BC7 encoder was not tried.
- ETC2 + EAC, which every phone with WebGPU has: 33 to 35 dB, at the noise floor. Nearly all of
  it is the depth and coverage being encoded a second time; from the uncompressed bake it would
  be closer to BC's own error.
- ASTC is a poor fit for depth+coverage (2.35 steps at 4x4, the same with astcenc's thorough
  preset as with medium), and depth is the channel that cannot spare it. But the colour
  channels can: with the depth as EAC, ASTC 6x6 for albedo+AO and normal and 8x8 for
  visibility cost nothing more in the picture than ETC2 everywhere, at 60% of the bytes.

![ETC2 + EAC, spruce](images/etc2_norway_spruce.png)
![EAC depth with ASTC 6x6 colour, spruce](images/eac_astc_norway_spruce.png)

ASTC was encoded with astcenc from the Unity editor installed on this machine (its
`astcenc-avx2.dll`, medium preset), ETC2 colour with intel_tex_2's ETC1 encoder and EAC with
the encoder in `src/bc.rs`.

**KTX2 with Basis Universal: measured in the follow-up (F2), below.** (First written before an
encoder was found on the machine.) What can be said from
the measurements above: UASTC is an 8-bit-per-texel format that transcodes to BC7, ASTC 4x4 or
ETC2, so on the GPU it is what the rows above already show, and on disk it competes with
77.9 MB, of which the empty space is already gone; ETC1S is a colour format with shared
codebooks and nothing here suggests it could carry the depth. It would be worth measuring for
one reason: one file for desktop and phone.

### 8. Pictures instead of blocks: PNG, WebP, AVIF

`results/codecs_*.md`. Level 0 of albedo, AO, normal, depth as pictures (texels outside the
plant filled from inside), coverage as lossless WebP, then the engine's BC encoder and mips
rebuilt in the browser. The visibility stays as blocks.

Disk MB: level 0 of the three images in that form plus the visibility chain as blocks (heather 0.12, oak 0.33 MB). Pictures in dB at L-1, L0, L0.4 (farther out every row is the rebuilt mips).

| level 0 as | heather: disk MB | L-1 | L0 | L0.4 | english oak: disk MB | L-1 | L0 | L0.4 |
|---|---|---|---|---|---|---|---|---|
| (noise floor) |  | 30.9 | 28.8 | 27.4 |  | 34.6 | 33.4 | 33.1 |
| level 0 as the cache, mips rebuilt from it in the browser, BC | 0.92 | 63.6 | 63.6 | 49.5 | 3.50 | 46.7 | 45.9 | 47.0 |
| PNG | 1.95 | 44.5 | 45.9 | 43.9 | 7.37 | 37.5 | 38.3 | 39.1 |
| PNG, kept uncompressed on the GPU | 1.95 | 36.4 | 37.0 | 36.4 | 7.37 | 35.0 | 36.1 | 36.8 |
| WebP lossless | 1.52 | 44.5 | 45.9 | 43.9 | 5.44 | 37.5 | 38.3 | 39.1 |
| WebP q95, coverage lossless | 1.12 | 27.6 | 30.0 | 29.8 | 4.00 | 31.2 | 32.4 | 33.5 |
| WebP q85, coverage lossless | 0.83 | 23.2 | 25.3 | 26.1 | 3.02 | 27.0 | 28.6 | 30.1 |
| WebP q70, coverage lossless | 0.66 | 20.8 | 23.0 | 24.4 | 2.51 | 25.3 | 27.3 | 28.3 |
| AVIF crf 10, coverage lossless | 1.15 | 26.9 | 28.3 | 29.3 | 3.83 | 29.8 | 31.5 | 32.2 |
| AVIF crf 20, coverage lossless | 0.91 | 23.7 | 25.8 | 26.3 | 3.07 | 27.6 | 29.6 | 30.8 |
| AVIF crf 20, coverage lossless, kept uncompressed on the GPU | 0.91 | 24.0 | 26.4 | 26.7 | 3.07 | 27.5 | 29.5 | 30.7 |
| AVIF crf 30, coverage lossless | 0.71 | 21.1 | 23.3 | 24.4 | 2.51 | 25.5 | 27.4 | 28.5 |
| AVIF crf 40, coverage lossless | 0.50 | 19.2 | 20.7 | 21.7 | 1.96 | 23.4 | 25.0 | 26.0 |
| AV1 video over the views crf 10, coverage lossless | 1.13 | 26.8 | 28.4 | 28.9 | 3.72 | 29.5 | 31.2 | 32.3 |
| AV1 video over the views crf 20, coverage lossless | 0.91 | 23.5 | 25.4 | 26.0 | 2.99 | 27.0 | 28.7 | 29.9 |
| AV1 video over the views crf 30, coverage lossless | 0.70 | 20.8 | 22.3 | 23.6 | 2.45 | 24.8 | 26.7 | 28.1 |
| AV1 video over the views crf 40, coverage lossless | 0.48 | 19.0 | 20.5 | 21.2 | 1.89 | 23.1 | 24.7 | 25.8 |
| AV1, every view a key frame, crf 20 (no prediction between views) | 0.97 | 23.7 | 26.5 | 27.0 | 3.17 | 27.7 | 29.6 | 30.5 |

The first row went through the same 8-bit planes as the others, which costs the oak's depth a quarter of a step (47 dB); shipped as blocks its level 0 is the cache's own.

- Lossless pictures are larger than the compressed blocks (PNG 2.1x, WebP lossless 1.6x): a BC block is already 4:1 and its bytes compress about as well as the texels.
- Lossy pictures never reach the blocks' picture: the best tried (WebP q95, AVIF crf 10) are
  27 to 31 dB at L-1 and already larger than the blocks. The smaller ones (AVIF crf 30: 23 to 28% under
  the blocks) are 21 to 26 dB, where recipe B is 45% under at 37 to 44 dB for the same two
  plants: the codecs spend their loss on the depth as well, which is where it shows.
- Decoding these pictures took ffmpeg 1 to 2.5 s for the oak's 8.8 megapixels on this CPU; the
  BC encode that must follow was not timed.
![AVIF crf 30 then BC, oak](images/avif30_english_oak.png)

(AVIF crf 30 of level 0, then BC: 28% under the blocks, 25.5 dB at L-1)

- Rebuilding the mips in the browser from a level 0 that has been through BC gives mips about
  one BC step from the cache's (albedo 3 steps, depth 1 to 2, coverage 3; `results/mipcheck.md`):
  30 dB for the heather and 35 to 37 dB for the oak at L0.6 and L1, which is about their noise
  floors (28 to 30 and 35). Ship the mips: they are 29% of the download.

### 9. What neighbouring views have in common

- **Prediction through the depth** (`results/predict.md`): moving the texels of the next view
  along the horizon into a view reaches 65 to 72% of its texels and predicts their albedo to
  0.5 to 5.3 dB better than the view's own mean (Baltic pine: -0.7 dB). Eight degrees is enough
  for a view to see other leaves.
- **AV1 video over the views** (the frames in a path that only steps to a neighbour): at crf 20 the oak is 2.99 MB with prediction between views and 3.17 MB with every
  view a key frame, the heather 0.91 and 0.97 MB: 6%. As stills (AVIF) at the same setting: 3.07
  and 0.91 MB.
- **Principal components over the 144 views** (`results/pca.md`, level 1): with 36 basis images
  (the bytes of every 2nd view) the views are rebuilt to 6.1 to 9.4 steps of albedo, 11 to 18
  of depth, 12 to 29 of coverage; with 8, depth is off by 17 to 26 steps. And every lookup
  becomes k lookups: the march would read 36 textures a step.
- **A learned decoder** (`neural.py`, the oak): 8 latent channels at a quarter of the atlas
  resolution, a network of two hidden layers of 32 turning a filtered latent texel into albedo,
  AO and normal; depth and coverage stay textures (the march cannot afford a network per step).
  Trained 1200 steps on the CPU (14 minutes). Latents 4.42 MB at 8 bits (their mips a third more),
  1,542 weights, in place of 17.69 MB of albedo+AO and normal blocks. Error over the plant's
  texels: albedo 5.5 steps, AO 31.9, normal 26.8 degrees; blocks at half resolution, which are
  the same 4.42 MB, give 4.8, 30.6 and 24.1. In the picture the decoder's own share is about
  44 dB at L-1 and 47 at L0 (38.6 and 40.2 dB measured against a baseline of 40.3 and 41.2 that
  its test path has from rounding the depth to 8 bits), the same as half-resolution blocks (44
  and 48). A second one with 4 latents at half resolution (8.85 MB) was no better (albedo 6.9,
  AO 27.0, normal 23.3 degrees). AO and normals are close to noise from texel to texel (6 and
  12 rays a sample in the bake): there is little for a decoder to learn.
- **What a lookup costs** (`results/cost.md`, one CPU thread as a stand-in for the GPU, which was
  not timed): one shading lookup (albedo+AO, normal, visibility,
  trilinear) 63 ns; with k basis images k times that (0.5 microseconds at k = 8); the decoder
  network (8 latents from two fetches, 1,472 multiply-adds) 223 ns, 3.6x the plain lookup.

### 10. What variants of a species have in common

`results/variants.md`.

- Compressed together (zstd -22, 128 MB window) instead of each alone: oak 4 variants 30.71 to
  30.70 MB, birch 40.66 to 40.66, heather 6 variants 4.97 to 4.97, grass 7.50 to 7.49. Nothing.
- Blocks that occur more than once within an atlas: 0.8 to 2.2% of albedo+AO, none of the
  normals, 0.3 to 1.1% of depth+coverage.
- The snow-laden forks against the trees they were made from (the same mesh with snow): the
  depth differs by 15 to 26 steps, coverage by 26 to 58. They cannot share the depth atlas.
- Different variants are different trees; a shared basis across them was not tried after the
  basis over one tree's own views failed (section 9).

What does work is simply fewer variants per species: the engine already turns, scales and
tints each plant.

### 11. Far only

`results/far.md`. A plant only ever seen far away needs only its coarse levels: from L2 the
shader reads level 2 and up, and the last level (4) serves everything beyond L4.

| pack | disk KB (8 variants) | GPU KB | L2 | L3 | L4 | L5 | L6 |
|---|---|---|---|---|---|---|---|
| (noise floor, 64 rays a pixel) | | | 38 (34) | 40 (34) | 45 (41) | 45 (36) | 44 (40) |
| levels 2+, 144 views | 6689 | 27889 | 66 (65) | same | same | same | same |
| levels 2+, 36 views | 1672 | 6973 | 28 (22) | 32 (26) | 38 (31) | 44 (39) | 50 (46) |
| levels 3+, 144 views | 1896 | 6501 | 27 (23) | 72 (66) | same | same | same |
| levels 3+, 36 views | 474 | 1627 | 26 (21) | 32 (26) | 38 (31) | 44 (39) | 50 (46) |
| levels 3+, 16 views | 211 | 721 | 25 (21) | 32 (24) | 37 (27) | 43 (28) | 48 (40) |
| levels 3+, 4 views | 54 | 181 | 19 (18) | 23 (18) | 29 (19) | 32 (20) | 40 (28) |
| levels 4+, 144 views | 414 | 1176 | 23 (20) | 30 (27) | same | same | same |
| levels 4+, 36 views | 104 | 293 | 23 (20) | 29 (25) | 37 (31) | 42 (39) | 47 (46) |

The trees are 50 to 68 pixels tall at L2, 26 to 36 at L3, 14 to 20 at L4, 8 to 12 at L5.
(One direction near the horizon; the 9-view rows in the full table come out better than the
16-view ones because one of the 9 kept frames happens to lie next to it.)

- Levels alone are exact: levels 3+ is the cache's picture from L3 (680 to 920 m for the trees
  at 1080 rows) at 1/70 of the bytes.
- Fewer views on top stop mattering only when the plant is about 10 pixels tall (L5, 44 dB
  with 36 views). At L3 and L4 they still cost 32 to 38 dB.

![far packs at L3, oak, 4x](images/far_L3_english_oak.png)

(the cache; levels 2+ with 144 views; levels 3+ with 36, 16 and 4 views; at L3, enlarged 4x)

For the whole library of 221 variants, scaled from the set's measured shares (an estimate):
levels 2+ about 93 MB to download and 0.39 GB on the GPU (this is the engine's base atlas);
levels 3+ about 26 MB and 90 MB; levels 3+ with 36 views about 7 MB and 23 MB.

### More pictures

In `images/`, all in the same layout: `levels1_english_oak`, `levels2_norway_spruce` (section 3);
`shade_half_silver_birch`, `no_vis_norway_spruce`, `depth_5bit_norway_spruce` (4, 5);
`views_every3_norway_spruce` (6); `astc4_norway_spruce`, `astc6_norway_spruce` (7);
`avif20_english_oak`, `mips_rebuilt_english_oak` (8); `far_L3_norway_spruce`,
`far_L4_english_oak` (11).

## Recipes

Measured sizes (`python recipes.py work/lossless_species.tsv`): brotli -11 of the BC blocks
with their fields split. "33 variants" = every variant of English oak, European beech, silver
birch, Norway spruce, Baltic pine and common hazel (4 each), heather (6) and tall grass (3).

| recipe | 8 variants: disk / GPU MB | 33 variants: disk / GPU MB | picture |
|---|---|---|---|
| A. everything | 77.9 / 455.6 | 243.4 / 1392.9 | unchanged |
| B. albedo+AO and normal from level 1 | 43.0 / 245.0 | 135.0 / 748.5 | 41 (33) dB at L-1, 44 (36) at L0, unchanged from L1 |
| C. B, visibility from its level 1 too | 38.1 / 218.7 | 119.7 / 667.9 | as B; 62 dB at L1 |
| D. levels 1 and up | 22.8 / 113.4 | 71.5 / 345.7 | 21 (18) dB at L-1, 23 (20) at L0, unchanged from L1 (62 dB) |
| E. levels 2 and up | 6.7 / 27.9 | 20.8 / 84.0 | 18 to 24 dB to L1, unchanged from L2 (64 dB) |
| F. levels 3 and up | 1.9 / 6.5 | 5.5 / 18.5 | unchanged from L3 only |

### About 300 MB

**33 variants, recipe A: 243 MB. The picture is the desktop's.** No option that changes the
picture is needed at this budget.

The GPU side is the constraint instead: 1.39 GB of BC if every atlas is resident. Do as the
desktop does: every variant's levels 2+ resident (84 MB), levels 0 and 1 only for the variants
growing near the camera. Per-frame crops (section 2) would cut whatever is resident to 44%;
that was computed, not built.

### About 100 MB

**Default: 11 variants, recipe A: 98 MB, picture unchanged.** The set of 8 (77.9 MB) plus a
second oak (D, 6.7), pine (C, 6.1) and birch (D, 7.6). GPU 560 MB resident at most.

Option, changes the picture: **all 33 variants, recipe C: 120 MB** (B: 135 MB; C on 27 of them
is 100 MB). Cost: colour and shading normal at half resolution for plants nearer than L1 (175
to 235 m for the big trees at 1080 rows), measured 40 dB median, 33 dB worst (Baltic pine) at
the nearest distance; nothing from L1 outward. In the pictures above the difference has to be
multiplied by 4 to be seen. Whether 33 slightly softer variants beat 11 exact ones is a choice
about variety, and it is the user's.

### About 30 MB

No recipe keeps the picture at every distance at this size. The choices:

- **8 variants, recipe D: 22.8 MB** (27.7 MB keeping the visibility's top level, which makes L1
  exact). Unchanged from L1 outward; nearer, each plant is its half-resolution atlas, 21 to
  23 dB, visibly soft (picture in section 3). If the web build draws meshes out to L1 this
  costs nothing; if impostors start at 50 m as on the desktop it is the first thing one sees.
- **33 variants, recipe E: 20.8 MB.** Unchanged from L2 outward (340 to 460 m for the big
  trees); soft nearer.
- **Recommended at this size: either of these as the first download, the remaining levels
  fetched per variant when one of its plants comes within range**, as the desktop streams its
  full atlases from disk. Each (variant, image, level) is its own compressed stream in these
  numbers, so nothing is paid for the split. The picture then ends where the 300 MB recipe is;
  what is traded is that a plant first seen near is soft until its levels arrive.

What does *not* help at 30 MB: fewer views (another picture of each tree until it is 10 pixels
tall), lossy image codecs (worse than recipe B at any size), ASTC 8x8.

### Phones

BC does not exist there. Either a second pack, or the BC pack re-encoded on the device:

- ETC2 RGBA8 + EAC RG11: the same GPU bytes as BC; 33 to 35 dB when made from BC blocks.
- EAC for depth+coverage, ASTC 6x6 for albedo+AO and normal, ASTC 8x8 for visibility: 60% of
  the GPU bytes, 32 to 34 dB.

Both should be made from the uncompressed bake, not from the BC cache, which the engine's
bake does not write out today. Their download sizes were not measured (the brotli numbers
above are for BC blocks).

## Follow-up: in the browser, KTX2, key views, near meshes

Four measurements added after the first report, on the shared harness
(branch `claude/webgpu-base-6aa21d`, merged here locally). Full tables in `results/`.

### F1. The brotli pack in the real browser harness: identical pictures

`bench_enc.py` runs the harness's own `tools/run_bench.py` unchanged, with a server that sends
each pack file's `.br` or `.zst` encoding (`assets-study encode-pack`) under
`Content-Encoding: br` / `zstd`. It can also limit the bandwidth. It adds one timestamp to the
page as served (the first picture after loading), and samples the browser's memory with
psutil. No shared harness file was edited. Edge 158 sends `Accept-Encoding: gzip, deflate,
br, zstd` even over plain http to 127.0.0.1, and decodes both itself.

**The captures are byte-identical PNGs** to the uncompressed pack's at all six stations, for
the 1m and 4m scenes, with brotli and with zstd (`compare.py --against`: difference 0.00, PSNR
infinite; `cmp`: equal). Pack `temperate8`, eight plants, technique `baseline`, every run under
the GPU lock.

| pack sent as | atlases on the wire | everything the 1m scene loads | first picture, loopback (3 runs) | first picture at 100 Mbit/s | peak browser memory (private, all processes) |
|---|---|---|---|---|---|
| as stored | 293.9 MB | 386.1 MB | 2.0 / 2.2 / 2.4 s | 34.5 s | 2.31 to 2.39 GB |
| brotli (quality 11, 16 MB window) | **60.4 MB** | **110.6 MB** | 2.8 / 2.9 / 2.9 s | **10.9 s** | 2.31 to 2.40 GB |
| zstd (level 19, 8 MB window) | 62.9 MB | 117.2 MB | 2.1 / 2.1 / 2.3 s | 12.2 s | 2.31 to 2.40 GB |

- On loopback brotli costs about 0.7 s more to first picture: decoding it inside the browser's
  network stack. Native one-thread decode of the atlases is 0.60 s for brotli and 0.17 s for zstd.
  On any real link the smaller download wins by far.
- Memory is the same: the page receives the same bytes. Of the 2.3 to 2.4 GB, 1.68 GB is the
  GPU process and 0.6 GB the page.
- **The harness's atlas arrays take 715 MB of GPU memory for 294 MB of atlases** (its own stat,
  `atlas megabytes`). Every layer of the arrays is as large as the largest plant's atlas. That
  belongs to the harness, not the pack; an atlas per variant would be 294 MB.
- The 4m scene: 458.7 MB sent as stored against 174.6 brotli and 181.4 zstd (the scene file
  itself, the plant positions, only shrinks to 83% under brotli: 118.3 to 98.1 MB).
- Not done: the field split (section 1) is another 4% on the atlases but needs an unsplit step
  in WASM. The harness was left as it is.

### F2. KTX2 with Basis Universal

This machine has the Basis Universal 2.x encoder and transcoder as WebAssembly in another
project's vendor folder (`D:\BakedVoxelLighting\public\vendor\basis`, revision 073eb6a,
Apache-2.0). `basis.cjs` uses it from Node, read in place: nothing was downloaded or copied.
Each image of each level is its own KTX2 file (Basis cannot take our own mips), in its own
mode, with the zstd supercompression KTX2 allows for UASTC. Two-channel images go in as
r, r, r, g. For the desktop they are transcoded to the harness's BC3 and BC5 and decoded
exactly. For phones: EAC RG11 for normal and depth+coverage (decoded exactly), and the
transcoder's own RGBA decode for albedo+AO and visibility. For UASTC that decode is what
ASTC 4x4 shows; for ETC1S it is close to what ETC2 shows.

Sizes (MB) against the BC blocks under brotli, and the pictures (median dB at L-1 / L0 / L1;
noise floor 29 to 35):

| mode | oak | spruce | heather | encode, one thread | picture, desktop BC3+BC5 | picture, phone |
|---|---|---|---|---|---|---|
| BC blocks, brotli (the default) | 5.01 | 13.76 | 1.33 | (the bake) | identical | |
| ETC1S, quality 255 | 2.54 | 5.71 | 0.83 | 0.4 to 0.6 Mpx/s | 22 to 25 / 23 to 27 / 25 to 30 | the same |
| UASTC 4x4 | 5.27 | 14.15 | 1.50 | 0.4 to 0.8 Mpx/s | 23 to 26 / 25 to 28 / 25 to 30 | the same |
| UASTC 4x4, slowest level (heather) | | | 1.51 | 0.04 Mpx/s | 26 / 28 / 27 | the same |
| UASTC 4x4 with RDO | 5.28 | 14.14 | 1.50 | 0.2 to 0.35 Mpx/s | as UASTC | as UASTC |
| XUASTC LDR 4x4 (heather only) | | | 1.35 | 0.1 Mpx/s | 28 / 30 / 31 | 26 / 28 / 30 |

- **No Basis mode keeps the picture.** Every row is below the noise floor at L-1 and L0.
  ETC1S is about half of brotli'd BC, but costs 11 to 21 steps of AO, 12 to 17 degrees of
  normal, 4 to 5 steps of depth and 5 to 13 of coverage.
- UASTC is the same size as brotli'd BC or larger, and still loses about 4 to 5 steps on the
  depth. Its slowest quality level changes nothing (4.9 steps), so it is the format, not the
  effort. KTX2 under brotli is no smaller: its own compression has already taken what there is.
- XUASTC failed to encode the oak's and spruce's level 0 (2304 x 3840 and 2304 x 5376) at any
  output buffer size; measured on the heather only.
- Transcoding is fast (0.2 to 0.6 s for a whole tree on one thread). Encoding is slow, but that
  happens offline.

![KTX2 UASTC, spruce](images/ktx2_uastc_norway_spruce.png)
![KTX2 ETC1S, oak](images/ktx2_etc1s_english_oak.png)

For phones (section 7) this leaves ETC2 + EAC, or EAC depth with ASTC colour, made from the
uncompressed bake, as the recommendation. Basis buys one file for both, at a visible cost.

### F3. Key views plus depth warping (the survey's F2)

`assets-study keyviews`. Keep n x n of the 12 x 12 views (4, 9, 16, 36, evenly spread, corners
included). For every other view, take the 3 key views nearest it in direction, as the shader
blends 3. Warp their covered level-0 texels through the baked depth into that view, nearest to
the viewer wins, and fill one-texel holes from neighbours. The normals are turned towards the new
view, as the bake turns them towards its own. Then count the view's own texels that are not
reproduced within a tolerance (depth, albedo, AO in 8-bit steps; normal in degrees; coverage
in steps):

| tolerance | depth | albedo | AO | normal | coverage |
|---|---|---|---|---|---|
| strict | 2 | 4 | 8 | 10° | 16 |
| loose | 6 | 12 | 24 | 25° | 48 |
| very loose | 16 | 32 | 64 | 60° | 96 |

Check: a view warped into itself comes back exactly (0.0% not reproduced, every plant).

Share of the other views' covered texels **not** reproduced, with 9 and 36 key views. In
brackets, the share failing each test (a texel can fail several):

| plant | 9 keys, strict | 9 keys, loose | 9 keys, very loose | 36 keys, very loose | 4 x 4 blocks still to send (36 keys, very loose) |
|---|---|---|---|---|---|
| English oak | 99% | 91% | 59% | 43% (depth 9, AO 15, normal 13, coverage 22) | 96% |
| Norway spruce | 100% | 94% | 59% | 43% (depth 11, AO 16, normal 12, coverage 21) | 98% |
| Silver birch | 100% | 94% | 60% | 43% (depth 14, AO 15, normal 13, coverage 18) | 97% |
| Heather | 100% | 97% | 68% | 47% (depth 25, AO 20, normal 12, coverage 11) | 98% |
| Tall grass | 99% | 90% | 66% | 53% (depth 28, AO 20, normal 16, coverage 17, nothing landed 3) | 96% |

**The possible saving is nil.** Even at the very loose tolerance, 96 to 98% of the 4 x 4
blocks with plant in them hold a texel that has to be sent, so all of level 0 would still go
(97 to 99% of its blocks, key views included). The views of a crown are not views of one
surface: each texel is the average of the leaves along that view's own column through the
crown, so its depth, normal, AO and coverage all change with the view, not just its colour. The
survey's estimate of 5 to 20 times fewer texels assumed a surface.

What the tolerances cost in the picture, if the reproduced texels were taken from the warp and
the rest sent as patches (level 0 only, levels 1+ as the cache; L-1 / L0 / L0.4 dB, 9 keys):
strict 59 to 83 dB; loose 38 to 47; very loose 23 to 37, at or below the noise floor.

![a view between keys, spruce](images/keyviews9_warp_norway_spruce.png)

(the view's own albedo; the 3 nearest of 9 key views warped into it; in red the texels not
reproduced at the very loose tolerance, grey those that are)

![9 key views, very loose, spruce](images/keyviews9_veryloose_norway_spruce.png)

### F4. The near technique's reduced meshes

`assets-study near <pack>`, on the near session's `near_NN.bin` (`web/tools/near_lods.py` on
its branch): 625.0 MB for the eight plants.

| | MB | error |
|---|---|---|
| as stored | 625.0 | |
| brotli -11 of the files | 200.8 | none |
| zstd -19 of the files | 254.2 | none |
| arrays split into streams (positions, normals, uv, indices), floats byte-shuffled, brotli | 198.9 | none |
| + indices as u16 where a level's vertices fit | 199.0 | none |
| + indices delta-coded (zig-zag) | **188.8** | none |
| + positions in 0.1 mm steps from each chunk's corner, uv in 1/65536 | **105.6** | positions 0.05 mm at most, uv 7.6e-6 |
| + positions in 0.5 mm steps, uv in 1/16384 | **91.1** | positions 0.25 mm at most, uv 3.1e-5 |

Bytes as stored by level: modelled detail 47%, 1 mm merge cells 16%, 2 mm 14%, 4 mm 11%,
8 mm 7%, the rest 5%. The near session reports that a tree at 15 m on a 1080-row screen uses
the 4 to 8 mm levels at its default `k=1`. **Not shipping the modelled level and the 1 mm
level would remove 63% before compression.** That is lossy only for a camera within a few
metres of a tree, which was not measured here. The quantised positions are 1/20 to 1/4 of the
finest merge cell. Their picture was not drawn; at 0.25 mm they are under a tenth of a pixel
for anything beyond 1 m on a 1080-row screen.

Mesh textures (`tex_*.bin`, BC7, 2048 texels a side): 148.2 MB, brotli 99.5, zstd 105.8.

### What this adds to the recipes

- Serve atlases, terrain and scenes with `Content-Encoding: br` (or zstd: 4% larger, faster
  to decode). Proven identical in the browser.
- No KTX2/Basis for the desktop: it changes the picture and is not smaller than brotli'd BC.
- No key-view pruning.
- Near meshes for the eight plants: 189 MB losslessly. About 90 to 106 MB with sub-millimetre
  quantisation (an option; picture not drawn). Leaving out the two finest levels would take
  roughly a further half (lossy near the camera; not measured).

## What was not verified

- **In the browser** only the follow-up's F1 ran: the compressed pack's download, load and
  pictures. Everything else in this report is on the CPU. Lookup costs are one CPU thread of
  native code. The field unsplit in WASM, a WebGPU compute BC encoder and per-file upload times
  are untested. The bandwidth limit is the study's server, not a real network.
- **The pictures are from a CPU port with simple lighting**, not the engine: no shadow rays
  (which read the atlas one level finer), no bounce light, no TAA, no leaf tint or seasons.
  The port was checked by eye against the bake's own frames, not against an engine capture.
- **Every non-BC format and codec was encoded from BC-decoded texels.** Their errors are upper
  bounds for a pack made from the uncompressed bake.
- **How wrong today's 144 views are between frames** cannot be read from the cache.
- **KTX2 / Basis Universal** (follow-up F2): three plants. XUASTC on the heather only (it
  failed on the large images). Phone colour is judged by the transcoder's RGBA decode, not
  decoded from ETC2/ASTC blocks.
- **Key views** (follow-up F3): level 0 only, one warp scheme (3 nearest keys, nearest-wins,
  one-texel hole fill). A smarter warp could reproduce more texels, but the depth, AO and
  coverage disagreement is in the data, not the warp.
- **Near meshes** (follow-up F4): sizes only; the quantised meshes were not drawn.
- **ASTC** at astcenc's medium preset (thorough checked on two variants: the same); **BC7**
  only with the engine's two-mode encoder.
- **Per-frame crops and sparse storage**: sizes computed from the coverage, no shader written.
- **The learned decoder**: one plant, 1200 steps on the CPU. A longer training or a larger
  network was not tried.
- **The 221-variant totals** in section 11 are scaled from the 8-variant shares, not measured.
  The 33-variant totals are measured.
- **The lawn atlas** and the 188 variants outside the set's species were not examined beyond
  their sizes.
- The engine's numbers per variant (radius, square frame) are rebuilt in `src/cache.rs` from
  the species packs following `catalog.rs` and `renderer.rs`; they reproduce the cache's frame
  sizes where those are not cropped, but were not compared with a running engine.

## Running it

```
cargo run --release -- info                 # the set
cargo run --release -- lossless             # section 1 (and work/lossless.tsv for recipes.py)
cargo run --release -- lossless-species     # the 33-variant pack
cargo run --release -- crop                 # 2
cargo run --release -- reduce               # 3, 4, 5
cargo run --release -- views                # 6
cargo run --release -- formats <variants>   # 7 (ASTCENC_DLL: an astcenc shared library)
cargo run --release -- codecs <variants>    # 8, 9 (needs ffmpeg)
cargo run --release -- predict | pca | cost | variants | far | mipcheck | keyviews
cargo run --release -- encode-pack <pack> ../packs/temperate8; python bench_enc.py --encoding br --run NAME --scene 1m   # F1
cargo run --release -- basis-dump <variants>; node basis.cjs <basis dir> work/basis <modes> <lines of list.txt>; cargo run --release -- basis-judge <variants>   # F2
cargo run --release -- near <a pack with near_NN.bin>   # F4
cargo run --release -- dump <variant>; python neural.py <variant>; cargo run --release -- judge-planes <variant> d4c8h32
python recipes.py work/lossless_species.tsv; python summarize.py work/reduce.md
```

`SI_ROOT` (default `D:/SmartImposter`) is where `assets/` is. The cache is only read. Output
goes to `work/` (not committed) and `images/`.
