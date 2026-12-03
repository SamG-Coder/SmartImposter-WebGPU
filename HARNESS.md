# SmartImposter on the web: the experiment harness

*The harness's working manual, written while the experiments ran in a `web/` folder inside the
desktop engine's repository, and kept as the sessions used it. Paths such as `D:\SmartImposter`
are the machine they ran on (the GPU lock falls back to the temporary folder elsewhere, or
`SI_GPU_LOCK`); the desktop engine's sources are now the submodule `desktop/`. The front page is
[README.md](README.md).*

The desktop engine draws 3 to 16 million plants at about 100 fps with hardware ray tracing. The
goal here is the same forest in a browser, in WebGPU, from Rust compiled to WASM. WebGPU has no
hardware ray tracing, so new techniques are needed, and several are being tried in parallel.

This folder is the common ground for those experiments: the data they all draw, the page they
all run in, the way they are all measured, and the pictures they are all judged against. It
picks no technique. Nothing here changes the desktop renderer.

**Targets.** 1920 x 1080 in a Chromium browser, the full view distance of the desktop engine,
on this machine's RTX 5080: at least 60 fps with 4 million trees (the first bar), and with
16 million (the stretch).

## Two rules every session follows

**One GPU.** Several sessions share this machine's single graphics card. Before any timed run
or capture, take the lock by creating the directory `D:\SmartImposter\assets\cache\gpu.lock`
(creation fails if someone holds it; wait and retry), and remove it straight after. Treat a lock
older than 10 minutes as stale. Never run the desktop engine while another copy of it is
running. `tools/run_bench.py` and `tools/reference.py` do all of this for you
(`tools/gpulock.py`); if you time or capture any other way, wrap it:
`python tools/gpulock.py run -- <command>`.

**Picture before speed.** A faster frame that looks different is not a result. No dynamic
resolution and no approximation that changes the picture as a default; every claimed speed-up
comes with a capture compared against the reference (`tools/compare.py`).

## What is here

| Path | What |
|---|---|
| `export/` | Native Rust tool: stages the plants, writes the pack (plants, atlases, terrain, forests, cameras), exports mesh textures. Uses the desktop engine's own forest, catalog and atlas code by path. |
| `harness/` | The benchmark, Rust to `wasm32-unknown-unknown` on `wgpu` (WebGPU backend only). `src/techniques/` holds one file per technique. `www/` is the page. |
| `bench/protocol.json` | The camera stations and the camera path: the benchmark protocol. |
| `tools/` | `build.py`, `serve.py`, `run_bench.py` (automated run), `reference.py` (desktop pictures), `compare.py`, `gpulock.py`. Python 3 with numpy and Pillow, which this machine has. |
| `reference/<pack>/<scene>/` | The desktop engine's picture of every station (committed). |
| `RESULTS.md` | One row per experiment. |
| `packs/`, `stage/`, `results/`, `target/`, `harness/pkg/` | Built or exported; not in git. |

## Getting a pack

A pack is about 1.4 GB and is not in git. Either use one that exists, or export it.

**Use an existing one.** Set `SI_WEB_PACKS` to a folder that holds a `temperate8` pack.

**Or export it** (about three minutes; one step needs the GPU and takes the lock itself):

```powershell
cd SmartImposter-WebGPU
cargo build --release --offline -p si_web_export
target\release\si_web_export.exe stage --assets D:\SmartImposter\assets --stage stage
python tools\reference.py bake
target\release\si_web_export.exe pack --stage stage --out packs\temperate8 --protocol bench\protocol.json --scenes 1m:3650,4m:7450,16m:14900 --species "Tree_,Shrub_,Wild_Grass"
target\release\si_web_export.exe textures --stage stage --out packs\temperate8
```

1. `stage` cuts eight single-variant species packs out of the shared assets (read only) into
   `stage/assets/species`, and copies the terrain's erosion cache and the engine's texture cache.
2. `reference.py bake` runs the desktop engine once in the staging folder, which bakes the eight
   impostor atlases into `stage/assets/cache/impostors`.
3. `pack` writes the pack. The forests are grown by the desktop engine's own code
   (`src/world.rs`), compiled into the tool.
