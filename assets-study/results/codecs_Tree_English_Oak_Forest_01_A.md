
### Shrub_Heather_01_A

Level 0 of albedo+AO, normal and depth+coverage is 0.80 MB as BC blocks under brotli; the visibility chain (0.12 MB under brotli) is in every row's disk size.

| option | disk MB | GPU MB | albedo | AO | normal ° | depth | coverage | vis | L-1 dB | L0 dB | L0.4 dB | L0.6 dB | L1 dB | L2 dB | L3 dB |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| (noise floor: the cache's own atlas, other random numbers) | | | | | | | | | 30.9 | 28.8 | 27.4 | 29.5 | 28.2 | 31.5 | 33.7 |
| level 0 as the cache, mips rebuilt from it in the browser, BC | 0.92 | 5.72 | 0.66 | 0.00 | 0.01 | 0.05 | 0.00 | 0.00 | 63.6 | 63.6 | 49.5 | 30.3 | 29.9 | 32.8 | 46.9 |
| PNG, then BC (colour 0.51, AO 0.32, normal 0.62, depth 0.24, coverage 0.14 MB; decoded in 7.6 s) | 1.95 | 5.72 | 0.66 | 0.00 | 0.01 | 0.05 | 0.00 | 0.00 | 44.5 | 45.9 | 43.9 | 30.3 | 29.9 | 32.8 | 46.9 |
| PNG, kept uncompressed on the GPU | 1.95 | 22.89 | 0.28 | 0.26 | 0.27 | 0.25 | 0.08 | 0.00 | 36.4 | 37.0 | 36.4 | 30.3 | 29.5 | 29.7 | 39.1 |
| WebP lossless, then BC (colour 0.29, AO 0.28, normal 0.52, depth 0.20, coverage 0.11 MB; decoded in 10.1 s) | 1.52 | 5.72 | 0.66 | 0.00 | 0.01 | 0.05 | 0.00 | 0.00 | 44.5 | 45.9 | 43.9 | 30.3 | 29.9 | 32.8 | 46.9 |
| WebP q95, coverage lossless, then BC (colour 0.15, AO 0.22, normal 0.40, depth 0.13, coverage 0.11 MB; decoded in 9.0 s) | 1.12 | 5.72 | 3.98 | 1.05 | 1.17 | 1.46 | 0.00 | 0.00 | 27.6 | 30.0 | 29.8 | 28.9 | 29.5 | 32.6 | 49.2 |
| WebP q85, coverage lossless, then BC (colour 0.07, AO 0.17, normal 0.29, depth 0.08, coverage 0.11 MB; decoded in 7.7 s) | 0.83 | 5.72 | 6.52 | 3.31 | 3.65 | 3.33 | 0.00 | 0.00 | 23.2 | 25.3 | 26.1 | 27.9 | 28.9 | 30.8 | 47.6 |
| WebP q70, coverage lossless, then BC (colour 0.03, AO 0.13, normal 0.22, depth 0.05, coverage 0.11 MB; decoded in 1.1 s) | 0.66 | 5.72 | 8.00 | 6.68 | 6.77 | 5.63 | 0.00 | 0.00 | 20.8 | 23.0 | 24.4 | 26.1 | 26.8 | 33.0 | 45.8 |
| AVIF crf 10, coverage lossless, then BC (colour 0.23, AO 0.21, normal 0.37, depth 0.11, coverage 0.11 MB; decoded in 1.0 s) | 1.15 | 5.72 | 1.86 | 1.33 | 1.57 | 1.84 | 0.00 | 0.00 | 26.9 | 28.3 | 29.3 | 28.4 | 28.4 | 32.2 | 45.7 |
| AVIF crf 20, coverage lossless, then BC (colour 0.15, AO 0.17, normal 0.29, depth 0.08, coverage 0.11 MB; decoded in 0.9 s) | 0.91 | 5.72 | 3.55 | 3.07 | 3.51 | 3.25 | 0.00 | 0.00 | 23.7 | 25.8 | 26.3 | 27.9 | 28.3 | 31.7 | 46.9 |
| AVIF crf 20, coverage lossless, kept uncompressed on the GPU | 0.91 | 22.89 | 3.37 | 2.92 | 3.21 | 2.96 | 0.08 | 0.00 | 24.0 | 26.4 | 26.7 | 28.8 | 28.2 | 30.6 | 39.6 |
| AVIF crf 30, coverage lossless, then BC (colour 0.09, AO 0.14, normal 0.22, depth 0.05, coverage 0.11 MB; decoded in 0.7 s) | 0.71 | 5.72 | 5.61 | 6.09 | 6.27 | 5.09 | 0.00 | 0.00 | 21.1 | 23.3 | 24.4 | 26.5 | 27.1 | 31.0 | 45.6 |
| AVIF crf 40, coverage lossless, then BC (colour 0.03, AO 0.09, normal 0.13, depth 0.02, coverage 0.11 MB; decoded in 0.9 s) | 0.50 | 5.72 | 8.09 | 11.22 | 11.62 | 7.87 | 0.00 | 0.00 | 19.2 | 20.7 | 21.7 | 25.3 | 25.6 | 29.3 | 41.6 |
| AV1 video over the views crf 10, coverage lossless, then BC (colour 0.22, AO 0.21, normal 0.37, depth 0.11, coverage 0.11 MB; decoded in 0.8 s) | 1.13 | 5.72 | 2.23 | 1.37 | 1.60 | 2.00 | 0.00 | 0.00 | 26.8 | 28.4 | 28.9 | 28.5 | 28.8 | 32.2 | 46.9 |
| AV1 video over the views crf 20, coverage lossless, then BC (colour 0.15, AO 0.17, normal 0.29, depth 0.07, coverage 0.11 MB; decoded in 0.8 s) | 0.91 | 5.72 | 4.12 | 3.17 | 3.64 | 3.65 | 0.00 | 0.00 | 23.5 | 25.4 | 26.0 | 28.3 | 28.6 | 30.4 | 43.6 |
| AV1 video over the views crf 30, coverage lossless, then BC (colour 0.07, AO 0.14, normal 0.22, depth 0.04, coverage 0.11 MB; decoded in 8.5 s) | 0.70 | 5.72 | 6.25 | 6.33 | 6.57 | 5.74 | 0.00 | 0.00 | 20.8 | 22.3 | 23.6 | 27.3 | 27.2 | 32.2 | 44.2 |
| AV1 video over the views crf 40, coverage lossless, then BC (colour 0.02, AO 0.09, normal 0.12, depth 0.02, coverage 0.11 MB; decoded in 7.9 s) | 0.48 | 5.72 | 8.71 | 11.90 | 12.74 | 8.55 | 0.00 | 0.00 | 19.0 | 20.5 | 21.2 | 25.4 | 25.3 | 32.4 | 42.6 |
| AV1, every view a key frame, crf 20 (no prediction between views), then BC (colour 0.16, AO 0.18, normal 0.31, depth 0.09, coverage 0.11 MB; decoded in 8.5 s) | 0.97 | 5.72 | 3.43 | 3.09 | 3.51 | 3.17 | 0.00 | 0.00 | 23.7 | 26.5 | 27.0 | 27.8 | 27.6 | 31.5 | 46.8 |

### Tree_English_Oak_Forest_01_A

Level 0 of albedo+AO, normal and depth+coverage is 3.06 MB as BC blocks under brotli; the visibility chain (0.44 MB under brotli) is in every row's disk size.

| option | disk MB | GPU MB | albedo | AO | normal ° | depth | coverage | vis | L-1 dB | L0 dB | L0.4 dB | L0.6 dB | L1 dB | L2 dB | L3 dB |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| (noise floor: the cache's own atlas, other random numbers) | | | | | | | | | 34.6 | 33.4 | 33.1 | 35.3 | 35.3 | 37.9 | 39.7 |
| level 0 as the cache, mips rebuilt from it in the browser, BC | 3.50 | 38.29 | 0.29 | 0.00 | 0.01 | 0.17 | 0.00 | 0.00 | 46.7 | 45.9 | 47.0 | 35.2 | 36.6 | 41.2 | 47.7 |
| PNG, then BC (colour 1.82, AO 1.21, normal 2.32, depth 0.73, coverage 0.85 MB; decoded in 1.9 s) | 7.37 | 38.29 | 0.29 | 0.00 | 0.01 | 0.17 | 0.00 | 0.00 | 37.5 | 38.3 | 39.1 | 35.2 | 36.6 | 41.2 | 47.7 |
| PNG, kept uncompressed on the GPU | 7.37 | 153.17 | 0.27 | 0.26 | 0.26 | 0.24 | 0.07 | 0.00 | 35.0 | 36.1 | 36.8 | 32.3 | 32.9 | 36.5 | 39.0 |
| WebP lossless, then BC (colour 0.91, AO 0.98, normal 1.92, depth 0.59, coverage 0.60 MB; decoded in 2.5 s) | 5.44 | 38.29 | 0.29 | 0.00 | 0.01 | 0.17 | 0.00 | 0.00 | 37.5 | 38.3 | 39.1 | 35.2 | 36.6 | 41.2 | 47.7 |
| WebP q95, coverage lossless, then BC (colour 0.36, AO 0.80, normal 1.51, depth 0.29, coverage 0.60 MB; decoded in 2.1 s) | 4.00 | 38.29 | 2.98 | 1.07 | 1.15 | 1.28 | 0.00 | 0.00 | 31.2 | 32.4 | 33.5 | 34.6 | 35.5 | 41.7 | 48.2 |
| WebP q85, coverage lossless, then BC (colour 0.13, AO 0.60, normal 1.10, depth 0.16, coverage 0.60 MB; decoded in 1.4 s) | 3.02 | 38.29 | 4.70 | 3.34 | 3.59 | 2.88 | 0.00 | 0.00 | 27.0 | 28.6 | 30.1 | 33.1 | 33.9 | 39.8 | 45.6 |
| WebP q70, coverage lossless, then BC (colour 0.07, AO 0.47, normal 0.83, depth 0.10, coverage 0.60 MB; decoded in 2.3 s) | 2.51 | 38.29 | 5.43 | 7.11 | 7.27 | 3.86 | 0.00 | 0.00 | 25.3 | 27.3 | 28.3 | 31.9 | 33.0 | 39.8 | 44.3 |
| AVIF crf 10, coverage lossless, then BC (colour 0.47, AO 0.74, normal 1.36, depth 0.21, coverage 0.60 MB; decoded in 1.6 s) | 3.83 | 38.29 | 2.01 | 1.36 | 1.47 | 1.58 | 0.00 | 0.00 | 29.8 | 31.5 | 32.2 | 34.3 | 34.9 | 40.5 | 47.3 |
| AVIF crf 20, coverage lossless, then BC (colour 0.23, AO 0.60, normal 1.08, depth 0.12, coverage 0.60 MB; decoded in 1.6 s) | 3.07 | 38.29 | 3.55 | 3.02 | 3.23 | 2.53 | 0.00 | 0.00 | 27.6 | 29.6 | 30.8 | 33.2 | 34.1 | 39.0 | 45.7 |
| AVIF crf 20, coverage lossless, kept uncompressed on the GPU | 3.07 | 153.17 | 3.19 | 2.91 | 3.13 | 2.43 | 0.07 | 0.00 | 27.5 | 29.5 | 30.7 | 31.4 | 32.0 | 36.4 | 38.9 |
| AVIF crf 30, coverage lossless, then BC (colour 0.10, AO 0.47, normal 0.83, depth 0.07, coverage 0.60 MB; decoded in 1.2 s) | 2.51 | 38.29 | 4.61 | 6.00 | 6.15 | 3.70 | 0.00 | 0.00 | 25.5 | 27.4 | 28.5 | 31.5 | 32.2 | 39.3 | 44.5 |
| AVIF crf 40, coverage lossless, then BC (colour 0.04, AO 0.32, normal 0.53, depth 0.03, coverage 0.60 MB; decoded in 1.1 s) | 1.96 | 38.29 | 5.52 | 11.10 | 11.43 | 5.30 | 0.00 | 0.00 | 23.4 | 25.0 | 26.0 | 29.9 | 30.8 | 36.4 | 44.6 |
| AV1 video over the views crf 10, coverage lossless, then BC (colour 0.42, AO 0.72, normal 1.34, depth 0.19, coverage 0.60 MB; decoded in 1.1 s) | 3.72 | 38.29 | 2.47 | 1.41 | 1.52 | 1.77 | 0.00 | 0.00 | 29.5 | 31.2 | 32.3 | 34.3 | 35.0 | 41.2 | 47.0 |
| AV1 video over the views crf 20, coverage lossless, then BC (colour 0.18, AO 0.59, normal 1.07, depth 0.11, coverage 0.60 MB; decoded in 1.2 s) | 2.99 | 38.29 | 3.98 | 3.21 | 3.42 | 2.90 | 0.00 | 0.00 | 27.0 | 28.7 | 29.9 | 33.0 | 33.3 | 39.3 | 43.6 |
| AV1 video over the views crf 30, coverage lossless, then BC (colour 0.07, AO 0.46, normal 0.82, depth 0.06, coverage 0.60 MB; decoded in 1.0 s) | 2.45 | 38.29 | 4.89 | 6.31 | 6.50 | 4.14 | 0.00 | 0.00 | 24.8 | 26.7 | 28.1 | 31.6 | 32.7 | 38.2 | 46.0 |
| AV1 video over the views crf 40, coverage lossless, then BC (colour 0.03, AO 0.30, normal 0.49, depth 0.03, coverage 0.60 MB; decoded in 0.9 s) | 1.89 | 38.29 | 5.68 | 11.83 | 12.44 | 5.77 | 0.00 | 0.00 | 23.1 | 24.7 | 25.8 | 29.3 | 29.9 | 36.8 | 45.2 |
| AV1, every view a key frame, crf 20 (no prediction between views), then BC (colour 0.26, AO 0.62, normal 1.12, depth 0.14, coverage 0.60 MB; decoded in 0.9 s) | 3.17 | 38.29 | 3.49 | 2.98 | 3.18 | 2.46 | 0.00 | 0.00 | 27.7 | 29.6 | 30.5 | 33.2 | 33.4 | 40.1 | 46.5 |
