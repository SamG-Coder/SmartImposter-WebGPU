
All variants in work/lossless_species.tsv: 33 variants

| recipe | brotli -11 MB | zstd -19 MB | GPU MB (BC) |
|---|---|---|---|
| A. everything, as the cache | 243.4 | 255.7 | 1392.9 |
| B. albedo+AO and normal from level 1; depth+coverage and visibility whole | 135.0 | 141.9 | 748.5 |
| C. as B, visibility from its level 1 too | 119.7 | 125.6 | 667.9 |
| D. levels 1 and up (half resolution) | 71.5 | 75.2 | 345.7 |
| E. levels 2 and up (quarter resolution: the engine's base atlas) | 20.8 | 21.9 | 84.0 |
| F. levels 3 and up (eighth resolution) | 5.5 | 5.8 | 18.5 |
| G. levels 3 and up, 36 of 144 views | 1.4 | 1.5 | 4.6 |
| H. levels 3 and up, 16 of 144 views | 0.6 | 0.6 | 2.1 |

Per species (recipe A / B / D, brotli -11 MB):

| species | variants | A | B | D | GPU MB (A) |
|---|---|---|---|---|---|
| Shrub_Heather_01 | 6 | 4.7 | 2.7 | 1.5 | 22 |
| Tall_Grass_Patch | 3 | 7.1 | 4.2 | 2.4 | 48 |
| Tree_Baltic_Pine_01 | 4 | 31.9 | 17.4 | 9.4 | 213 |
| Tree_Common_Hazel_01 | 4 | 35.6 | 19.4 | 10.5 | 236 |
| Tree_English_Oak_Forest_01 | 4 | 29.3 | 16.5 | 8.7 | 157 |
| Tree_European_Beech_01 | 4 | 50.0 | 28.1 | 14.8 | 322 |
| Tree_Norway_Spruce_01 | 4 | 45.9 | 25.3 | 13.0 | 195 |
| Tree_Silver_Birch_01 | 4 | 38.8 | 21.4 | 11.2 | 200 |

Per variant (recipe A / B / C / D / E, brotli -11 MB):

| variant | A | B | C | D | E | GPU MB (A) |
|---|---|---|---|---|---|---|
| Shrub_Heather_01_A | 1.28 | 0.71 | 0.63 | 0.39 | 0.12 | 5.7 |
| Shrub_Heather_01_B | 1.04 | 0.58 | 0.52 | 0.32 | 0.10 | 5.7 |
| Shrub_Heather_01_C | 0.63 | 0.36 | 0.32 | 0.20 | 0.06 | 2.5 |
| Shrub_Heather_01_D | 0.60 | 0.35 | 0.31 | 0.19 | 0.06 | 2.5 |
| Shrub_Heather_01_E | 0.58 | 0.34 | 0.30 | 0.19 | 0.06 | 2.5 |
| Shrub_Heather_01_F | 0.59 | 0.35 | 0.31 | 0.19 | 0.06 | 2.5 |
| Tall_Grass_Patch_A | 2.52 | 1.50 | 1.33 | 0.83 | 0.25 | 15.9 |
| Tall_Grass_Patch_B | 2.22 | 1.34 | 1.18 | 0.76 | 0.24 | 15.9 |
| Tall_Grass_Patch_C | 2.34 | 1.40 | 1.24 | 0.78 | 0.24 | 15.9 |
| Tree_Baltic_Pine_01_A | 12.14 | 6.62 | 5.85 | 3.54 | 1.05 | 89.3 |
| Tree_Baltic_Pine_01_B | 7.46 | 4.04 | 3.56 | 2.24 | 0.70 | 53.6 |
| Tree_Baltic_Pine_01_C | 6.06 | 3.32 | 2.93 | 1.77 | 0.51 | 35.0 |
| Tree_Baltic_Pine_01_D | 6.27 | 3.45 | 3.04 | 1.85 | 0.53 | 35.0 |
| Tree_Common_Hazel_01_A | 19.99 | 10.73 | 9.46 | 5.74 | 1.64 | 125.1 |
| Tree_Common_Hazel_01_B | 9.69 | 5.28 | 4.65 | 2.86 | 0.85 | 63.8 |
| Tree_Common_Hazel_01_C | 5.13 | 2.89 | 2.56 | 1.60 | 0.51 | 40.9 |
| Tree_Common_Hazel_01_D | 0.78 | 0.48 | 0.42 | 0.29 | 0.10 | 5.7 |
| Tree_English_Oak_Forest_01_A | 4.89 | 2.80 | 2.49 | 1.52 | 0.48 | 38.3 |
| Tree_English_Oak_Forest_01_B | 8.19 | 4.56 | 4.05 | 2.38 | 0.67 | 35.0 |
| Tree_English_Oak_Forest_01_C | 9.57 | 5.35 | 4.76 | 2.78 | 0.78 | 49.0 |
| Tree_English_Oak_Forest_01_D | 6.67 | 3.75 | 3.32 | 2.02 | 0.59 | 35.0 |
| Tree_European_Beech_01_A | 16.77 | 9.44 | 8.39 | 4.91 | 1.43 | 89.3 |
| Tree_European_Beech_01_B | 14.30 | 7.91 | 7.01 | 4.03 | 1.09 | 49.0 |
| Tree_European_Beech_01_C | 10.42 | 5.92 | 5.25 | 3.18 | 0.98 | 92.0 |
| Tree_European_Beech_01_D | 8.47 | 4.86 | 4.31 | 2.68 | 0.86 | 92.0 |
| Tree_Norway_Spruce_01_A | 13.14 | 7.25 | 6.45 | 3.78 | 1.10 | 53.6 |
| Tree_Norway_Spruce_01_B | 15.01 | 8.18 | 7.26 | 4.18 | 1.12 | 57.9 |
| Tree_Norway_Spruce_01_C | 8.63 | 4.78 | 4.24 | 2.48 | 0.69 | 35.0 |
| Tree_Norway_Spruce_01_D | 9.14 | 5.06 | 4.50 | 2.61 | 0.72 | 49.0 |
| Tree_Silver_Birch_01_A | 7.14 | 3.94 | 3.50 | 2.09 | 0.63 | 38.3 |
| Tree_Silver_Birch_01_B | 14.35 | 7.91 | 7.04 | 4.09 | 1.19 | 92.0 |
| Tree_Silver_Birch_01_C | 9.74 | 5.37 | 4.77 | 2.79 | 0.77 | 35.0 |
| Tree_Silver_Birch_01_D | 7.62 | 4.20 | 3.73 | 2.21 | 0.62 | 35.0 |