4. `textures` (optional, CPU only, about 15 seconds) adds the mesh materials for techniques
   that draw real geometry.

**Never run the desktop engine, or this tool's `pack` step, in the shared assets folder.** The
engine prunes its caches to what the current scene uses: `atlas.rs prune` deletes every baked
atlas that the loaded species do not name (the shared cache is 5.9 GB and slow to rebake), and
`world.rs grow_forest_cached` deletes cached forests grown by other code. The staging folder is
a private working directory with its own `assets`, and that is the only place either runs.

## Build and run

```powershell
cd SmartImposter-WebGPU
python tools\build.py
```

builds the harness (`cargo build --offline`, then `wasm-bindgen` into `harness/pkg`). Everything
builds from the local crate cache; nothing is downloaded. (`wasm-pack` is not used: it fetches
`wasm-opt`.)

**By hand:**

```powershell
python tools\serve.py
```

then open `http://127.0.0.1:8377/?pack=temperate8&scene=4m&technique=baseline` in Edge or
Chrome. Drag to look, W A S D to fly, Q E down and up, Shift fast, 1 to 6 the stations, P the
camera path. The overlay shows the technique, the tree count, fps, GPU and CPU time. Looking is
free; anything you time or capture needs the GPU lock.

URL parameters: `pack`, `scene` (`1m`, `4m`, `16m`), `technique`, `station=N` (start there),
`debug=N` (a debug view, below), `bench=1` (run the protocol and post the results; what
`run_bench.py` uses).

**Automated** (no person, no browser driver, nothing downloaded):

```powershell
python tools\run_bench.py --technique baseline --scene 4m
python tools\compare.py results\baseline_4m
```

`run_bench.py` starts the server on a free port, takes the GPU lock, opens the page in the
machine's Chromium browser (Edge here; Chrome if installed; `SI_BROWSER` to choose) with a fresh
throwaway profile so your own browser session is untouched, waits for the page to post
`results/<run>/results.json` and one capture per station, closes the browser and releases the
lock. Options: `--run NAME`, `--stations a,b`, `--no-path`, `--frames N`, `--debug N`,
`--throttled`, `--keep-open`. The flags it gives the browser and why are in the file's header.

## Adding a technique

1. Copy `harness/src/techniques/t0_baseline.rs` and `t0_baseline.wgsl` to new names, say
   `t3_mything.rs` and `t3_mything.wgsl`.
2. In the copy, change `ENTRY.name` (what `?technique=` selects and results are recorded
   under), `ENTRY.about`, and the `include_str!` to your shader.
3. `python tools\build.py`, then `?technique=mything`.

That is all: `harness/build.rs` lists every file in `src/techniques/`, so no shared file is
edited and parallel branches do not conflict. Keep your technique's code in its own files; if
you need something from the harness that is missing, add it in a way the other techniques do
not notice, and say so in your notes.

What a technique gets (all documented in the source):

- `Technique::render(&mut self, ctx, world, frame, encoder)`: called once per frame, after the
  harness has cleared the targets and drawn sky and terrain. Draw the plants into
  `ctx.targets.hdr_view` (linear radiance, `Rgba16Float`, before exposure) and
  `ctx.targets.depth_view` (`Depth32Float`, reverse Z: 1 at the near plane, 0 at infinity,
  compare `Greater`). `ctx.hdr_attachment()`, `ctx.depth_attachment()` and `ctx.depth_state()`
  give the usual setup. The harness then exposes and tonemaps the HDR target to the screen.
