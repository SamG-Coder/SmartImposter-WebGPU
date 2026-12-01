Snow forks against the plain tree (same mesh, snow added): the error of using the plain tree's image in place of the fork's, and the share of the fork's blocks that are byte-identical to the plain tree's.

| pair | albedo | AO | normal ° | depth | coverage | vis | identical blocks: albedo+AO | normal | depth+cov | visibility |
|---|---|---|---|---|---|---|---|---|---|---|
| Tree_Norway_Spruce_01_A_Snow | 81.91 | 71.42 | 38.50 | 26.03 | 57.53 | 38.08 | 70% | 70% | 70% | 67% |
| Tree_Baltic_Pine_01_C_Snow | 95.98 | 67.55 | 33.39 | 14.52 | 25.74 | 28.45 | 80% | 80% | 81% | 77% |

Variants of a species compressed together (zstd -22, 128 MB window, blocks with fields split) against each on its own:

| species | variants | each on its own | together | saved |
|---|---|---|---|---|
| Tree_English_Oak_Forest_01 | 4 | 30.71 MB | 30.70 MB | 0.0% |
| Tree_Silver_Birch_01 | 4 | 40.66 MB | 40.66 MB | 0.0% |
| Shrub_Heather_01 | 6 | 4.97 MB | 4.97 MB | -0.1% |
| Tall_Grass_Patch | 3 | 7.50 MB | 7.49 MB | 0.0% |

Blocks that occur more than once (level 0, blocks with plant in them only): the share a table of unique blocks would save.

| variant | albedo+AO | normal | depth+cov |
|---|---|---|---|
| Tree_English_Oak_Forest_01_A | 2.2% | 0.0% | 1.1% |
| Tree_Norway_Spruce_01_A | 1.5% | 0.0% | 0.9% |
| Shrub_Heather_01_A | 0.8% | 0.0% | 0.3% |
