
All variants in work/lossless.tsv: 8 variants

| recipe | brotli -11 MB | zstd -19 MB | GPU MB (BC) |
|---|---|---|---|
| A. everything, as the cache | 77.9 | 81.8 | 455.6 |
| B. albedo+AO and normal from level 1; depth+coverage and visibility whole | 43.0 | 45.2 | 245.0 |
| C. as B, visibility from its level 1 too | 38.1 | 40.0 | 218.7 |
| D. levels 1 and up (half resolution) | 22.8 | 24.0 | 113.4 |
| E. levels 2 and up (quarter resolution: the engine's base atlas) | 6.7 | 7.1 | 27.9 |
| F. levels 3 and up (eighth resolution) | 1.9 | 2.0 | 6.5 |
| G. levels 3 and up, 36 of 144 views | 0.5 | 0.5 | 1.6 |
| H. levels 3 and up, 16 of 144 views | 0.2 | 0.2 | 0.7 |

Per variant (recipe A / B / C / D / E, brotli -11 MB):

| variant | A | B | C | D | E | GPU MB (A) |
|---|---|---|---|---|---|---|
| Shrub_Heather_01_A | 1.28 | 0.71 | 0.63 | 0.39 | 0.12 | 5.7 |
| Tall_Grass_Patch_A | 2.52 | 1.50 | 1.33 | 0.83 | 0.25 | 15.9 |
| Tree_Baltic_Pine_01_A | 12.14 | 6.62 | 5.85 | 3.54 | 1.05 | 89.3 |
| Tree_Common_Hazel_01_A | 19.99 | 10.73 | 9.46 | 5.74 | 1.64 | 125.1 |
| Tree_English_Oak_Forest_01_A | 4.89 | 2.80 | 2.49 | 1.52 | 0.48 | 38.3 |
| Tree_European_Beech_01_A | 16.77 | 9.44 | 8.39 | 4.91 | 1.43 | 89.3 |
| Tree_Norway_Spruce_01_A | 13.14 | 7.25 | 6.45 | 3.78 | 1.10 | 53.6 |
| Tree_Silver_Birch_01_A | 7.14 | 3.94 | 3.50 | 2.09 | 0.63 | 38.3 |