- `World`: `variants` (the plants' numbers), `terrain` (heights, `height_at`), `scene` (the
  forest: `upright()` and `tilted()` records, `far_mask()`), `atlases` (the impostor atlases as
  four texture arrays, one layer per variant, with each variant's place in them), and, if
  `ENTRY.keep_atlas_files`, the raw atlas files.
- `FrameInfo`: the camera (position, basis, matrices, the previous frame's matrix), the frame
  number, how many frames the camera has stood still, the frustum planes and `sphere_visible` /
  `box_visible` for culling on the CPU.
- `ctx.frame_buffer`: the `Frame` uniform block. `ctx.shader(label, source)` compiles WGSL with
  `shaders/common.wgsl` in front: the `Frame` type, hashing, the octahedral mappings, the sky,
  the haze, the tonemap, and `shade_plant`, the desktop's lighting of an impostor texel. Use
  `shade_plant` (or reproduce it exactly) so techniques differ in how they find the texel, not in
  how they light it. Positions go to clip space as
  `frame.view_proj * vec4f(world - frame.cam_pos.xyz, 1.0)` (camera-relative, for precision far
  from the origin).
- `ctx.timer.render("label")` / `ctx.timer.compute("label")`: the `timestamp_writes` of a pass.
  Give every pass one, so the result file shows where the time goes.
- `ctx.buffer_with(..)`: a buffer filled in pieces (a single write of hundreds of megabytes can
  fail). The device is created with the adapter's own limits (here: 2 GiB buffers and storage
  bindings, 16384 texels) and with `timestamp-query`, `indirect-first-instance`,
  `float32-filterable`, `shader-f16` and a few more when the adapter has them (`lib.rs`).
- `stats()`: counters for the result file, such as instances drawn.

A technique that keeps state across frames (a history buffer, a streamed set) builds it up
while the camera stands still: a station is held for 30 frames before its 120 measured frames,
and the capture is the last of them, exactly as presented. Whatever your technique needs to
make a good picture has to happen inside the frames that are timed.

## The pack format

All files little-endian. `pack.json` describes the rest and is what the page and the tools read.

**`pack.json`** `variants[]` (every number of `plants.bin`, by name, plus `atlas`, `mesh`,
`mesh_triangles`), `scenes[]` (`name`, `file`, `forest_radius`, `trees`, `plants`,
`per_variant[]` counts, `desktop_args`), `stations[]` (`name`, `view` = x, height above ground,
z, yaw, pitch as the desktop's `--views` takes them, `cam` = x, y, z, yaw, pitch with the
terrain height resolved), `path[]` (one `cam` per frame, 600 of them), `light` (sun azimuth and
elevation in degrees, sun intensity 4.6, exposure 2.2, haze 1), `camera` (fov 60 degrees,
resolution, warm-up and station frames), `world_code` (hash of the engine sources the forest
was grown by).

A camera is a position, a yaw and a pitch in degrees: forward is
`(sin yaw cos pitch, sin pitch, -cos yaw cos pitch)`, right is `forward x +y`, up is
`right x forward`. The world is y up, metres, x east and z south, the origin in the start
clearing.

**`plants.bin`** `"SIPL"`, u32 version 1, u32 count, u32 record size (256), then one record per
variant:

| Offset | Type | Field |
|---|---|---|
| 0 | char[64] | variant name, zero padded |
| 64 | char[48] | species name |
| 112 | u32 | kind: 0 tree, 1 shrub, 2 plant, 3 grass, 4 rock |
| 116 | u32 | 1 if its meshes are alpha-tested cards |
| 120 | f32 x 4 | height (m), lod scale, draw distance (m, 0 = none), texel scale |
| 136 | f32 x 3 x 2 | box min, box max, in the plant's space (y up, base at the origin) |
| 160 | f32 x 4 | centre and radius of the box's sphere: where the impostor frames look |
| 176 | f32 x 2 | half the width and half the height of an impostor frame (m) |
| 184 | u32 x 5 | atlas: frames per side (12), texels per frame across and up, levels, the square frame the crop was cut from |
| 204 | f32 x 9 | leaf tint, bark tint, translucency tint (rgb each, as the species file has them) |
| 240 | f32 x 3 | an impostor texel's mean leaf transmission per unit of albedo (the desktop's `ImpostorInfo.trans`: 0.33 x 2 x 8 x the translucency tint) |

A plant with a draw distance dissolves over the last fifth of it (the desktop does it per
pixel and per frame; the baseline per plant).

**`atlas_NN.bin`** one variant's baked impostor atlas, the desktop's cache file with a table in
front. `"SIAT"`, u32 version 1, u32 frames per side, u32 texels per frame across, up, u32 levels,
u32 region count, u32 0; then per region u32 image, u32 level, u32 width, u32 height (texels),
u64 offset in the file, u64 bytes; then the BC blocks.

