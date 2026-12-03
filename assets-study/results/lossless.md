Set of 8 variants: 455.6 MB of BC blocks.

| form | gzip -9 | zstd -19 | zstd -22 (128 MB window) | brotli -9 | brotli -11 |
|---|---|---|---|---|---|
| blocks as stored | 88.4 MB (19%) | 84.5 MB (19%) | 84.2 MB (18%) | 84.8 MB (19%) | 81.1 MB (18%) |
| fields split | 85.7 MB (19%) | 81.8 MB (18%) | 81.5 MB (18%) | 82.9 MB (18%) | 77.9 MB (17%) |
| fields split, endpoints as differences | 88.1 MB (19%) | 83.9 MB (18%) | 83.6 MB (18%) | 85.1 MB (19%) | 81.2 MB (18%) |

By image (fields split; brotli -11), share of that image's BC bytes:

| variant | albedo+AO | normal | depth+cov | visibility | all |
|---|---|---|---|---|---|
| Tree_English_Oak_Forest_01_A | 11% | 14% | 12% | 15% | 4.9 of 38.3 MB (13%) |
| Tree_European_Beech_01_A | 16% | 21% | 18% | 22% | 16.8 of 89.3 MB (19%) |
| Tree_Silver_Birch_01_A | 17% | 21% | 17% | 21% | 7.1 of 38.3 MB (19%) |
| Tree_Norway_Spruce_01_A | 22% | 28% | 23% | 27% | 13.1 of 53.6 MB (25%) |
| Tree_Baltic_Pine_01_A | 12% | 16% | 12% | 16% | 12.1 of 89.3 MB (14%) |
| Tree_Common_Hazel_01_A | 15% | 19% | 14% | 18% | 20.0 of 125.1 MB (16%) |
| Shrub_Heather_01_A | 21% | 26% | 19% | 28% | 1.3 of 5.7 MB (22%) |
| Tall_Grass_Patch_A | 13% | 18% | 15% | 21% | 2.5 of 15.9 MB (16%) |

By level (the set; fields split):

| level | BC MB | zstd -19 MB | brotli -11 MB |
|---|---|---|---|
| 0 | 342.17 | 57.80 | 55.08 |
| 1 | 85.54 | 16.93 | 16.10 |
| 2 | 21.39 | 5.04 | 4.79 |
| 3 | 5.33 | 1.58 | 1.48 |
| 4 | 1.18 | 0.44 | 0.41 |

Decoding 8.8 MB of blocks on one CPU thread (native code; WebAssembly is slower): zstd 3264 MB/s, brotli 779 MB/s, putting the fields back 3688 MB/s.
