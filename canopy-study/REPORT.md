# The forest too far to resolve: models, fits and their errors

Session webgpu-canopy, 2026-12-02. What a pixel that holds many sub-pixel trees should look like,
how much sunlight reaches a point through distant canopy, and what the ground should show where
trees were dropped by thinning: each model fitted or checked against the desktop ray-traced
engine (`D:\SmartImposter-micro\target-dev\release\smart_imposter.exe`, run only in the staging
folder of the `temperate8` pack, under the GPU lock).

The technique built from it is `canopy` (`web/harness/src/techniques/t5_canopy*.rs/.wgsl`,
`canopy_go.wgsl`); its experiment rows are in [`web/RESULTS-canopy.md`](../RESULTS-canopy.md).
Every tool here runs from this folder with `SI_WEB_PACKS` (and, for the desktop, `SI_WEB_STAGE`)
set as `web/README.md` says.

| Tool | What it does |
|---|---|
| `siweb.py` | pack readers (plants, scene, terrain, BC3/BC5 atlases decoded in numpy), cameras, octahedral maps |
| `crowns.py` | per variant from its atlas: covered area over the 144 views, the SGGX fit, the colour and lit-share table the technique embeds (`t5_canopy_tables.bin`) |
| `go_model.py` | the geometric-optical closed form in numpy, and a Monte Carlo count of the same four proportions |
| `go_table.py` | the counted lit share of the seen crown in a stand of opaque spheres (`t5_canopy_golit.bin`) |
| `views.py` | the study's own cameras (flat stands, shadow distances), the desktop's pictures of them, and packs for the harness with those cameras as stations |
| `stand_measure.py` | brute-force counts of the four proportions in the desktop's pictures, and the models against them |
| `stand_wgsl.py` | the WGSL function (through the technique) against the same counts |
| `bench.py` | `run_bench.py` with the technique's switches (`--canopy key-value_...`) and a study pack |
| `bands.py` | a picture difference split by distance from the camera |

Numbers in `results/*.json`; pictures are rebuilt by the tools (`results/desktop`, `results/packs`
and the runs are not in git).

## 0. The equations, checked

The paper survey (branch `claude/webgpu-papers-8928c8`, entries B3, C1, C2, C3, C4, C6) marked
several equations as from memory. What was checked, and how:

| Equation | Survey | Checked against | Result |
|---|---|---|---|
| Li-Strahler / LiSparse: overlap `O = (t - sin t cos t)(sec s' + sec v') / pi`, `cos t = (h/b) sqrt(D^2 + (tan s' tan v' sin phi)^2) / (sec s' + sec v')`, `D^2 = tan^2 s' + tan^2 v' - 2 tan s' tan v' cos phi`, `cos xi'`, `tan t' = (b/r) tan t` | [M] | Montero et al. 2024 (arXiv 2404.15812 v2, section 2.3.2, eqs. 2 to 8, which cite Wanner, Li, Strahler 1995 and Li, Strahler 1992), read in its HTML | **Identical** to the survey's. That paper's defaults: h/b about 2, b/r about 1, cos t clamped to [-1, 1]. |
| Gap and sunlit ground of a Boolean stand: `exp(-lambda pi r^2 sec v')`, `exp(-lambda pi r^2 (sec s' + sec v' - O))` | [M] | Monte Carlo count of randomly placed spheroids (`go_model.py`, 135 cases: 5 stands, 3 suns, 9 views) | Ground seen: mean error 0.014, worst 0.038 of the pixel. Sunlit ground: mean 0.009, worst 0.042. **The closed form is right.** |
| Sunlit share of the seen crown: Li-sparse `(1 + cos xi') / 2`, Li-dense | [M] | the same Monte Carlo | **Not right for a stand.** Li-sparse: mean error 0.054, worst 0.43; Li-dense: mean 0.157, worst 0.50 (it under-lights everything). See section 3. |
| SGGX: `sigma(w) = sqrt(w^T S w)`, `D(m) = 1 / (pi sqrt(det S) (m^T S^-1 m)^2)` | [M] | numerically: the integral of `D(m) max(w.m, 0)` over the sphere against `sigma(w)`, 200,000 samples, for each fitted S | **Consistent** to 0.3 to 0.6% (the sampling noise) for every variant. The paper's PDF was not read (a PDF; not fetched without asking). |
| Maximum mipmaps (Tevs, Ihrke, Seidel 2008) | [V, abstract] | built and run: the hierarchical walk against a walk over every level-0 texel | The same picture (difference 0.02 levels), half the shading cost (section 4). |
| Cook et al. 2007 stochastic simplification | [M] | not used: see section 6 | not checked |
| Bruneton and Neyret 2012 | not read | not read (the publisher's page refuses automated reading; nothing downloaded) | not checked |
| Vicini et al. 2021 non-exponential transmittance | [V, abstract] | the law's family fitted to the desktop (section 2) | see section 2 |

## 1. One tree from far away: covered area by direction, and SGGX

`crowns.py` sums each baked view's coverage x texel area at atlas level 2: the crown's covered
area seen from each of the 144 directions. SGGX says `area(w)^2 = w^T S w`, linear in S's six
numbers, so S is a least-squares fit. The two-number form (S with no tilt, the same in x and z,
which a random turn about the trunk forces) is `area^2 = (a_top cos t)^2 + (a_side sin t)^2`:
the geometric-optical model's spheroid, `a_top = pi r^2`, `a_side = pi r b`.

| Variant | a_top m^2 | a_side m^2 | SGGX worst / r.m.s. | two numbers worst / r.m.s. |
|---|---|---|---|---|
| Heather (shrub) | 0.43 | 0.31 | 4.6% / 2.0% | 7.7% / 3.6% |
| Baltic pine | 15.1 | 18.2 | 7.4% / 3.1% | 7.3% / 3.4% |
| Common hazel | 5.7 | 4.2 | 4.2% / 1.5% | 8.8% / 3.3% |
| English oak | 10.8 | 15.4 | **30.9%** / 6.1% | 31.0% / 6.1% |
| European beech | 72.1 | 60.6 | 5.0% / 2.0% | 6.9% / 2.9% |
| Norway spruce | 47.7 | 86.1 | 14.1% / 3.0% | 14.5% / 3.2% |
| Silver birch | 17.7 | 27.4 | 17.0% / 3.7% | 17.2% / 3.8% |
| Wild grass patch | 2.35 | 1.02 | **121%** / 59% | 122% / 59% |

- For every tree the worst view is the one looking almost straight down (84 degrees). Seen from
  above, oak, spruce and birch cover less than any ellipsoid through their side areas can: the
  area dips at the zenith and an ellipsoid's projected area cannot dip. Everywhere else the fit
  is within a few percent.
- The full six-number S buys almost nothing over two numbers (the trees are nearly symmetric
  about the trunk), so the technique keeps `a_top` and `a_side` per variant.
- Grass is a flat patch lying on the ground: not a volume, and SGGX does not describe it. It is
  not a tree and the far model does not use it.

**Verdict.** As the covered area of a sub-pixel crown by direction, SGGX (two numbers) is good
to 3 to 6% r.m.s. and is what the model uses for `a_top`, `a_side`. As the *colour* of a crown by
view and sun it says nothing by itself: the microflake phase function would have to stand in
for the desktop's impostor lighting (normals, spread, transmission, Fresnel sheen, baked
occlusion), and it would be a different picture. The table of section 3 is the desktop's own
lighting averaged; that is what is used.

## 2. Light through canopy: which transmittance law

The desktop's crowns are not opaque. Its shadow ray marches the impostor view that faces the sun
and is blocked at each crossing of the baked surface with probability equal to the coverage
there, again every 0.12 crown radii deeper (`impostor.rint`): inside one crown that is an
exponential law in depth (`(1 - c)^layers`). Across a stand the question is how the chance of
reaching the ground falls with the number of crowns a ray crosses, x = a_top sec t' (the stand's
SGGX projected area per square metre of ground).

**Measured** in the desktop's pictures of two flat stands (section 3 has how they are counted):
the share of ground seen, over 84 views (2 stands x 14 views x 3 sun elevations), against x,
for the family `gap(x) = (1 - g x)^(1/g)` (g = 0 exponential, g = 1 linear, the continuum of
Vicini et al. 2021):