| Image | Format | Content |
|---|---|---|
| 0 | BC3 | rgb = sqrt(albedo), a = baked ambient occlusion |
| 1 | BC5 | the normal, octahedral: `oct_decode(rg * 2 - 1)`, in the plant's space |
| 2 | BC5 | r = height along the frame's view direction, `r * 2 - 1` in units of the plant's radius (1 = nearest the viewer); g = coverage |
| 3 | BC3 | visibility, at half the others' size (its level L goes with their level L + 1): r = normal spread, g and b = the directional visibility fit's up and z terms (`b / 3 + 0.5`), a = share of sky seen |

The atlas is `grid * res_x` by `grid * res_y` texels at level 0: 12 x 12 frames, frame `(i, j)`
at texel `(i * res_x, j * res_y)`. Frame `(i, j)` is the orthographic view of the plant from
direction `hemi_oct_decode((i, j) / 11)` (`common.wgsl`): the upper hemisphere, the square's
edges at the horizon, its centre straight up. A frame's camera looks at the sphere's centre with
`right = normalize(up x f)`, `up' = f x right` (`frame_basis`), covering `frame_half` either
side. Every level is a whole number of BC blocks. Empty texels have coverage 0 and arbitrary
other values. How the desktop marches these is `shaders/impostor.rint`; how it lights a hit is
`impostor.rchit` and `main.rgen`, ported in `common.wgsl shade_plant`.

One thing to know about image 3: the desktop's shader reads it as x = r, y = g, z = b
(`impostor.rchit`), which does not line up with what the bake wrote where (`bake.rgen` writes
sky visibility first, `bcenc.comp` moves it to alpha). `shade_plant` reads it exactly as the
desktop does, because the desktop's picture is the reference. It looks like a slip in the
desktop engine; it is reported, not fixed here.

**`mesh_NN.mtree`** the variant's full-detail mesh, an `.mtree` version 2 file (`src/asset.rs`,
`tools/mtree_io.py`): meshes (positions, normals, uvs, indices, a material byte per triangle:
0 bark, 1 leaf) and the plant's parts (mesh index and a 3 x 4 matrix, row major). **There are
no LODs:** the source assets have none (Nanite assemblies, flattened), and the desktop's only
LOD is mesh or impostor. A plant is 0.2 to 120 million triangles placed, from far fewer unique
ones (`mesh_triangles` and `mesh_parts` in `pack.json`). A technique that draws near trees as
geometry has to build its own reduced meshes.

**`tex_<species>.bin`** and `textures.json` (after `si_web_export textures`): `"SITX"`, u32
version 1, u32 map count, u32 0; per map u32 slot (0 foliage colour + alpha, 1 foliage normal +
translucency, 2 bark colour, 3 bark normal + occlusion + height), u32 width, u32 height, u32
levels, u32 sRGB (1 for the colour maps), u32 0, u64 offset, u64 bytes; then the levels, largest
first, each BC7. Shrunk to 2048 texels a side as the desktop does. `textures.json` also has each
species' mean foliage luminance: the desktop scales foliage colour by `0.09 / luminance`
(clamped to 0.12..1.6; grass towards 0.085) so all species are equally bright
(`src/textures.rs`). The impostor atlases already have this baked in.

**`terrain.bin`** `"SITR"`, u32 version 1, u32 n (2271), f32 half size (60000 m), f32 near half
(2048 m), 12 bytes 0; then f32[n] grid coordinates (the same along x and z: 3 m cells within
2048 m of the origin, growing to 200 m at the edge), f32[n x n] height of the bed
(`heights[j * n + i]` at `(xs[i], xs[j])`, the Earth's curvature included), f32[n x n] water
depth over the bed (m), u8[n x n] nearness of water (0..255), padded to 4 bytes. The mesh is two
triangles per cell split along the diagonal from `(i + 1, j)` to `(i, j + 1)`; `Terrain::height_at`
interpolates on those triangles, as the desktop does.

**`scene_<name>.bin`** `"SISC"`, u32 version 1, u32 trees, u32 upright, u32 tilted, f32 forest
radius (m), u32 24, u32 32, u32 far mask size (2048), 12 bytes 0 (48 bytes in all); then
`upright` records of 24 bytes, then `tilted` records of 32 bytes, then the far mask.

| Record | Fields |
|---|---|
| upright (24 bytes) | f32 x, y, z; f32 scale; f32 yaw (radians); u32 data |
| tilted (32 bytes) | f32 x, y, z; f32 scale; f32 yaw; f32 up x, up z; u32 data |

An upright plant's matrix is `translate(pos) * rotate_y(yaw) * scale`. A tilted one (grass
patches, lying on the slope) is `translate(pos) * arc(+y -> up) * rotate_y(yaw) * scale` with
`up = (up_x, sqrt(1 - up_x^2 - up_z^2), up_z)`. `data`: variant in bits 0..8, tint seed in
8..21 (never 0), dryness in 21..25, foliage look in 28..32. The first `trees` upright records
are the plants of kind tree, in the engine's order; shrubs follow. The far mask is RGBA8 over
the whole terrain (`world.rs far_mask`): R canopy cover inside the grown forest, G moisture,
B dryness, A forest site density beyond the grown radius.

