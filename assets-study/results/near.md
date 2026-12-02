| file | as stored MB | brotli -11 | zstd -19 | split streams, shuffled, brotli | + indices u16 where they fit | + indices delta coded | positions to 0.1 mm, uv to 1/65536 | positions to 0.5 mm, uv to 1/16384 | worst position error (0.1 / 0.5 mm) |
|---|---|---|---|---|---|---|---|---|---|
| near_00.bin | 27.2 | 9.2 | 10.4 | 9.5 | 9.5 | 8.9 | 4.5 | 3.6 | 0.050 / 0.250 mm (uv 7.6e-6 / 3.1e-5) |
| near_01.bin | 255.5 | 81.9 | 108.6 | 77.8 | 77.8 | 74.2 | 41.4 | 35.5 | 0.051 / 0.251 mm (uv 7.6e-6 / 3.1e-5) |
| near_02.bin | 15.1 | 5.2 | 6.0 | 5.7 | 5.7 | 5.4 | 3.0 | 2.7 | 0.050 / 0.250 mm (uv 7.6e-6 / 3.1e-5) |
| near_03.bin | 25.6 | 7.6 | 9.0 | 9.1 | 9.2 | 8.5 | 4.9 | 4.3 | 0.052 / 0.251 mm (uv 7.6e-6 / 3.1e-5) |
| near_04.bin | 17.3 | 5.6 | 6.7 | 6.4 | 6.4 | 6.0 | 3.5 | 3.0 | 0.051 / 0.252 mm (uv 7.6e-6 / 3.1e-5) |
| near_05.bin | 208.9 | 65.9 | 83.3 | 63.0 | 63.1 | 60.0 | 32.5 | 28.4 | 0.051 / 0.252 mm (uv 7.6e-6 / 3.1e-5) |
| near_06.bin | 73.6 | 24.8 | 29.6 | 26.9 | 26.8 | 25.4 | 15.5 | 13.4 | 0.051 / 0.251 mm (uv 7.6e-6 / 3.1e-5) |
| near_07.bin | 1.8 | 0.5 | 0.6 | 0.5 | 0.5 | 0.5 | 0.3 | 0.3 | 0.050 / 0.250 mm (uv 7.6e-6 / 3.1e-5) |
| all | 625.0 | 200.8 | 254.2 | 198.9 | 199.0 | 188.8 | 105.6 | 91.1 | |

Bytes as stored by level (vertices + indices of the distinct chunks; a level that repeats the one before is stored once):

| merge cell | vertices MB | indices MB | share |
|---|---|---|---|
| as modelled | 181.1 | 112.2 | 47% |
| 1 mm | 59.8 | 38.0 | 16% |
| 2 mm | 53.7 | 31.0 | 14% |
| 4 mm | 48.4 | 22.4 | 11% |
| 8 mm | 31.1 | 13.5 | 7% |
| 16 mm | 11.7 | 5.3 | 3% |
| 32 mm | 6.2 | 3.9 | 2% |
| 64 mm | 2.5 | 1.6 | 1% |
| 128 mm | 1.4 | 0.3 | 0% |

Mesh textures (`tex_*.bin`, BC7, 8 files): 148.2 MB as stored, brotli -11 99.5 MB, zstd -19 105.8 MB.
