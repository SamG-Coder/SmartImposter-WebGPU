# Millions of trees in browser WebGPU: papers and a ranked list of experiments

Written 2026-12-02. Reading and writing only: nothing here has been built or measured by this
session. The ranked top 10 is in [section 6](#6-ranked-top-10), the rejected ideas in
[section 7](#7-rejected-and-why).

## 0. How to read the claims

Every factual claim carries one of three marks.

| Mark | Meaning |
|---|---|
| **[V]** | Verified today from the source itself (its page, abstract or HTML full text), or from this repository's code and the sibling sessions' notes. |
| **[M]** | From my memory of the source. I did not re-read it today. Equations marked [M] should be checked against the paper before they are coded. |
| **[E]** | My own estimate or derivation. Every cost figure in milliseconds is [E] unless it says otherwise. |

Reference machine for cost estimates: a desktop GPU of the RTX 3090 to RTX 5080 class in Chrome
on Windows at 1920x1080. Nothing was run. The estimates are built from published native
throughput figures and an assumed browser penalty of 2 to 5 times for compute work, which is
itself a guess (the one thesis that measures WebGPU point rasterisation against native, Bauer
2025, could not be read: see [section 8](#8-what-could-not-be-read)).

## 1. What has to be matched

From the code on `main` at `f1a9995` [V]:

- **One tree, one box.** Each far tree is a box in the acceleration structure. `shaders/impostor.rint`
  marches the baked depth of a hemi-octahedral view as a height field: up to 40 steps, 6 halvings
  to refine, a solid shell 0.12 R thick behind the first surface.
- **One view per sample, chosen by chance.** Of the three views around the view direction one is
  picked with probability equal to its barycentric weight raised to the fourth power. Blending three
  views was dropped because it ghosts. Temporal accumulation averages the choices.
- **Coverage by chance.** A texel with coverage c blocks the ray with probability c, decided once per
  surface crossing with a threshold per (pixel, frame, tree).
- **Shadows.** A shadow ray marches the view that faces the sun, layer by layer every 0.12 R with a
  fresh random number: Beer-Lambert-like light leakage through the crown.
- **Atlases.** 12 x 12 views per variant, up to 448 texels per view at 5.5 cm per texel, frames
  cropped to the plant. Four images: albedo + occlusion (BC3), normal (BC5), depth + coverage (BC5),
  visibility at half resolution (BC3). A base atlas (levels from 1/4 resolution down, about 1/16 of
  the memory) is always resident; the full atlas is only seen within a few hundred metres
  (`src/atlas.rs`).
- **Thinning.** Tree tiles run from quadtree level 15 (about 305 m, every tree, candidates 5.5 m
  apart, at most 4,096 per tile) to level 8 (about 39 km). A tile k levels coarser keeps 1/4^k of the
  trees. `thinLevels(d) = max(log2(d / 2443 m), 0)`, faded in between 3 and 6 km, and a tree is kept
  with probability `2^(-2 * extra)` per (pixel, frame, tree), so there is no density step at tile
  edges. Trees keep their true size; the terrain shader adds the canopy of the dropped ones as a
  pixel average. Capacity 16,000,000 records of 52 bytes.
- **Range.** To the horizon plus the distance at which a 1,000 m ridge still shows, at most 400 km.
- **Near trees** are meshes, dissolved against the impostor per pixel.

Two measurements from the phone session are the only numbers we have on what a ray does [V, notes
`mobile-treebench-biome.md`]: a camera ray enters 9.6 boxes, crosses 5.9, marches 3.8, and makes 42
atlas reads; a shadow ray 2.7 / 1.9 / 1.6 and 11.5 reads. Rewriting the march arithmetic gained 4%,
and depth bounds per block gained 2 to 5%: **the texture reads are the cost, not the arithmetic.**

## 2. The arithmetic that shapes the list

1080p is 2.07 million pixels. 4 to 16 million instances is 2 to 8 instances per pixel on average,
and beyond 6 km a crown is about one pixel (`forest.rs`) [V]. So:

1. **Most instances are a pixel or less.** The cost of the far field is per instance, not per pixel.
   A technique that spends a quad, a box or a traversal on each of them is paying for geometry
   nobody can see the shape of. [E]
2. **Only the near and middle distance need a march.** Trees larger than a few pixels number in the
   tens to low hundreds of thousands. Their cost is per pixel and is the same whether the far field
   holds 4 or 16 million. [E]
3. **16 million records of 52 bytes is 832 MB**, over WebGPU's default buffer size (256 MiB) and
   default storage binding size (128 MiB) [V]. Records must shrink to 8 to 16 bytes, or be generated
   on the GPU from the tile and an index, or be split across buffers. [E]
4. **Shadows are the hard part.** Primary visibility can be reproduced exactly by rasterising boxes
   and running the same march. Shadow rays cannot be rasterised; they need either a traversal
   structure in WGSL or a statistical stand-in. [E]

Hence three distance bands, and the list is organised around which technique serves which band:

| Band | Crown on screen | Count | What it needs |
|---|---|---|---|
| Near | above about 32 px | thousands | meshes, as on desktop |
| Middle | about 2 to 32 px | 10^4 to 10^5 | the parallax march, per pixel |
| Far | under about 2 px | 10^6 to 10^7 | a point or a few pixels each, shaded from a prefiltered table |
| Beyond | dropped by thinning | (not drawn) | a canopy model in the terrain shader |

## 3. WebGPU today

Specification: W3C Candidate Recommendation Draft dated 16 November 2026 [V].

### Limits (defaults; values in brackets are what real devices report, from web3dsurvey.com [V])

The default values below come from a machine summary of the specification's limits table, not a
verbatim read; the 128 MiB and 256 MiB figures were also confirmed on MDN [V].

| Limit | Default | Devices reporting more |
|---|---|---|
| maxBufferSize | 256 MiB | 1 GiB or more on 97% |
| maxStorageBufferBindingSize | 128 MiB | 1 GiB or more on 92%; 2 GiB - 1 on only 15% |
| maxStorageBuffersPerShaderStage | 8 | 10 or more on 98%, 16 or more on 79% |
| maxSampledTexturesPerShaderStage | 16 | 44 or more on 91% |
| maxTextureDimension2D | 8192 | 16383 or more on 99% |
| maxTextureArrayLayers | 256 | 1024 or more on 99% |
| maxStorageTexturesPerShaderStage | 4 | |
| maxColorAttachments | 8 | |
| maxComputeInvocationsPerWorkgroup | 256 | |
| maxComputeWorkgroupsPerDimension | 65535 | |
| maxBindGroups | 4 | |

Consequence of the workgroup limit: 16 M instances at 64 per workgroup is 250,000 workgroups, more
than one dimension allows. Dispatch in two dimensions or use 256 per workgroup. [E]

### Features

| Need | Status |
|---|---|
| Compute shaders, storage buffers, `drawIndirect`, `drawIndexedIndirect` | Core [V]. |
| `indirect-first-instance` | Optional feature; on 99.96% of devices [V]. |
| **Multi-draw indirect** | Not in the specification's feature list. Chrome 131 added `chromium-experimental-multi-draw-indirect` behind the unsafe / developer flag; I found no announcement of it shipping unflagged up to the Chrome 155-156 notes [V]. **Do not depend on it.** One indirect draw per distance band is enough. |
| Draw-indirect-count, mesh shaders, geometry shaders, hardware ray tracing | Not in the feature list [V for the list; the body of the specification was not fully read]. |
| **Atomics in WGSL** | Core: `atomic<u32>` and `atomic<i32>` only, in read-write storage buffers and workgroup variables; `atomicLoad/Store/Add/Sub/Max/Min/And/Or/Xor/Exchange/CompareExchangeWeak` [V]. |
| **64-bit atomic min / max** | New optional feature `atomic-vec2u-min-max` (WGSL `enable atomic_vec2u_min_max;`): `atomicStoreMin` and `atomicStoreMax` on `atomic<vec2<u32>>`, which "denotes an unsigned 64-bit integer", component 0 the low word [V]. This is exactly the operation point rasterisers want. I could not find a browser release note that ships it. Treat as future; design for 32 bits. |
| **Conservative depth** | WGSL language extension `fragment_depth`: `@builtin(frag_depth, greater)` or `less`, so early depth testing survives a depth write. Listed in the Chrome 155-156 notes but "temporarily disabled on all platforms due to shader compilation errors on Windows" [V]. Detect with `navigator.gpu.wgslLanguageFeatures.has("fragment_depth")`. Without it a fragment shader that writes depth loses early rejection for the whole draw. |
| Sampler / texture arrays indexed per instance (`nonuniformEXT` on desktop) | Not in WebGPU. A bindless "resource table" is experimental in Chrome behind the unsafe flag on Windows, Linux and Android (October 2026) [V]. Use `texture_2d_array` per size class, or a few 8192 or 16384 atlases. |
| `timestamp-query` | Optional; on 98.9% of devices. Chrome quantises to 100 microseconds unless the "WebGPU Developer Features" flag is on. Timestamps are written at pass boundaries. [V] |
| `texture-compression-bc` | On 88% of devices (desktop). ASTC 43%, ETC2 43% (mobile and Apple). [V] BC and ASTC 3D textures since Chrome 139 [V]. |
| Subgroups | Optional feature `subgroups`, on 70% [V]. |
| Point primitives | `point-list` draws one-pixel points; there is no point size [M]. |
| Read-write storage textures | Chrome 124 [V, title only]; `r32float`, `r32uint`, `r32sint` only [M]. |

### Browsers [V, gpuweb implementation status wiki, edited 2 October 2026]

| Browser | Shipped |
|---|---|
| Chrome / Edge | Windows x86/x64, macOS, ChromeOS since 113. Android 12+ on ARM / Qualcomm / Intel GPUs since 121. Linux: Intel Gen12+ since 144, NVIDIA on Wayland since 147. **Samsung Xclipse on Android: not yet.** |
| Firefox | Windows since 141. Apple Silicon Macs since 145 (macOS 26) and 147 (all). Linux and Android not yet in release. |
| Safari | 26 on macOS, iOS, iPadOS, visionOS. |

Note for the phone session: the test phone's GPU (Xclipse 960) is in the "not yet" row for Chrome.

## 4. The candidates

Each entry gives: source, idea and equations, whether it has run in real time and on the web,
what it needs from WebGPU, the estimated cost at 4 and 16 million trees, what it does to the
picture against the ray-traced desktop result, and a first experiment that fits in a day.

---

### A. GPU-driven rasterised impostors

#### A0. Control: instanced impostor quads

- **Source.** Brucks, octahedral impostors (Fortnite): <https://shaderbits.com/blog/octahedral-impostors> (link from memory). A three.js library and forest demo: <https://discourse.threejs.org/t/a-forest-of-octahedral-impostors/85735>.
- **Idea.** One camera-facing quad per tree, textured from the nearest views of the octahedral atlas.
- **Done before.** Real time: yes, in shipping games [M]. Web: yes. The three.js demo draws 200,000 trees with 16 x 16 hemi-octahedral sprites and blends 3 views chosen in the vertex shader [V]. A separate post claims "1 million+ trees" with WebGPU [V, a search snippet only]. I found no web demo at 4 million or more.
- **WebGPU.** Nothing beyond core.
- **Cost [E].** Hardware rasterisation of pixel-sized primitives is slow per primitive: Schütz et al. measured `GL_POINTS` at about 145 M points in 32 ms on an RTX 3090 (a figure from a machine summary of their table). Scaling that, with a quad costing 2 to 3 times a point: about 1.5 to 3 ms at 4 M, 5 to 10 ms at 16 M, before any shading.
- **Picture.** Worse than desktop. Flat cards cross each other wrongly; blending three views is the ghosting the desktop removed; no depth per pixel.
- **First experiment.** In the harness: one instanced draw of N quads sampling the lowest atlas level, N = 1, 4, 16 M, timed with timestamp queries. This is the number every other candidate has to beat.

#### A1. Compute culling, depth-pyramid occlusion, one indirect draw per band

- **Source.** Greene, Kass, Miller, "Hierarchical Z-buffer visibility", 1993 (doi 10.1145/166117.166147) [M]. Haar and Aaltonen, "GPU-driven rendering pipelines", SIGGRAPH 2015 <https://advances.realtimerendering.com/s2015/> [M]. VTK's WebGPU two-pass hierarchical-Z culler: <https://kitware.com/webgpu-occlusion-culling-in-vtk> [V]. Nanite in WebGPU: <https://github.com/Scthe/nanite-webgpu> [V].
- **Idea.** A compute pass tests every instance against the frustum and a pyramid of maximum depths, classifies it by distance band, and appends survivors to a compact list with an atomic counter that is also the instance count of an indirect draw.
  - Occlusion test: project the bounding sphere to a screen rectangle of w x h pixels, read the pyramid at level `ceil(log2(max(w, h)))` (4 texels cover it), and cull if the sphere's nearest depth is behind the farthest of them.
  - Exact version (two-pass): draw what was visible last frame, build the pyramid, test the rest against it, draw the newly visible.
- **Done before.** Real time: standard. Web: yes. Scthe culls per instance and per meshlet against the previous frame's pyramid, "no reprojection and no two-pass" [V]; VTK ships the two-pass form and notes that below about 10 M triangles the culling can cost more than it saves [V].
- **WebGPU.** Core. `atomicAdd` for the append. The pyramid is built by compute into `r32float` levels. No multi-draw needed: one indirect draw per band.
- **Cost [E].** A pass reading 16 bytes per instance is bound by memory traffic: 256 MB at 16 M. About 0.2 to 0.5 ms at 4 M and 0.5 to 2 ms at 16 M. Less if tiles are culled first (about 10^4 tiles) and only surviving tiles are expanded.
- **Picture.** None, if the two-pass form is used. The one-pass form can show a tree a frame late.
- **First experiment.** Per-instance frustum cull with atomic append in compute; check the count against a CPU reference; time it at 4 and 16 M.

#### A2. Compute point and micro-splat rasteriser for the far field, with a visibility buffer

- **Source.** Schütz, Kerbl, Wimmer, "Rendering point clouds with compute shaders and vertex order optimization", 2021: <https://arxiv.org/abs/2104.07526>. "Software rasterization of 2 billion points in real time", 2022: <https://arxiv.org/abs/2204.01287>. Code: <https://github.com/m-schuetz/compute_rasterizer>. Wand et al., "The randomized z-buffer algorithm", SIGGRAPH 2001: <https://doi.org/10.1145/383259.383299>.
- **Idea.** A compute thread projects each point and writes it into a framebuffer held in a storage buffer with an atomic minimum, so the nearest point wins without the triangle pipeline.
  - Original: `key = (depth << 32) | colour`, `atomicMin(framebuffer[pixel], key)` on 64 bits [V].
  - 32-bit form for WGSL: pass 1 `atomicMin(depth[pixel], depthBits)`; pass 2 re-projects and writes the instance id where its depth equals the stored depth. The authors' high-quality variant is this two-pass shape and averages every point within about 1% of the nearest depth, which anti-aliases [V].
  - Batches of 10,240 points are culled as a unit, and coordinates are stored at 10 bits per axis relative to the batch box when the batch is small on screen [V]. Tree tiles of at most 4,096 trees are the same shape of batch.
  - My extension for trees of 1 to 8 pixels: the thread loops over the footprint and reads the coarsest atlas levels for coverage and depth. [E]
  - Sub-pixel trees: a tree of projected area a pixels is written with probability a (per frame), which has the same expectation as a ray hitting it. [E]
  - A full-screen resolve pass then shades each pixel once from the winning instance id (a visibility buffer: Burns and Hunt, JCGT 2013, <https://jcgt.org/published/0002/02/04/> [M]).
- **Done before.** Real time: yes. 796 M points at 62 to 64 frames per second on an RTX 3090, "50 billion points per second", and "up to an order of magnitude" faster than the hardware pipeline [V, abstract]. Web: partly. A WebGPU tutorial rasteriser exists (<https://github.com/OmarShehata/webgpu-compute-rasterizer>) [V]; VTK has a WebGPU compute point mapper [V]; a 2025 TU Wien thesis compares WebGPU with native (unread). Scthe's WebGPU Nanite squeezes a 16-bit depth and a normal into 32 bits and calls the precision "butchered" [V]: the two-pass form avoids that. **Not done for instanced trees as far as I can find.**
- **WebGPU.** `atomic<u32>` and `atomicMin`: core. A storage buffer of 1920 x 1080 x 4 bytes. Two-dimensional dispatch. `atomic-vec2u-min-max` would make it one pass when it ships.
- **Cost [E].** At the published 50 G points per second, 16 M points is 0.3 ms native per pass. Two passes and a browser penalty of 2 to 5 times: **0.3 to 0.8 ms at 4 M, 1.3 to 3 ms at 16 M**, plus 0.5 to 1 ms for the resolve.
- **Picture.** For sub-pixel trees: equal in expectation to the ray-traced result if the write probability is the projected crown area times the view's mean coverage and the colour is the view's prefiltered mean, which is what the top atlas levels already hold. Shadows are not part of this (see B2, B3, C2). Needs temporal accumulation, as the desktop does.
- **First experiment.** 16 M points from the harness's exported records, two-pass `atomicMin`, resolve to a flat colour per variant. Report milliseconds per pass at 1, 4, 16 M and whether the image is stable under the temporal filter.

#### A3. Cluster and meshlet pipelines (Nanite), and Nanite Foliage

- **Source.** Karis et al., "A deep dive into Nanite virtualized geometry", SIGGRAPH 2021 <https://advances.realtimerendering.com/s2021/> [M]. Nanite Foliage, Unreal Engine 5.7: <https://dev.epicgames.com/documentation/en-us/unreal-engine/nanite-foliage> [V]. CuRast, Schütz et al. 2026: <https://www.cg.tuwien.ac.at/research/publications/2026/SCHUETZ-2026-CURAST/> [V].
- **Idea.** Meshes cut into clusters with a hierarchy of simplified clusters; pixel-sized triangles rasterised in compute. For foliage Epic gave up on simplifying triangles at distance: clusters turn into "near pixel-sized aggregate voxels" [V].
- **Done before.** Real time: yes. Web: Scthe's demo, 1.7 billion triangles of instanced solid meshes, Chrome only, with billboard impostors for the far instances [V]. CuRast reports a billion unique triangles at 60 fps on an RTX 5090 in CUDA [V].
- **WebGPU.** Hardware rasterisation of clusters works; the software rasteriser wants 64-bit atomics.
- **Cost.** Not estimated: it is the wrong tool for the far field (see rejected).
- **Picture.** Fine for near meshes. For far trees, mesh simplification destroys foliage, which is why Epic moved to voxels.
- **Take.** The useful lesson is Epic's: the far tree is an aggregate, not a mesh. That is A2 and family C.

---

### B. Tracing impostors without ray-tracing hardware

#### B1. Rasterised proxy, the existing march in the fragment shader

- **Source.** Risser, "True impostors", GPU Gems 3 ch. 21: <https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-21-true-impostors> (link from memory). Andujar et al., "Omni-directional relief impostors", CGF 2007: <https://diglib.eg.org/handle/10.2312/CGF.v26i3pp553-560> (a few relief maps per object, typically three selected per view, ray-height-field intersection on the GPU, cost proportional to output [V]). Majercik et al., "A ray-box intersection algorithm and efficient dynamic voxel rendering", JCGT 2018: <https://research.nvidia.com/labs/rtr/publication/majercik2018raybox> [V].
- **Idea.** Draw each middle-distance tree's box (or the screen rectangle bounding it). The fragment shader builds the camera ray, clips it to the box exactly as `impostor.rint` does, runs `pickFrame` and `marchFrame`, discards on a miss, and writes the hit depth. The depth test then keeps the nearest hit. A miss by chance (coverage) falls through to the next box because that box's own fragment runs independently. **This reproduces the desktop's primary visibility exactly, by construction.** [E]
- **Done before.** Real time: yes (relief and parallax impostors since 2007). Web: octahedral impostors with a parallax offset exist; a full depth march with depth output and stochastic single-view selection I did not find.
- **WebGPU.** `frag_depth` and `discard`: core. `textureSampleLevel` in loops: fine, no derivatives needed. Atlases as `texture_2d_array` per size class. The cost is overdraw: writing depth turns off early rejection, so every box over a pixel is marched. Two remedies: the `fragment_depth` extension with `greater` (the hit is never nearer than the box's front face) once Chrome re-enables it [V]; or, today, **manual early rejection in slabs**: sort tiles front to back, draw in 4 to 8 depth slabs, copy the depth buffer between slabs, and have the fragment shader discard before marching when the box's front face is behind the copied depth. [E]
- **Cost [E].** The phone's counters suggest about 11 atlas reads per march and 3.8 marches before a hit when ordered, 9.6 if unordered. Half the screen in this band at 2 to 4 marches per pixel is 25 to 50 M texture reads: **2 to 6 ms, the same at 4 M and 16 M** (this band does not grow with the far field).
- **Picture.** Primary visibility identical to desktop given the same random thresholds. No shadows by itself.
- **First experiment.** One variant, 10,000 instances, cube proxies, a WGSL port of `pickFrame` and `marchFrame`, depth written. Compare a converged capture with the desktop from the same camera. Then count fragments marched with and without the slab trick.

#### B2. A 2.5D tree grid traced in WGSL (shadow rays first)

- **Source.** Amanatides and Woo, "A fast voxel traversal algorithm for ray tracing", 1987 [M]. Kalojanov, Billeter, Slusallek, "Two-level grids for ray tracing on GPUs", 2011 [M]. Lefebvre and Hoppe, "Perfect spatial hashing", 2006 [M]. A pure-compute BVH tracer for WebGPU: <https://github.com/codedhead/webrtx> [V].
- **Idea.** Trees stand on a surface, so the acceleration structure can be two-dimensional. Per tree tile: a grid whose cells hold up to about 4 tree indices, plus a pyramid of maximum canopy heights. A ray walks tiles, then cells by DDA (`tMax.x += tDelta.x` or `tMax.z += tDelta.z`, whichever is smaller), skipping any cell or block whose maximum height is below the ray over that span, and runs the same box test and march on the trees it finds.
  - A shadow ray only has to travel `H_max * cot(sun elevation)` horizontally: 52 m for 30 m trees with the sun at 30 degrees, about ten 5.5 m cells. [E]
- **Done before.** Real time: grids on GPUs, yes. Web: BVH tracers in WGSL exist [V]; I found no published rays-per-second figure for a browser, and no tree-specific grid. The one build figure found: an LBVH over 218,000 triangles in 12.5 ms on an integrated GPU (self-reported forum post) [V].
- **WebGPU.** Storage buffers and bounded loops. Fits in the resolve pass of A2 or the fragment shader of B1.
- **Cost [E], low confidence.** Shadow rays only: 2 M rays x (about 10 cells + 1.6 marches of 11 reads) is roughly 50 to 60 M reads, **2 to 5 ms**. Primary rays as well (replacing B1 and A2): **6 to 15 ms**, because rays near the horizon cross many cells.
- **Picture.** The closest to desktop of anything here: the shadow is the same layered march through the same baked views, so dappled light survives. Limited by how far the grid is kept (near and middle distance).
- **First experiment.** One 305 m tile, 4,096 trees, a 64 x 64 grid, a full-screen pass tracing primary rays only. Compare with the desktop capture and log cells visited per ray.

#### B3. Canopy height field per tile with maximum mipmaps (far shadows and far aggregate)

- **Source.** Tevs, Ihrke, Seidel, "Maximum mipmaps for fast, accurate, and scalable dynamic height field rendering", I3D 2008: <https://pure.mpg.de/pubman/item/item_1325622_5/component/file_3590464/i3d08.pdf> [V, abstract via search]. Dick, Krüger, Westermann, GPU terrain ray casting, Eurographics 2009 [V, mention]. "Optimally fast soft shadows on curved terrain with dynamic programming and maximum mipmaps": <https://arxiv.org/abs/2005.06671> [V, title only].
- **Idea.** Splat every tree's crown profile into a per-tile map of canopy top height and foliage density (a compute pass when the tile streams in). Level k of the pyramid stores the maximum over 2^k x 2^k texels. A ray toward the sun descends a level where it might hit and rises where it clears the maximum: near-logarithmic steps [V]. Light through the crown layer: `T = exp(-sum(density * length inside the crown layer))`, or the linear form in C3 where trees are evenly spaced.
- **Done before.** Real time: yes, for terrain. Web: terrain ray marching is common; a canopy map for forest shadows I did not find.
- **WebGPU.** Core. Built on the GPU, no download.
- **Cost [E].** 2 M pixels x 8 to 16 steps: **1 to 2 ms, independent of tree count.** The bake is proportional to trees per new tile.
- **Picture.** Far shadows become soft and statistical: terrain and stand shadows are right, the dapple of individual leaves is gone. Acceptable only beyond the distance where the desktop's shadow detail is under a pixel; that distance must be found with captures.
- **First experiment.** One tile: splat 4,096 crowns into a 256 x 256 height map, build the pyramid, march to the sun in a full-screen pass, and compare the ground shadow with the desktop's at 0.5, 2 and 8 km.

#### B4. Cone maps and relief acceleration inside each view

- **Source.** Policarpo and Oliveira, "Relaxed cone stepping for relief mapping", GPU Gems 3 ch. 18: <https://developer.nvidia.com/gpugems/gpugems3/part-iii-rendering/chapter-18-relaxed-cone-stepping-relief-mapping> [V].
- **Idea.** Store per texel the widest cone (ratio c) that the ray can cross without passing through the surface more than once; step straight to the cone's edge, then refine by halving. With gap g between ray and surface at the texel and a ray direction of horizontal speed `|d_xy|` and depth speed `d_z`: `t_step = c * g / (|d_xy| + c * d_z)` [E, derived]. The chapter reports that 15 cone steps and 6 halvings remove most artefacts [V].
- **Done before.** Real time: yes. Web: I did not look.
- **WebGPU.** One more channel per view texel.
- **Cost.** Would cut the 40-step march, but adds a channel to an atlas that is already 6.3 GB, and the phone's measurement says a cheaper bound (depth bounds per block) gained only 2 to 5% [V].
- **Picture.** Unchanged if exact.
- **Take.** Low priority. Listed for completeness; see rejected.

#### B5. Linear BVH over all instances in WGSL

- **Source.** Karras, "Maximizing parallelism in the construction of BVHs, octrees, and k-d trees", HPG 2012 <https://research.nvidia.com/publication/2012-06_maximizing-parallelism-construction-bvhs-octrees-and-k-d-trees> [M].
- **Take.** Morton-sort the boxes, build the tree in parallel, traverse without a stack. General, but trees do not need a general structure: B2's grid has no build and shorter traversal. See rejected.

---

### C. Aggregates and prefiltering for the far field

#### C1. Stochastic simplification of aggregate detail

- **Source.** Cook, Halstead, Planck, Ryu, SIGGRAPH 2007: <https://doi.org/10.1145/1276377.1276476>, abstract at <https://history.siggraph.org/?p=115388> [V, abstract]. Real-time relative: Gumbau et al., "View-dependent pruning for real-time rendering of trees", Computers and Graphics 2011: <https://repositori.uji.es/xmlui/handle/10234/47365> (prunes leaves within a tree on the GPU and "adjusts leaf area and color" [V, abstract]).
- **Idea.** Draw a random subset of the elements and alter the survivors so the whole looks the same.
  - Fraction kept at normalised distance z: `u = z^(-log_h 2)`, with h the distance at which half remain [M]. **The desktop's rule (1/4 per doubling of distance) is this with h = sqrt(2).** [E]
  - Pruning order: a fixed random or stratified rank per element, so the kept set at one distance contains the kept set at any greater distance [V, from the paper's text via search].
  - Area: scale each survivor's area by 1/u so coverage is unchanged. With a fade band of width t in rank (elements about to go shrink linearly instead of vanishing) the scale is `1 / (u - t/2)` [E, derived; I believe it matches the paper].
  - Contrast: a pixel averaging k elements has colour variance `sigma^2 / k`; with `u * k` elements it rises to `sigma^2 / (u * k)`. Restore it by pulling colours toward the mean: `c' = mean + (c - mean) * sqrt(u)`, clamped where fewer than one element per pixel remains [M for the idea, E for this simple form].
- **Done before.** Real time: within single trees (Gumbau). For whole forests of instances in a browser: not found.
- **WebGPU.** Nothing. It removes work.
- **Cost [E].** Negative. Where crowns are under a pixel a point may stand for m trees with write probability `min(1, m * a)`, so the instance stream is bounded by the number of forest pixels (about 2 M) instead of 16 M.
- **Picture.** The desktop deliberately keeps true tree size and lets the terrain shader stand in for the dropped trees. Area scaling changes silhouettes on ridges wherever a crown is more than a pixel, so it is **only a candidate where crowns are sub-pixel**, where size has no visible meaning. There the mean is the same and the tint variance (which the contrast term preserves) is the thing to check in captures.
- **First experiment.** With A2: at a fixed far view, draw (a) every record with probability a and (b) one in four records with probability 4a and the contrast-corrected tint. Compare converged captures and the instance count.

#### C2. A geometric-optical canopy model for sub-pixel and dropped trees

- **Source.** Li and Strahler, "Geometric-optical bidirectional reflectance modeling of the discrete crown vegetation canopy: effect of crown shape and mutual shadowing", IEEE TGRS 1992: <https://ntrs.nasa.gov/citations/19930063759> [V, abstract: "formulas describing the hotspot and mutual-shadowing effects are derived"]. Kernel form: Wanner, Li, Strahler, 1995 [M]. Closest real-time work: Bruneton and Neyret (C6).
- **Idea.** Remote sensing has the closed-form mean radiance of a pixel full of randomly placed crowns: the pixel is a mix of sunlit crown, sunlit ground, shaded crown and shaded ground, `R = K_C*C + K_G*G + K_T*T + K_Z*Z`, and the proportions follow from the Boolean model of random discs. All [M]:
  - Crowns are spheroids of horizontal radius r, vertical radius b, centre height h, with density lambda per square metre. Stretch them to spheres: `theta' = atan((b / r) * tan(theta))`.
  - Probability of seeing ground along a direction: `P_gap(theta) = exp(-lambda * pi * r^2 * sec(theta'))`.
  - Ground both seen and sunlit: `K_G = exp(-lambda * pi * r^2 * (sec(theta_i') + sec(theta_v') - O))`.
  - Overlap of the view and sun shadows of one crown: `O = (1/pi) * (t - sin(t) * cos(t)) * (sec(theta_i') + sec(theta_v'))`, with `cos(t) = (h / b) * sqrt(D^2 + (tan(theta_i') * tan(theta_v') * sin(phi))^2) / (sec(theta_i') + sec(theta_v'))` and `D^2 = tan^2(theta_i') + tan^2(theta_v') - 2 * tan(theta_i') * tan(theta_v') * cos(phi)`.
  - Sunlit share of the visible crown: `(1 + cos(xi')) / 2`, with `cos(xi') = cos(theta_i') * cos(theta_v') + sin(theta_i') * sin(theta_v') * cos(phi)`.
  - When view and sun coincide, O is the whole shadow and no shade is seen: the hotspot.
- **Why it fits.** Every parameter is known here without fitting: lambda is the dropped density (candidate density times one minus the kept fraction), r, b, h come from the species' bounds, C and G from the atlas means and the ground colour. The terrain shader's "pixel average" of dropped trees becomes a function of sun and view direction that agrees with what tracing those trees would average to, including the shadow they would have cast on the ground. [E]
- **Done before.** Real time: not as far as I can find (it is used to invert satellite images). Web: no.
- **WebGPU.** Arithmetic in the terrain shader.
- **Cost [E].** Under 0.1 ms. Independent of tree count.
- **Picture.** Should move the far field toward the desktop result wherever dropped trees are currently a flat average: darker away from the sun, a bright hotspot around the anti-solar point, ground shadow in sparse stands. The model assumes Poisson placement; ours is a jittered grid, which shades less ground at the same density (see C3). Verify against a desktop render with thinning switched off.
- **First experiment.** A standalone WGSL function `canopy(lambda, r, b, h, sun, view) -> (K_C, K_G, K_T, K_Z)` plotted over view angle, checked against a brute-force count from a desktop capture of one flat tile of known density.

#### C3. SGGX microflakes: a tree as one voxel, and non-exponential transmittance

- **Source.** Heitz, Dupuy, Crassin, Dachsbacher, "The SGGX microflake distribution", SIGGRAPH 2015: <https://research.nvidia.com/publication/2015-08_sggx-microflake-distribution> [V, abstract]. Loubet and Neyret, "Hybrid mesh-volume LoDs for all-scale pre-filtering of complex 3D assets", CGF 2017: <https://diglib.eg.org/handle/10.1111/cgf13138> [V, abstract]. Vicini, Jakob, Kaplanyan, "A non-exponential transmittance model for volumetric scene representations", SIGGRAPH 2021: <https://rgl.epfl.ch/publications/Vicini2021NonExponential> [V, abstract].
- **Idea.**
  - SGGX stores the projected area of a cloud of small flakes in any direction as a symmetric 3 x 3 matrix S (6 numbers): `sigma(w) = sqrt(w^T S w)`; the flake normal distribution is `D(m) = 1 / (pi * sqrt(det S) * (m^T S^-1 m)^2)` [M].
  - Loubet and Neyret keep surfaces larger than the target resolution as mesh and turn sub-resolution detail (they name trees) into a microflake volume, with a voxelisation "that preserves local occlusion" [V].
  - **Proposed use [E]: a far tree is a single voxel.** Fit S per variant from the bake: the 144 views each give the crown's covered area A_k in direction w_k, and `A_k^2 = w_k^T S w_k` is linear in the 6 unknowns, so S is a least-squares solve. Ten numbers per variant (S, mean albedo, density) then give coverage from any direction, smoothly, with no view table and no seams between views, and a phase function for shading.
  - Transmittance. Vicini et al. model "a continuum between the linear transmittance that opaque surfaces exhibit and the traditional exponential transmittance" [V]. Exponential, `T = exp(-tau)`, is right for randomly placed occluders; evenly spaced occluders (our jittered candidates) block light nearly linearly, `T = max(0, 1 - tau)` at low optical depth, because they do not overlap by chance. The far-field shadow and gap terms in B3 and C2 should carry a blend parameter fitted to the placement. [E]
- **Done before.** Real time: SGGX is used in production volume rendering; the hybrid levels of detail and the non-exponential model are offline path tracing [M]. Web: not found.
- **WebGPU.** A small uniform or storage table.
- **Cost [E].** Shading cost of A2's resolve; no extra pass.
- **Picture.** An ellipsoidal approximation of the crown's silhouette area: fine under a pixel, wrong for a recognisable shape. Use only in the far band.
- **First experiment.** Offline script: fit S for five variants from their depth and coverage atlases, plot fitted against baked coverage over the 144 views, and report the worst error. If under a few percent, swap it into A2's write probability.

#### C4. Volumetric billboards and slice forests

- **Source.** Decaudin and Neyret, "Rendering forest scenes in real-time", EGSR 2004: <https://diglib.eg.org/items/3c60ca3a-63b0-4a34-8e07-3bd2908aff7b>. "Volumetric billboards", CGF 2009: <https://diglib.eg.org/handle/10.2312/CGF.v28i8pp2079-2089>.
- **Idea.** Forest patches stored as 3D textures of colour and opacity, tiled aperiodically over the terrain and drawn as stacks of blended slices; "thousands of trees with full parallax", needing only "3D textures and decent fill and vertex transform rates" [V, author's page via search]. The 2009 paper handles overlapping objects "without requiring any primitive sorting" and names the geometry shader among its keywords [V].
- **Done before.** Real time: yes (2004, 2009). Web: not found.
- **WebGPU.** 3D textures: yes, and BC-compressed 3D since Chrome 139. Geometry shaders: no; the slicing would move to compute or instancing.
- **Cost [E].** Fill-bound: tens of blended slices over every forest pixel. 4 to 10 ms, independent of tree count.
- **Picture.** A new look, not the desktop's: filtered and soft, repeated patches, no per-tree identity for the dissolve into impostors.
- **Take.** The aperiodic-tiling idea is worth keeping for C2 and B3; the slices themselves lose to A2. See rejected.

#### C5. Learned and aggregated appearance (offline today)

- **Source.** Bako, Sen, Kaplanyan, "Deep appearance prefiltering", TOG 2022: <https://arxiv.org/abs/2211.05932>. Weier et al., "Neural prefiltering for correlation-aware levels of detail", SIGGRAPH 2023: <https://graphics.cg.uni-saarland.de/publications/weier-2023-neural-lod.html>. Zhou et al., "Appearance-preserving scene aggregation for level-of-detail rendering", TOG 2024: <https://arxiv.org/abs/2409.03761>.
- **Idea.**
  - Bako: a sparse voxel octree with a latent vector per voxel decoded by a small network; a per-view coverage mask carries the correlation between occluders. Training data "takes days to precompute", and it "is only faster than ray tracing at coarser LoD scales" [V].
  - Weier: two small networks on a sparse multi-level voxel grid, one for appearance and one for point-to-point visibility, 10 to 20 minutes of training per asset, "interactive to real-time framerates, depending on the level of detail" [V].
  - Zhou: an aggregated BSDF per voxel (the far-field appearance of everything inside, a 4D function) in closed-form factors, plus aggregated boundary visibility for long-range occlusion, compressed with wavelets [V, abstract and supplement].
- **Done before.** Real time: Weier claims interactive rates natively. Web: no.
- **WebGPU.** Network inference per sample in WGSL is possible but costs a matrix chain per texture read.
- **Cost.** Not estimated; see rejected for runtime use.
- **Take.** Useful as a **baking** idea, not a runtime one: Zhou's split into an aggregated appearance and an aggregated boundary visibility is exactly the pair (C3's one-voxel tree, B3's canopy map) proposed above, and their fitting procedure could replace my least-squares guess.

#### C6. Bruneton and Neyret: the nearest prior art for the whole problem

- **Source.** "Real-time realistic rendering and lighting of forests", CGF 2012: <https://doi.org/10.1111/j.1467-8659.2012.03016.x>, authors' page <https://evasion.inrialpes.fr/Membres/Eric.Bruneton/index.en.html>.
- **Idea.** Two representations with a seamless transition: z-fields for near trees (low-resolution precomputed views of each tree mesh) and shader-maps for far trees (a terrain map modulating a forest shader); the stated problem is "millions of trees on a wide range of distances, from the camera to the horizon", and the claim is real time "without popping nor aliasing" [V, abstract via search]. Their appendix uses 181 views per tree [V, via search]. From memory, the far shader includes a hotspot term and sky light, and the system ran in their planet renderer on OpenGL [M].
- **Done before.** Real time: yes, 2012, desktop OpenGL. Web: not found.
- **Take.** This is the paper to read in full before building C2 and B3 (the publisher's page refused automated reading today). It is the existing proof that the middle band can be precomputed depth views and the far band a shaded map. What it lacks, and we have, is exact agreement with a ray-traced reference.

---

### D. Points and splats

#### D1. Sequential point trees and prefix-ordered surfels per species

- **Source.** Dachsbacher, Vogelgsang, Stamminger, "Sequential point trees", SIGGRAPH 2003: <https://history.siggraph.org/?p=115911>. Deussen et al., "Interactive visualization of complex plant ecosystems", IEEE Vis 2002: <https://graphics.uni-konstanz.de/publikationen/Deussen2002Interactivevisualizationcomplex/index.html>.
- **Idea.** A point hierarchy flattened into one array sorted by level of detail, so that "the amount of detail can be adjusted by rendering a smaller prefix" of the buffer, with no traversal [V]. Deussen replaces plant geometry by points and lines and reduces "to any desired number of primitives" [V].
- **Applied here [E].** Per species a surfel list in prefix order (a few thousand to 50,000 surfels with colour and normal); a middle-distance tree draws the first n surfels, n proportional to its pixel area, through A2's compute rasteriser. Occlusion and coverage come from the points themselves.
- **Done before.** Real time: yes, 2002 to 2003. Web: point clouds yes; per-species instanced prefixes not found.
- **WebGPU.** Same as A2.
- **Cost [E].** About 2 to 4 points per covered pixel: 4 to 8 M points for the middle band, 1 to 3 ms. It replaces B1's march with no texture reads at all.
- **Picture.** A different representation from the desktop's atlases: silhouettes and colour should match if the surfels are sampled from the same meshes, but parallax, coverage and holes need capture comparison. Surfel data is megabytes per species, not hundreds.
- **First experiment.** Sample one tree mesh to 50,000 surfels in sample-elimination order (E1); draw prefixes of 500, 5,000, 50,000 at matching distances with A2; compare with the desktop impostor at each.

#### D2. Gaussian splats per species, rasterised without sorting

- **Source.** Kerbl et al., "3D Gaussian splatting", 2023: <https://arxiv.org/abs/2308.04079> [M]. Kheradmand et al., "StochasticSplats", ICCV 2025: <https://arxiv.org/abs/2503.24366>. Kerbl et al., hierarchical Gaussians, 2024: <https://arxiv.org/abs/2406.12080>. "A LoD of Gaussians", 2025: <https://arxiv.org/abs/2507.01110>. Enderton et al., "Stochastic transparency", 2010: <https://research.nvidia.com/publication/2011-08_stochastic-transparency>.
- **Idea.** Sorted alpha blending is replaced by an unbiased Monte Carlo estimate: draw u uniformly, keep a fragment if `u < alpha_i` and it passes the ordinary depth test; then the visible sample is splat i with probability `alpha_i * product over nearer k of (1 - alpha_k)`, which is the blending weight [V]. No sort, no popping, noise instead [V].
- **Done before.** Real time: yes. On an RTX 4090 the paper's teaser reports 2.7 ms at 1 sample per pixel and 6.5 ms at 16 [V]; "more than four times faster than sorted rasterization" at reasonable quality [V]. The hierarchical paper selects a cut through a tree of merged Gaussians with interpolation between levels [V]; the follow-up uses sequential point trees for that cut [V]. Web: sorted splat viewers exist (D3); a stochastic one I did not find. Instanced per-species splats for vegetation: not found.
- **WebGPU.** Hardware quads with `discard` and a depth write, or A2's compute path with footprint loops.
- **Cost [E].** As D1 with larger footprints: 2 to 6 ms for the middle band.
- **Picture.** This is the desktop's own estimator (coverage by chance, resolved over time), which is why it is attractive. But the asset is new: Gaussians fitted to renders of each tree, with a fitting error of their own.
- **First experiment.** Skip fitting: turn D1's surfels into isotropic splats with opacity, apply the stochastic test in A2, and see whether soft edges fix what hard points get wrong.

#### D3. Sorted splats (for reference)

- **Source.** WebSplatter, 2026: <https://arxiv.org/abs/2602.03207>.
- **Numbers [V].** A 5.8 M splat scene takes 9.5 ms a frame on an RTX 3070 in Chrome and 63.7 ms on a MacBook Air M4; sorting is about a quarter of the frame. Their sort avoids "the lack of global atomics in WebGPU". See rejected.

---

### E. Sampling and ordering mathematics

#### E1. Progressive blue-noise ordering of the trees in a tile

- **Source.** Yuksel, "Sample elimination for generating Poisson disk sample sets", Eurographics 2015: <https://cemyuksel.com/research/sampleelimination/>. Kopf et al., "Recursive Wang tiles for real-time blue noise", SIGGRAPH 2006: <https://johanneskopf.de/publications/blue_noise>, explainer <https://prideout.net/recursive-wang-tiles/>.
- **Idea.**
  - Sample elimination: give each sample the weight `w_i = sum over neighbours j of (1 - d_ij / (2 * r_max))^alpha` (alpha about 8, `r_max` the largest disc radius N samples can have in the domain) and repeatedly remove the heaviest [M for the formula]. The removal order reversed is a progressive order: "introducing these samples one by one produces subsets with blue noise characteristics" [V].
  - Recursive Wang tiles: each tile holds a progressive point sequence and subdivides recursively, so one can "zoom into point sets by an arbitrary amount while keeping apparent density constant", deterministically and locally [V].
- **Applied here [E].** Store each tile's trees in this order. Then **any density is a prefix**: a tile at distance d draws its first `n = N * u(d)` records. Thinning becomes a count per tile instead of a test per instance per pixel, every subset is evenly spread (no clumps or holes as trees drop out), coarser tiles are prefixes of finer ones, and the last few records of the prefix fade (Cook's band, or the existing dissolve restricted to them) so nothing pops. This is the sequential-point-tree idea (D1) applied to instances.
- **Done before.** Real time: the Wang-tile paper is real time (2006). For tree thinning in a browser: not found.
- **WebGPU.** None; it makes A1 and A2 cheaper (instance count becomes the sum of the prefixes).
- **Cost [E].** Negative at run time. Ordering 4,096 points per tile once is a few milliseconds on the CPU, or free if the candidates are the tile set's precomputed sequence.
- **Picture.** The desktop keeps a random 1/4^k subset and dissolves per pixel; a blue-noise subset has the same density with less clumping. That is a (small) visible difference in which trees stand at a given distance, so the desktop would have to adopt the same order for captures to match. Flagged as a decision for the user.
- **First experiment.** Offline: order one tile's candidates by sample elimination; render prefixes of 1/4, 1/16, 1/64 beside the current random subsets (points only) and compare evenness; then drive A2 by prefix length.

#### E2. Hashed alpha testing and blue-noise thresholds

- **Source.** Wyman and McGuire, "Hashed alpha testing", I3D 2017: <https://research.nvidia.com/labs/rtr/tag/alpha-testing/>. Enderton et al. (D2).
- **Idea.** The coverage threshold is a hash of object-space position quantised to a grid about one pixel across, `tau = hash(floor(p * s))` with s chosen from the screen-space derivative of p and blended between two power-of-two scales, so the noise sticks to the surface instead of swimming [M]. The alternative is a screen-space blue-noise sequence over time, which has the same mean with less visible error per frame [M].
- **Done before.** Real time: yes. Web: alpha hashing is in three.js [M].
- **WebGPU.** None.
- **Cost.** Nil.
- **Picture.** Same converged image as the desktop's white-noise threshold; less noise before convergence. Changing the threshold source changes individual frames, not the mean.
- **First experiment.** In B1, swap the per-(pixel, frame, tree) hash for a blue-noise texture offset by the tree id; measure error against the converged image after 1, 4, 16 frames.

#### E3. Stochastic level-of-detail selection

- **Source.** Lloyd, Klehm, Stich, "Implementing stochastic levels of detail with Microsoft DirectX Raytracing", NVIDIA blog 2020: <https://developer.nvidia.com/blog/implementing-stochastic-lod-with-microsoft-dxr> [V, that it exists and covers stochastic transitions; the 8-bit mask limits it to eight levels].
- **Take.** The desktop already does this per pixel (`meshFade`, the cull dissolve, `thinLevels`). In a rasteriser it carries over unchanged: each band's shader discards with the same `lodRand` test. Nothing to research; it must simply be ported with the same hash so the bands cross-fade identically.

---

### F. Compression of many-view impostor data

A sibling session studies this in detail. This section gives the mathematics and one proposal it may
not have.

First, what the browser needs at all [E]: the far band needs only the top atlas levels (a few
texels per view), the middle band the base atlas (levels from 1/4 resolution, about 1/16 of the
bytes [V, `atlas.rs`]), and the full levels are seen only within a few hundred metres [V], where a
browser build might use meshes for longer instead. 6.3 GB / 16 is about 400 MB before any further
compression.

#### F1. Bake in the browser from the meshes

- **Source.** This repository: the phone build bakes its atlases on the device at start, 9 s for 8 kinds [V, notes]. The desktop BC-encodes on the GPU (`bcenc.comp`) [V].
- **Idea [E].** Ship the meshes (needed for near trees anyway) and bake the views with the rasteriser: 144 orthographic depth, albedo and normal views per variant, coverage-weighted mips, BC encoding in compute. The baked occlusion and visibility, which the desktop gets from rays, can be estimated from the views themselves: a texel's visibility toward direction k is whether it survives the depth test when warped into view k, so the 144 depth maps are 144 shadow maps. Cache the result in the origin's private file system.
- **Done before.** Baking impostors at load is common [M]; visibility from the view set itself I have not seen.
- **WebGPU.** Core. Storage quota for the cache.
- **Cost.** Load time, not frame time: seconds per variant.
- **Picture.** Albedo, normal, depth: the same as desktop if the same supersampling is used. Occlusion and visibility: an approximation of the ray-traced bake; must be compared.
- **First experiment.** Bake one variant's depth and albedo atlas in WebGPU and difference it against the desktop cache file for the same variant.

#### F2. Key views plus depth-warp pruning (from immersive-video coding)

- **Source.** MPEG immersive video, described in <https://arxiv.org/abs/2206.02588> and related papers [V, via search]. Shade et al., "Layered depth images", SIGGRAPH 1998 [M].
- **Idea.** The 144 views show the same crown. Keep a few "basic" views whole. For each other view, warp every texel through its depth into the views already kept; if a kept texel lands at the same depth with the same colour, mark it redundant; pack what remains into patches [V for the scheme]. The decoder re-synthesises each pruned view by warping the kept ones and pasting its patches.
- **Applied here [E].** Use it **for transport only**: the client rebuilds all 144 views in a compute pass at load and BC-encodes them, so the runtime march and its random access are untouched. Each surface point is then stored about once instead of once per view that sees it. My estimate is 5 to 20 times fewer texels before entropy coding, on top of whatever the image codec gives. Unverified.
- **Done before.** In video codecs, yes. For impostor atlases: not found.
- **WebGPU.** Core compute at load.
- **Cost.** Load time.
- **Picture.** Lossy where the warp disagrees with the original view (foliage coverage is not a surface). The residual patches bound the error; a threshold must be chosen by capture comparison.
- **First experiment.** Offline script on one variant: keep 9 views, warp, count the texels of the other 135 that are not reproduced within a tolerance. That fraction is the achievable ratio.

#### F3. View-dependent factorisation

- **Source.** Chen et al., "Light field mapping", SIGGRAPH 2002: <https://www.cs.unc.edu/Research/stc/publications/Chen_sig02.pdf> [V, abstract]. Vasilescu and Terzopoulos, "TensorTextures", SIGGRAPH 2004: <https://alumni.media.mit.edu/~maov/tensortextures/Vasilescu_siggraph04.pdf> [V, via search].
- **Idea.** A light field over a surface factors as `f(p, w) = sum over k of g_k(p) * h_k(w)`: K surface maps and K view maps instead of one image per view. Chen et al. report "data sets up to four orders of magnitude smaller" after also compressing the factors, at interactive rates [V]. TensorTextures does the same with an N-mode SVD over view and light [V].
- **Applied here [E].** It needs a common parameterisation p across views. Impostor views are separate projections, so a texel index does not mean the same point in two views; a direct SVD across the 144 frames would mostly encode parallax. It works only after F2's warp has put the views into correspondence, and then on the residual colour and normal, which are nearly view-independent for diffuse leaves. Expect little beyond F2.
- **Take.** Second-order; see rejected as a first step.

#### F4. Supercompressed transport and GPU encoding on load

- **Source.** Basis Universal and KTX2: <https://github.com/BinomialLLC/basis_universal> [V].
- **Numbers [V].** ETC1S is "roughly .3-3 bpp"; UASTC is 8 bits per texel, the same as BC7, and relies on Zstandard in KTX2; both transcode to BC1-5, BC7, ETC and ASTC, with a WebAssembly transcoder. BC3 and BC5 are 8 bits per texel [V, `renderer.rs`].
- **Applied here [E].** ETC1S against BC at 8 bits is 3 to 25 times smaller on the wire but lower quality, and its two-channel support for the depth + coverage and normal images needs checking. The alternative the desktop already has: ship an ordinary image codec's output and BC-encode on the GPU at load.
- **Picture.** ETC1S is visibly lossier than BC3; depth errors turn into silhouette errors in the march. Must be compared per image type.
- **First experiment.** Belongs to the sibling session.

#### F5. Neural texture compression

- **Source.** Vaidyanathan et al., "Random-access neural compression of material textures", SIGGRAPH 2023: <https://research.nvidia.com/labs/rtr/neural_texture_compression/>. Weinreich et al., "Real-time neural materials using block-compressed features", Eurographics 2024: <https://arxiv.org/abs/2311.16121>. Fujieda and Harada, "Neural texture block compression", 2024: <https://arxiv.org/abs/2407.09543>.
- **Numbers [V].** 0.2 to 1.0 bits per pixel per channel against about 4 for high-quality BC; "16x more texels" at the same storage; compression takes 1 to 15 minutes per 4k material set on an RTX 4090. Weinreich stores the learned features as ordinary BC6 textures. Fujieda reports "up to about 70% less storage" with decoding to BC at load.
- **Applied here [E].** All four atlas images of a variant share structure (albedo, normal, depth and coverage of the same leaves), which is the case these methods exploit. But decoding per sample puts a small network inside a 40-step loop (see rejected). The usable form is Fujieda's: **decode once at load into BC**, which is F4 with a better codec.
- **Done on the web.** Not found.
- **First experiment.** Belongs to the sibling session; flagged as the highest-ratio published codec that still ends in plain BC textures.

## 5. What combines with what

The proposed pipeline, by band [E]:

| Band | Visibility | Shading and shadow |
|---|---|---|
| Near | meshes, hardware rasteriser | shadow rays through B2's grid |
| Middle | **B1** boxes + the existing march (or D1/D2 as a challenger) | **B2** grid-traced shadow rays: the same layered march as desktop |
| Far | **A2** compute points and micro-splats, instance stream set by **E1** prefixes and **A1** culling | view table or **C3** one-voxel fit; shadow from **B3** canopy map |
| Beyond | none | **C2** canopy model in the terrain shader, with C3's transmittance blend |

Pairs that need each other:

- **A2 + E1 + A1.** Prefix ordering turns level-of-detail selection into a count per tile; culling then touches tiles, not instances; the point rasteriser draws what is left. Together they are the far field.
- **B1 + B2.** B1 gives exact primary visibility but no shadows; B2 gives the shadows by the desktop's own march. B2's grid can later take over primary rays if B1's overdraw is the bottleneck.
- **B3 + C2 + C3.** The canopy map says how much foliage lies between a point and the sun; C2 says what a pixel of unresolved forest looks like; C3 says whether that light falls off exponentially or linearly. They are one model of the unresolved forest and should be validated together against a desktop render with thinning off.
- **C1 only inside A2.** Area and contrast compensation are safe only where crowns are sub-pixel.
- **F1 or F2, then F4/F5.** Rebake or prune first (removes redundancy between views), then code what is left.
- **E2 with everything stochastic.** Same means, less noise before the temporal filter converges.

All stochastic choices (view, coverage, dissolve, thinning) must use the desktop's hashes so that
band boundaries and captures agree.

## 6. Ranked top 10

Ranked by expected value: chance of working x how much of the problem it removes. "Novel" marks
ideas whose mathematics I could not find implemented in real time or on the web.

| # | Experiment | Band | Est. cost at 4 M / 16 M [E] | Picture vs desktop | Risk |
|---|---|---|---|---|---|
| 1 | **A2** compute point and micro-splat rasteriser + visibility resolve | far | 1 to 2 ms / 2 to 4 ms | equal in expectation for sub-pixel trees | low |
| 2 | **B1** box proxies running the existing march, with slab early-rejection | middle | 2 to 6 ms, flat | primary visibility identical | low to medium (overdraw) |
| 3 | **E1** progressive blue-noise prefix order per tile (with **C1** compensation as an option) | far | negative | same density, more even; needs desktop to adopt the order | low; a decision for the user |
| 4 | **A1** compute culling, two-pass depth pyramid, one indirect draw per band | all | 0.2 to 0.5 / 0.5 to 2 ms | none | low |
| 5 | **B2** 2.5D tree grid in WGSL for shadow rays | near, middle | 2 to 5 ms, flat | shadows by the desktop's own march | medium |
| 6 | **B3** canopy height map with maximum mipmaps for far shadows | far | 1 to 2 ms, flat | statistical shadows, no dapple | medium |
| 7 | **C2** geometric-optical canopy model for sub-pixel and dropped trees (novel) | beyond | under 0.1 ms | should move toward desktop; unproven | medium |
| 8 | **F2 / F1** depth-warp pruning of the 144 views, or rebake in the browser (novel) | download | load time | lossy by a tolerance | medium |
| 9 | **C3** SGGX one-voxel tree and linear-to-exponential transmittance (novel) | far | none extra | ellipsoid silhouette; sub-pixel only | medium |
| 10 | **D1 / D2** prefix-ordered surfels or stochastic splats per species | middle | 1 to 6 ms, flat | new representation; must be proven | high |

Run **A0** (instanced quads) first as the control: its number is what the rest are compared with.

First experiment for each (each fits in a day):

1. **A2.** 16 M points from the exported records, two-pass `atomicMin` on `atomic<u32>`, resolve to a flat colour per variant. Report ms per pass at 1, 4, 16 M and stability under the temporal filter.
2. **B1.** One variant, 10,000 instances as cubes, WGSL port of `pickFrame` and `marchFrame`, depth written. Converged capture against desktop; fragments marched with and without depth slabs.
3. **E1.** Order one tile by sample elimination; show prefixes of 1/4, 1/16, 1/64 beside the current random subsets; then drive experiment 1 by prefix length.
4. **A1.** Per-instance frustum cull with atomic append and an indirect draw; count checked against the CPU; time at 4 and 16 M.
5. **B2.** One tile, 4,096 trees, 64 x 64 grid, full-screen pass tracing primary rays; compare with desktop and log cells visited per ray. Shadow rays next.
6. **B3.** Splat one tile's crowns into a 256 x 256 height map, build the pyramid, march to the sun; compare the ground shadow with desktop at 0.5, 2, 8 km.
7. **C2.** A WGSL function returning the four proportions; check against a brute-force count from a desktop capture of a flat tile of known density, over view and sun angle.
8. **F2.** Offline: keep 9 of 144 views of one variant, warp, count unreproduced texels. That fraction is the ratio.
9. **C3.** Offline: least-squares fit of S for five variants from baked coverage; report the worst error over the 144 views.
10. **D1.** 50,000 surfels of one tree in prefix order through experiment 1's rasteriser at three distances; compare with the desktop impostor.

## 7. Rejected, and why

| Idea | Reason |
|---|---|
| Hardware quads or boxes for all 4 to 16 M trees | Pixel-sized primitives are what the triangle pipeline is worst at; published point throughput is up to 10 times lower than compute [V]. Kept only as the control (A0). |
| Blending the three nearest views | Ghosts; the desktop removed it for that reason [V, `impostor.rint`]. Stochastic single view instead. |
| Depending on multi-draw indirect | Experimental and flagged in Chrome only [V]. One indirect draw per band suffices. |
| Nanite-style meshlets for far trees | Simplifying foliage meshes fails; Epic itself switched to voxels for foliage [V]. The WebGPU software rasteriser lacks 64-bit atomics [V]. |
| A general BVH over all instances rebuilt in WGSL (B5) | Trees lie on a surface: a 2D grid has no build and a shorter walk. No published browser traversal rate to plan against. |
| Cone maps per view (B4) | Adds a channel to a 6.3 GB atlas; the phone's cheaper depth bounds gained only 2 to 5%, and arithmetic changes 4% [V]: reads dominate, and cone maps do not cut the reads that matter most (the final refinement and the layered shadow tests). |
| Sorted Gaussian splats (D3) | About 6 M splats already cost 9.5 ms on an RTX 3070 and 64 ms on a recent laptop [V]; a forest needs far more, and sorting pops. |
| Sort-free weighted-sum splatting (<https://arxiv.org/abs/2410.18931>) | Weights are learned per scene and are not a visibility order; the reported gain is 1.23 times [V]. The picture would not be the desktop's. |
| Weighted-blended or moment transparency | Coverage here is binary and resolved over time; these approximate an order the stochastic test gets exactly in expectation. |
| Neural prefiltering or neural texture decoding at run time (C5, F5) | A network evaluation per texture read inside a 40-step march; days (Bako) or tens of minutes (Weier) of training per asset [V]; no browser path. Kept as baking and decode-at-load ideas. |
| Slice forests and volumetric billboards as the main representation (C4) | Fill-bound, needs geometry shaders in its published form, repeats patches, and gives no per-tree identity to dissolve into impostors. |
| View-dependent factorisation as a first compression step (F3) | Needs correspondence between views; without F2's warp it encodes parallax. |
| Billboard clouds (Décoret et al. 2003) [M] | Static planes per tree: more geometry than a box, no parallax, superseded by depth impostors. |
| Hardware occlusion queries | Read back on the CPU a frame or more late; the compute depth pyramid is exact in two passes. |
| Dynamic resolution or upscaling | The user's standing rule: it trades picture for speed. |
| Subgroup tricks from the point-rasteriser papers (warp-wide deduplication) | Depend on an NVIDIA-only partition operation [V]; WebGPU's `subgroups` is on 70% of devices [V] and lacks it [M]. |

## 8. What could not be read

- **Cook et al. 2007**: only the abstract was readable as HTML. The pruning, area and contrast equations in C1 are from memory and my own derivation; check the paper (the Pixar library URL now redirects; use the DOI).
- **Li and Strahler 1992 / Wanner et al. 1995**: only the abstract was confirmed. The kernel equations in C2 are from memory of the standard form used for satellite reflectance products. Check before coding.
- **SGGX, hashed alpha testing, sample elimination**: equations from memory; abstracts verified.
- **Vicini et al. 2021**: abstract only; I deliberately give no formula for their model.
- **Bruneton and Neyret 2012; Decaudin and Neyret 2004, 2009; Loubet and Neyret 2017**: publisher and author pages refused automated reading or redirected. Claims are from search-result abstracts and memory, marked as such.
- **Bauer 2025** (WebGPU against native point rasterisation): the thesis is a PDF only. A fetch tool saved a copy into this session's tool-results folder while attempting to read it; I did not open it, in keeping with the no-download rule. Its numbers would replace my assumed browser penalty.
- **Schütz et al. performance tables**: the abstracts' figures are verified; per-scene table values came through a machine summary and are marked.
- **WebGPU limits table**: default values came through a machine summary of the specification (two confirmed on MDN). The specification body past the table of contents was not fully read, so "not in the specification" means "not in its feature list".
- **`atomic-vec2u-min-max` and `fragment_depth`**: in the specification and in Chrome's notes respectively; I found no statement that either is usable in a shipping browser today.
- I searched for web implementations of each idea; "not found" means not found in a handful of searches, not proven absent.