### The `temperate8` pack

Eight variants, one per species: English oak, European beech, silver birch, Norway spruce,
Baltic pine, common hazel, heather (shrub), wild grass. Atlases 295 MB, meshes 365 MB.

| Scene | Forest radius | Trees | All plants | File |
|---|---|---|---|---|
| `1m` | 3650 m | 994,854 | 1,160,326 | 46 MB |
| `4m` | 7450 m | 4,007,012 | 4,181,643 | 118 MB |
| `16m` | 14,900 m | 15,929,825 | 16,103,734 | 404 MB |

"Trees" are plants of kind tree; "all plants" adds about 27,000 heather and 146,000 grass
patches near the origin (within 900 and 600 m, as the engine places them). The three scenes
share the terrain and the camera stations; the forest is grown to a different radius for each
(the desktop's `--radius`), with the engine's temperate biome and `--species` set so that all
eight grow. Hazel is a third of the trees and, being under 6 m, has a draw distance of 650 m,
as on the desktop: far fewer plants than the count are ever in view at once.

## The benchmark protocol

`bench/protocol.json`. Changing it means new packs, new references and results that no longer
compare with the old ones: do not, without telling the other sessions.

- **Six stations**, fixed cameras: `floor` (eye level in the start clearing), `canopy` (just
  over the crowns), `ridge`, `aerial` (700 m up), `high` (3 km up, the whole forest in the
  frustum: the worst case for the tree count), `far` (a long grazing view). Each is held still
  for 30 warm-up frames and then 120 measured frames; the last frame is captured.
- **The path**: 600 frames of flight from the forest floor up to 1600 m and back down. The step
  is per frame, not per second, so every technique draws the same 600 pictures.
- **GPU ms**: from the start of the frame's first timed pass to the end of its last, by
  timestamp queries (`timestamp-query`; the browser is started with full-resolution timestamps).
  The harness's sky and terrain pass is first and its present pass last, so everything a
  technique does between them counts. Reported as median and 95th percentile per station and
  for the path, and per timed pass. This is the number to compare techniques by.
- **CPU ms**: time inside the harness's frame call (recording and submitting the commands).
- **fps**: 1000 / the median frame time, where the page waits after each frame until the GPU
  has finished it (`onSubmittedWorkDone`). So a frame time holds the CPU work, the GPU work and
  the browser's round trip with nothing queued behind it. It is a conservative figure: the round
  trip alone costs 3 to 5 ms here and moves from run to run (the baseline at 1 million trees has
  read 215 and 294 fps for the same 1.3 ms of GPU work), and a page that does not wait runs
  faster. Compare techniques by GPU ms. A technique meets a bar when its worst
  station and the path are both at or over 60 fps by this measure.
- **Picture difference**: `tools/compare.py`, mean absolute difference from the reference in
  8-bit levels, averaged over the stations (0 = identical).

Debug views (`?debug=N`, `run_bench.py --debug N`, `reference.py capture --debug N`) show one
quantity at a time in both renderers, unlit and untonemapped: 2 shading normal, 3 albedo,
4 ambient occlusion, 5 sun visibility, 10 diffuse light only. Compare them with
`compare.py <run> --reference reference/<pack>/<scene>/debug<N>`.

## Reference pictures, and how close they are

`reference/temperate8/<scene>/<station>.png` are the desktop engine's pictures of the six
stations for each scene, 64 accumulated frames each, from the existing build
`D:\SmartImposter-micro\target-dev\release\smart_imposter.exe`, run in the staging folder with
its defaults plus `--species`, `--radius` and `--clouds off` (`reference.json` beside the
pictures has the exact command). To make them again: `python tools\reference.py capture --scene 4m`.

**The forest is the same forest, exactly.** The export grows it with the engine's own source
files, and the desktop, started with the same species and radius, loads the forest file the
export cached ("Forest growth: N trees from the cache" in `results/logs`): the cache is keyed
by a hash of the growth code, the terrain, the biome and the radius, so a hit means all of them
agree. The plant counts match per species. A record read back from the pack places a crown's
top within 3.4 mm of the engine's matrix. The terrain is the engine's height grid. The stations
are the engine's `--views`.

**The picture is not the same, and the baseline does not try to be.** What differs:

- **Shadows.** The desktop traces the sun's shadows of every tree on every other tree and on
  the ground; the harness has none (`shade_plant` takes a `sun_vis` that the baseline sets
  to 1). This is the largest difference by far and the first thing a technique has to solve.
- **Near trees.** Within about 50 m (scaled by plant size) the desktop draws the real meshes;
  the baseline draws impostors everywhere.
- **The march.** The desktop marches each ray through the baked depth of one stochastically
  chosen frame and resolves coverage stochastically over time (DLSS Ray Reconstruction); the
  baseline blends three frames with two steps of parallax and a coverage threshold of a half.
- **The ground.** The desktop blends scanned ground materials and paints them by moisture,
  slope and height; the harness's terrain is a few flat colours mixed by the scene's far mask,
  darkened under the canopy. Water is a flat tint. (The harness's own code, `env.wgsl`; the same
  for every technique.)
- **Anti-aliasing.** The desktop's picture is temporally accumulated; the harness presents
  single frames with no anti-aliasing of its own.
- **Clouds.** References are taken with `--clouds off`, which leaves the engine's painted
  cumulus (ported in `sky_color`) and no cloud shadows on the land.

What does match, measured with the debug views on the `1m` scene (`canopy` and `high`): albedo
within 5.6 and 13 levels (the second is mostly the ground), normals within 10 and 7, and the
diffuse light of the forest 1.6 to 1.8 times the desktop's, which is the missing shadows. The
sunlit crowns have the desktop's colour; with no shadows the whole forest has it, so the
baseline's picture is too bright.

For a change that should not alter the picture at all (culling, batching, a data layout),
compare against the unchanged technique's captures instead, where the expected difference is
zero: `python tools\compare.py results\mine_4m --against results\baseline_4m`.

## Recording a result

Add one row to `RESULTS.md` per experiment and scene, and keep the run's `results.json` and
`compare/compare.json` (copy them into your notes or your technique's folder; `results/` is not
in git).

| Column | From |
|---|---|
| name | your experiment's name (the run) |
| technique | `ENTRY.name` |
| tree count | the scene: 1m, 4m, 16m |
| resolution | 1920x1080 |
| GPU ms | `summary.stations_gpu_ms_worst` / `summary.path_gpu_ms_p95` of `results.json` |
| fps | `summary.stations_fps_worst` / `summary.path_fps` |
| picture difference | `picture_difference` of `compare/compare.json`, against the desktop reference |
| notes | what it does, what it leaves out, anything not verified |

Say plainly what was not measured or not checked. A row without a picture difference is not a
result.

## Known gaps

- No shadows, no near-mesh drawing and no anti-aliasing in the harness or the baseline (above).
- No mesh LODs in the pack (the assets have none).
- The mesh files and the mesh textures are exported and their numbers checked against the
  desktop's log, but nothing in the harness loads them yet: they have not been drawn in WebGPU.
- The fly camera and the overlay are only for looking; they are not part of any measurement.
- Timings are from one browser (Edge 158, D3D12 through Dawn) on one machine. Chrome is not
  installed here; nothing was measured on it.
- `fps` includes the browser's wait for the GPU (above); it understates a free-running page.
- The far field beyond the grown forest is the terrain's painted canopy colour in both
  renderers, but the harness's colours for it are stand-ins.