| Law | x scale | ground seen: mean error | worst |
|---|---|---|---|
| exponential, x from the atlases as measured | 1 | 0.045 | 0.23 |
| linear, x as measured | 1 | 0.167 | 0.46 |
| best g, x as measured | 1 | 0.040 (g = +0.10) | 0.26 |
| exponential, x scaled | 1.10 | **0.037** | 0.26 |
| linear, x scaled | 0.60 | 0.097 | 0.35 |

**Light through sparse canopy falls off exponentially, not linearly.** The desktop's forest is
grown from jittered candidates 5.5 m apart, but thinned and mixed by suitability, so the crowns
are close to randomly placed at the scale of their own size: the linear law, which would hold if
crowns never overlapped, misses by four times as much. The best fit is exponential in the
crossings measured off the atlases, scaled by 1.10 (a 10% larger effective crown). The worst
cases (0.23 to 0.26) are grazing views at 72 degrees, where the counted square is only a few
hundred pixels tall and the stand's edge is in it.

The same law for the sun reaching the ground (nadir views, the sun's crossings):

| Stand | sun zenith | desktop | exponential | linear |
|---|---|---|---|---|
| mixed (a_top 0.40) | 28 | 0.630 | 0.625 | 0.530 |
| mixed | 52 | 0.473 | 0.486 | 0.279 |
| mixed | 70 | 0.363 | 0.260 | 0.000 |
| beech (a_top 1.24) | 28 | 0.349 | 0.257 | 0.000 |
| beech | 52 | 0.095 | 0.160 | 0.000 |
| beech | 70 | 0.037 | 0.043 | 0.000 |

The technique's default is the exponential law with the measured crossings (`law-0`); the
fitted scale is a switch (`dense-1.1`) and was measured in RESULTS-canopy.md.

## 3. The geometric-optical model against the desktop

**The stands.** Two flat pieces of the `1m` forest found by searching the scene file
(100 m cells, a plane fitted to the terrain) (slope 2.2% and 4.9%, height residual 1.1 and 1.5 m r.m.s.), counted over a 140 m
square in the middle (`stand_measure.py`; trees up to 25 m outside it count towards its density):

| Stand | trees / ha | a_top | a_side | crown centre h | half height b | mix |
|---|---|---|---|---|---|---|
| mixed (-2200, -1800) | 178 | 0.40 | 0.47 | 10.7 m | 6.6 m | 297 pine, 204 birch, 74 beech, 62 oak, 5 spruce |
| beech (-2100, 1900) | 182 | 1.24 | 1.06 | 12.2 m | 7.6 m | 603 beech, 49 others |

(The hazel under them, a third of the trees, has a 650 m draw distance; the cameras stand 800 m
away, so the desktop does not draw it and the counts and the model both leave it out.)

**The counts.** For each of 14 view directions (zenith 3 to 72 degrees, the sun ahead, beside
and behind the viewer, and the hotspot) and 3 sun elevations (20, 38, 62 degrees), the desktop
rendered the stand 800 m away in its LOD view (impostors red, ground grey, each times
`0.35 + 0.65 n.l x sun`) and its sun-visibility view, 32 frames accumulated. A pixel's tree
share is unmixed from the LOD view's red minus green (only the tree has it) with the brightness
of each part taken from the pixel's sun value; weighted by the sun visibility this gives the four
proportions directly: `k_c = mean(tree x sun)`, `k_t = mean(tree x (1 - sun))`,
`k_g = mean(ground x sun)`, `k_z` the rest. (A hard threshold instead of the unmixing changes the
tree share by 0.03 on average.) 84 views, at least 7,600 pixels each.

**Ground seen and sunlit ground.** The closed form (section 0) with the stand's own numbers and
no fitting:

| | mean error | worst | bias |
|---|---|---|---|
| ground seen (k_g + k_z) | 0.045 | 0.23 | +0.006 |
| sunlit ground k_g | 0.043 | 0.17 | +0.009 |

**Sunlit crown.** Here the published forms fail against the desktop:

| Sunlit share of the seen crown, k_c / (k_c + k_t) | mean error | worst | bias |
|---|---|---|---|
| Li-sparse `(1 + cos xi') / 2` | 0.349 | 0.83 | +0.337 |
| Li-dense | 0.13 (of the pixel, k_c) | 0.51 | +0.10 |
| the atlas table, one crown alone (`crowns.py`) | 0.189 | 0.60 | +0.166 |
| atlas table x (opaque spheres counted in the stand / alone) (`go_table.py`) | 0.226 | 0.82 | +0.213 |
| **atlas table x exp(-0.39 x the sun's crossings), hotspot kept** | **0.091** | 0.38 | **-0.019** |

- Li-sparse assumes a lit hemisphere of an opaque crown. The desktop's crowns are porous: the
  eye sees into them, and the inside is shaded. Measured, a desktop crown standing alone is lit
  over 50 to 70% of its covered area even with the sun behind the viewer (`crowns.py`, section 5).
- Counting opaque spheres in a stand (`go_table.py`, 7 cover values x 6 suns x 8 views x 6
  azimuths) shows that mutual shading *raises* the lit share of the seen crown as the stand
  closes (at 60 degrees view, sun behind the crowns: 0.48 alone, 0.87 at cover 2.2): neighbours
  hide the shaded flanks and leave the lit tops. The desktop does the opposite: its denser beech
  stand is *less* lit than the mixed one. So in the desktop the neighbours' effect is light lost
  on the way in, not flanks hidden on the way out, and an opaque-crown model cannot represent it.
- The model used: the crown's own lit share from the atlas table (the desktop's own lighting of
  its own impostor texels, averaged over turns about the trunk, with the tree's own shadow from
  the baked view that faces the sun), times the chance that sunlight reaches it through the
  neighbours, `exp(-k x_sun)`, `x_sun = a_top sec s'`, except towards the hotspot, where the
  viewer sees what the sun sees (weight `0.70 cos^8 g`, g the angle between view and sun).
  k = 0.39 and the hotspot weight are fitted to the 84 views (two numbers for 84 x 2 counts).
  Mixed stand: mean error 0.089, bias -0.012; beech: 0.139, bias -0.121 (the closed beech stand
  is darker than the fit makes it: one k does not serve both densities fully).
- **The hotspot.** Every view with the sun straight behind the camera shows no shaded ground in
  the closed form, which the counts confirm (k_z 0.000 to 0.044). But the desktop's crowns at the
  hotspot are only 47 to 69% lit, where the model's opaque crowns are 100%: the stochastic
  shadow march through porous crowns leaves shade that the viewer sees even from the sun's own
  direction. This is the largest single disagreement and the table's crown term carries it.

**Crown colour.** The desktop's diffuse-only view (debug 10) of the tree pixels against the
table's crowns alone, linear radiance x 255: the table is 20 to 60% too bright in front-lit views
and right to within a level back-lit (`stand_measure.py` prints all 28). That is the same lit
share error as above (the table's crowns are lone crowns); with the stand term the brightness
follows the lit share.

**Two fits of the stand term, and why the technique uses the second.** k = 0.39 is what the
desktop's *sun-visibility* counts want. In the *lit* picture of the benchmark stations it makes
the far forest 7 to 18 levels too dark (RESULTS-canopy.md c09 to c12), while the lone-crown
table alone (k = 0) is a few levels too bright (c08, c19). k = 0.15 (c17) gives the far bands'
smallest error, level with drawing every tree. The two views disagree because the lit picture
carries what debug 5 does not: the table's light is 20 to 60% brighter than the desktop's in
front-lit views (above), its sky light and the leaves' transmission and sheen. Fitting one number
to the picture absorbs the colour error into the stand term; that is a fit, not physics, and is
said plainly in section 7.

**The WGSL function** (`canopy_go.wgsl`, through the technique: the stand cameras drawn with no
tree, `show-1`, so every ground pixel carries the model's four proportions; `stand_wgsl.py`,
run `c22_wgsl_stand`, 28 views at sun 38 degrees, with the default k = 0.15):

| WGSL model minus desktop count | mean error | worst | bias |
|---|---|---|---|
| sunlit crown | 0.053 | 0.21 | -0.042 |
| shaded crown | 0.059 | 0.22 | -0.001 |
| sunlit ground | 0.065 | 0.12 | +0.064 |
| shaded ground | 0.033 | 0.07 | -0.021 |

(The WGSL ground terms read the density map, smoothed over 7 to 14 m texels and with crowns
taken at their stand mean, where the offline counts use the stand's exact sums: hence the +0.06
on sunlit ground against +0.009 offline.)

## 4. Far shadows: a canopy height map with maximum mipmaps

**What it is.** Every always-drawn tree's crown is splatted into a height field over the whole
forest (4,096 texels a side for the 1m scene's 7.4 km square: 1.8 m; 8,192 for the 4m and 16m
scenes: 1.8 and 3.6 m), each texel holding ground height, canopy top, canopy bottom and the
crown's extinction. The extinction is fitted per variant so that the crown's spheroid lets
through from above exactly what its atlas's coverage does: for a spheroid of extinction sigma
and half height b, vertical light gets through on average `2 (1 - e^-c (1 + c)) / c^2`,
c = 2 b sigma (solved by bisection in `t5_canopy.rs`). Crowns smaller than a texel go into one
texel with their extinction scaled to its area. A pyramid of 6 more levels stores the maximum of
ground and canopy top. A shadow ray walks it towards the sun: where the ray is over a texel's
maximum it crosses the whole texel and climbs a level; otherwise it descends; at level 0 it
accumulates `sigma x length` inside the crown layer, and stops at 3 km horizontal reach or at the
highest canopy top. It also stops under the ground (hills shade).

**Against the desktop's sun-visibility view** (debug 5), the same piece of the 4m forest from
0.5, 2 and 8 km, 64 frames accumulated on the desktop (`views.py make-shadow`):

| Run | 0.5 km | 2 km | 8 km | mean (tone) | crowns: ours / desktop | ground: ours / desktop |
|---|---|---|---|---|---|---|
| no shadow (s10) | 145.8 | 106.7 | 70.2 | 107.5 (95.0) | | |
| height field, crowns solid (s11) | 63.4 | 56.1 | 50.3 | 56.6 (45.5) | 13 / 73 (0.5 km) | 69 / 87 |
| height field, crowns let light through (s12) | 47.4 | 38.3 | 34.8 | 40.2 (19.1) | 57 / 73, 57 / 83, 69 / 102 | 85 / 87, 160 / 145, 200 / 186 |
| + the ray starts past its own crown (s14) | 98.1 | 75.5 | 51.4 | 75.0 | 179 / 73 | |
| + a tenth of the way past it (s18, default) | **47.4** | **37.3** | **33.4** | **39.4 (12.4)** | 77 / 73, 80 / 83, 92 / 102 | 85 / 87, 160 / 145, 200 / 186 |

(Mean absolute difference in 8-bit levels of the sun-visibility picture; the crown and ground
columns are the mean sun visibility of tree and ground pixels, x 255.)

- The desktop excludes a tree's own instance from its shadow ray. Our crown is in the height map,
  so a texel's ray first crosses its own crown: the tree shadows itself almost black (s12's
  crowns are 16 to 33 levels too dark). Skipping the whole crown (s14) is far too bright: a
  visible texel lies inside the crown's envelope and the desktop's porous neighbours and its own
  depth do shade it. Starting a tenth of the crown's width towards the sun (s18) matches the
  desktop's crown brightness within 4, 3 and 10 levels. That tenth is fitted, by three captures.
- **What is lost.** At every distance the *tone* (the 16x shrunken pictures) agrees within 12
  levels but the full picture differs by 33 to 47: the desktop's sun visibility is a pattern at
  the scale of leaves and single crowns (each crown's own dapple, the bright and dark sides of
  each tree, every crown's own small shadow at its foot), resolved by 64 frames of stochastic
  shadow rays. The height field holds 1.8 m texels and a mean extinction: its shadows have the
  right darkness on average and soft edges at the scale of a texel, and none of the dapple.
  Within about 1 km this is visible as flatter, softer crowns. Beyond 2 to 3 km a crown is a few
  pixels and the remaining difference is the desktop's per-pixel noise as much as ours.
- **Cost.** The shading pass is 0.4 to 0.7 ms at 1080p (s12, s18), against 0.06 ms for the same
  pass with no shadows. The maximum mipmaps halve it: the same pass walking every level-0 texel
  (s21) costs 1.0 to 1.2 ms for the same picture (difference 0.02 levels).
- Handing the ground's shadow over to the model's sunlit-ground share beyond 1.2 to 3 km (s19)
  changes the sun-visibility picture by under 0.1 level: at that distance the marched shadow
  already averages to the model's value.

## 5. The plain alternative: a table measured from the atlases

`crowns.py` renders each variant's crown, on the CPU, from its own baked views: for 8 view
zeniths x 6 sun zeniths x 7 azimuths, averaged over 8 turns about the trunk, every covered texel
of the nearest view is lit exactly as `common.wgsl shade_plant` lights it, with the sun's
visibility from the baked view nearest the sun, marched as `impostor.rint` does (blocked with
probability = coverage at the crossing and every 0.12 radii deeper). Out of it: covered area,
mean direct light (per unit of sun colour), mean sky light, and the share of the covered crown in
the sun. 87 kB for the pack's 8 variants, embedded in the technique.

One more thing had to be measured: the point comes from one baked view and its sun visibility
from another, and the two views' surfaces disagree. Without allowing for it the lone crown is
lit 100% at the hotspot. Treating the disagreement as noise of 0.12 crown radii r.m.s. brings
the lit share's bias against the desktop counts from +0.22 to +0.16 (scanned over 0, 0.04,
0.08, 0.12, 0.18: 0.234, 0.214, 0.196, 0.189, 0.186 mean error). Most of the rest is the stand
term of section 3.

| | Table | Geometric-optical model |
|---|---|---|
| What it gets right | each species' colour by view and sun, its own shade, its translucency and sheen: the desktop's own lighting | how much ground is seen and sunlit in a stand, and the hotspot of the ground, from density and crown shape alone, closed form |
| What it cannot do | stands (it is one crown alone) | crown colour (needs the table) |
| Error alone, against the desktop | lit share bias +0.16, mean error 0.19 | Li-sparse lit share mean error 0.35; ground terms 0.04 |
| Cost | 48 table reads per pixel (8 variants x 6 interpolation corners; 6 reads in practice, 5 slots) | about 60 arithmetic operations |

So neither stands alone: the technique uses the model for the ground terms and the crown's share
of the pixel, the table for the crown's light, and the fitted stand term between them. The
shading pass with all of it is 0.4 to 0.9 ms at 1080p (RESULTS-canopy.md).

## 6. Where the model takes over from drawn trees

**How the two combine.** Trees are sorted within each of 28 x 28 tiles by a random rank; a tile
draws the first share of its always-drawn trees that its nearest point keeps
(`keep(d) = 1 - smoothstep(d0, d1, d)`, default 2.5 to 4.5 km; the desktop globe's curve,
`4^-levels` beyond 2.4 km, is `thin-1`), and the vertex shader drops a tree whose rank is over the
share kept at its own distance, so the density falls smoothly with no step at tile edges. The
ground under them gets the model for the share left out: crown share `1 - gap(x (1 - keep))`,
coloured by the stand's crowns, over the ground shaded by the model's sunlit-ground share. Kept
trees and model add up because both are draws from the same stand: the drawn ones cover what
they cover, the model fills the gaps with the expected cover of the dropped ones. The trees'
own shadows on the ground come from the height map, which keeps every tree whether drawn or not.
Plants with a draw distance (hazel, heather, grass) are not thinned; they fade as on the desktop
and are not in the model (hazel's shadow is a separate, coarser map, on while it is drawn).

**In crown pixels and distance.** A 15 to 20 m crown (r 2 to 5 m) is 3.4 to 8 pixels across at
1 km, 1.4 to 3.4 at 2.5 km, 0.75 to 1.9 at 4.5 km (1080 rows, 60 degree field: 0.00097 rad a
pixel). The takeover runs from about 2 pixels per crown to about 1:

| Ramp | Change in the bands against the same picture unthinned (worst station, signed) | against the desktop, 2-4.5 / 4.5-12 km |
|---|---|---|
| 1.5 to 3 km (c11, k 0.39) | crowns 3 to 6 px replaced: visible as a lighter, smoother band on the ridge | 23.7/7.3 · 18.4/6.9 |
| 2.5 to 4.5 km (c09, k 0.39; c17, k 0.15, default) | | 22.9/7.1 · 17.4/4.7 (c17) |
| 4 to 7 km (c12, k 0.39) | | 23.7/8.8 · 18.8/7.6 |
| the desktop globe's curve (c10, k 0.39) | | 23.8/8.7 · 18.8/7.5 |

Against the unthinned picture of the same renderer the model's band is 6 to 25 levels of mean
difference (bands.py, c09 against c03): the drawn trees are a texture of single crowns, the
model a smooth mean, and that texture is what remains different, not the light (the signed bias
is under 2 to 5 levels with k = 0.15 at 3 to 8 km). Where a crown is two pixels or more the
texture is visible: **do not take over before about 2 pixels per crown (2.5 km here)**. Beyond
one pixel per crown the desktop's own picture is noise around the mean and the model is as
close to it as the drawn trees (4m) or closer (16m).

**Recommendation, by distance** (for these trees, 1080p, 60 degrees; scale with crown size and
resolution: the rule is pixels per crown):

| Distance | Crown on screen | Primary visibility | Sun shadow |
|---|---|---|---|
| 0 to 1.2 km | over 4 px | drawn trees (another session's march or meshes) | traced near shadows (another session's grid); the height map is the fallback, right in mean, no dapple |
| 1.2 to 2.5 km | 2 to 4 px | drawn trees | the height map (0.5 to 0.7 ms, any tree count) |
| 2.5 to 4.5 km | 1 to 2 px | drawn trees thinned by rank, the geometric-optical model filling the rest | the height map for drawn crowns and ground; the model's lit share for crowns past 3 km |
| beyond 4.5 km | under 1 px | the model alone, coloured from the atlas table | the model's sunlit-ground share |

## 7. What does not match, and what was not verified

**Does not match the desktop:**

- **Dapple.** The height map's shadows are right on average and soft at its 1.8 m texel scale;
  the desktop's leaf-scale pattern of light and shade inside and under crowns is not there. In
  the sun-visibility view this is 33 to 47 levels of mean difference with only 8 to 22 in tone.
  Visible as flatter, softer crowns within about 1 km.
- **Crowns' lit share is a fitted number.** The own-crown offset (a tenth of the crown width)
  and the stand term (k = 0.15) are fitted to three shadow captures and to the benchmark
  pictures respectively. The physically motivated fit (k = 0.39, from the sun-visibility counts)
  makes the lit picture too dark; the difference is the crown colour table's own error
  (20 to 60% too bright front-lit against the desktop's diffuse view), which the picture fit
  absorbs.
- **The hotspot of the crowns.** The desktop's crowns at the hotspot are 47 to 69% lit; an
  opaque-crown model says 100%. The table (lone crown) carries the desktop's value; the
  closed-form Li-sparse and Li-dense lit shares do not and are not used.
- **Opaque-sphere mutual shading has the wrong sign** for the desktop's porous crowns (section
  3); kept as `lit-3` for the record only.
- **The texture of single crowns** between 2.5 and 4.5 km: drawn trees are a pattern, the model a
  mean (section 6).
- **The ground is the harness's stand-in** (env.wgsl's flat colours), reproduced in the
  technique's shading pass so it can be shadowed. Every whole-picture number carries its error.
- **SGGX** misses the crowns' area seen straight down by up to 31% (oak); grass patches are not
  volumes at all.
- **Beech stand**: the stand term leaves the closed beech stand 0.12 too lit in the counts (one
  k does not serve 0.4 and 1.2 cover equally).

**Not verified:**

- Only the pack's sun (azimuth 35, elevation 38) in the benchmark pictures and the shadow
  captures; the stand counts also cover 20 and 62 degrees, but the technique's table and fits
  were not re-checked in pictures at those suns.
- Only Edge 158 on this machine; GPU times shared the card with five other sessions (the lock
  serialised runs, but caches and clocks were not controlled).
- The camera path's pictures were timed, not compared.
- The equations of Bruneton and Neyret 2012, Cook et al. 2007 and the SGGX paper's own text
  were not read (PDFs or refusing pages; nothing downloaded). SGGX was checked numerically
  instead; the Li-Strahler kernel against Montero et al. 2024's text.
- The model was validated on two flat stands. On slopes the technique measures zenith angles
  from the slope, which is the model's own assumption; not checked against desktop counts.
- Thinning by rank differs from the desktop globe's per-pixel stochastic thinning. The desktop
  forest scene (the reference) does not thin at all, so every comparison is against unthinned
  trees, which is what the task asked for.
- Snow, dryness and foliage looks: the scenes have none (every tree's dryness and look are 0),
  so the table ignores them.
