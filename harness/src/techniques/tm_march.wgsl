// Technique "march": every plant is a rasterised proxy of its box, and the fragment shader runs
// the desktop engine's own parallax octahedral march (shaders/impostor.rint, primary rays) on the
// camera ray through the pixel: the same box clip, the same frame picked by chance among the
// three around the ray, the same steps, shell, refinement and coverage test, the same level of
// the atlas. A hit writes its own depth, so the depth test keeps the nearest hit of all the
// boxes over a pixel, as the ray tracer's closest hit does; a miss (by geometry or by the
// coverage draw) is discarded and whatever is behind shows.
//
// The Rust side (tm_march.rs) puts a block of `const`s in front of this file: the experiment's
// switches. Names in capitals below that are not declared here come from that block.

struct VariantInfo {
    center_radius: vec4f, // the frames' centre in plant space, w the plant's radius
    frame: vec4f,         // xy half the width and height of a frame (m), z draw distance (0: none), w species class
    atlas: vec4f,         // xy uv scale of this variant's atlas in its layer, z frames per side, w levels
    res: vec4f,           // xy texels per frame at level 0, z layer, w first row of its bounds table
    trans: vec4f,         // rgb mean leaf transmission per unit of albedo
    bmin: vec4f,          // the plant's box; w its crown width (m): the wider of the box's two horizontal sides
    bmax: vec4f,
}

struct MarchParams {
    // xy: where in the pixel this frame's rays go, from its centre (pixels, x right, y down)
    // z: the crown size (pixels) under which a plant is not marched (0: every plant is)
    // w: width of the hand-over band, as a fraction of z
    jitter: vec4f,
    // x: the frame number the random numbers are drawn with, y: frames accumulated before this one
    counts: vec4u,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> variants: array<VariantInfo, 16>;
@group(0) @binding(2) var<uniform> mp: MarchParams;
@group(0) @binding(3) var atlas_albedo: texture_2d_array<f32>;
@group(0) @binding(4) var atlas_normal: texture_2d_array<f32>;
@group(0) @binding(5) var atlas_depth: texture_2d_array<f32>;
@group(0) @binding(6) var atlas_vis: texture_2d_array<f32>;
@group(0) @binding(7) var atlas_sampler: sampler;
//#if SKIP
// Per (variant, level, frame): where the frame has anything (tm_march.rs frame_bounds), two
// texels: (u min, v min, u max, v max) and (height min, height max, -, -). Row = variant's first
// row + level, column = 2 x (frame j x 12 + frame i).
@group(0) @binding(8) var bounds: texture_2d<f32>;
//#endif
//#if SLABS
// The frame's depth as it was before this group of draws: what is already nearer.
@group(0) @binding(9) var depth_before: texture_depth_2d;
//#endif
//#if COUNT
// Counters: 0 fragments, 1 in the box, 2 marched, 3 hits, 4 depth reads, 5 steps taken,
// 6 hidden behind earlier draws.
struct Counters { v: array<atomic<u32>, 16> }
@group(0) @binding(10) var<storage, read_write> counters: Counters;
fn count(k: u32, n: u32) { atomicAdd(&counters.v[k], n); }
//#else
fn count(k: u32, n: u32) {}
//#endif

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(flat) origin: vec3f,   // the camera, plant space
    @location(1) @interpolate(flat) x_axis: vec3f,   // plant -> world rotation
    @location(2) @interpolate(flat) y_axis: vec3f,
    @location(3) @interpolate(flat) z_axis: vec3f,
    @location(4) @interpolate(flat) ids: vec3u,      // variant, plant data, plant number
    @location(5) @interpolate(flat) misc: vec4f,     // scale, distance to the plant's centre, hand-over fade (1 = marched), -
}

// v turned by the rotation that takes +y to the unit vector n.
fn arc(n: vec3f, v: vec3f) -> vec3f {
    let a = vec3f(n.z, 0.0, -n.x);
    return v * n.y + cross(a, v) + a * (dot(a, v) / (1.0 + n.y));
}

struct Placed { rot: mat3x3f, scale: f32 }
fn place(packed: u32, tilt: vec2f) -> Placed {
    let yaw = f32(packed & 0xFFFFu) * (2.0 * PI / 65536.0);
    let scale = f32(packed >> 16u) * (4.0 / 65535.0);
    let c = cos(yaw);
    let s = sin(yaw);
    var x_axis = vec3f(c, 0.0, -s);
    var y_axis = vec3f(0.0, 1.0, 0.0);
    var z_axis = vec3f(s, 0.0, c);
    if (tilt.x != 0.0 || tilt.y != 0.0) {
        let n = vec3f(tilt.x, sqrt(max(1.0 - dot(tilt, tilt), 0.0)), tilt.y);
        x_axis = arc(n, x_axis);
        y_axis = n;
        z_axis = arc(n, z_axis);
    }
    return Placed(mat3x3f(x_axis, y_axis, z_axis), scale);
}

// A plant's crown in pixels: its crown width over the pixel's size at its centre.
fn crown_px(info: VariantInfo, scale: f32, dist: f32) -> f32 {
    return info.bmin.w * scale / max(dist * frame.cam_up.w, 1e-6);
}
// Share of a plant's pixels that the march draws (the rest are the far representation's).
fn march_share(px: f32) -> f32 {
    let p = mp.jitter.z;
    if (p <= 0.0) { return 1.0; }
    let band = max(mp.jitter.w, 1e-4) * p;
    return smoothstep(p - band, p + band, px);
}

// This frame's sub-pixel offset as a shift of the geometry in clip space, so that the fragment
// at a pixel's centre is the one the offset ray belongs to.
fn jittered(clip: vec4f) -> vec4f {
    return vec4f(clip.xy + vec2f(-mp.jitter.x, mp.jitter.y) * 2.0 * frame.size.zw * clip.w, clip.zw);
}

// Corner k (0..36) of a box drawn as 12 triangles, each face counter-clockwise from outside.
fn box_corner(vi: u32) -> vec3f {
    let face = vi / 6u;
    let k = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u)[vi % 6u];
    let axis = face / 2u;
    let positive = (face & 1u) == 1u;
    var uv = array<vec2f, 4>(vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0), vec2f(0.0, 1.0))[k];
    if (!positive) { uv = uv.yx; }
    var c = vec3f(select(0.0, 1.0, positive));
    c[(axis + 1u) % 3u] = uv.x;
    c[(axis + 2u) % 3u] = uv.y;
    return c;
}

struct PlantIn {
    @builtin(vertex_index) vi: u32,
    @builtin(instance_index) ii: u32,
    @location(0) pos: vec3f,
    @location(1) packed: u32,
    @location(2) data: u32,
    @location(3) tilt: vec2f,
}

// What both proxies share: the plant's frame for the fragment shader, and whether it is drawn
// at all (clip.w = 0: not this band's plant, or beyond its draw distance).
fn plant_out(p: PlantIn) -> VsOut {
    let vid = p.data & 0xFFu;
    let info = variants[vid];
    let pl = place(p.packed, p.tilt);
    let cam = frame.cam_pos.xyz;
    let center_w = p.pos + pl.rot * (info.center_radius.xyz * pl.scale);
    let dist = distance(cam, center_w);
    var o: VsOut;
    o.origin = ((cam - p.pos) * pl.rot) / pl.scale;
    o.x_axis = pl.rot[0];
    o.y_axis = pl.rot[1];
    o.z_axis = pl.rot[2];
    o.ids = vec3u(vid, p.data, p.ii);
    let share = march_share(crown_px(info, pl.scale, dist));
    o.misc = vec4f(pl.scale, dist, share, 0.0);
    let cull = info.frame.z;
    o.clip = vec4f(0.0, 0.0, 0.0, select(1.0, 0.0, share <= 0.0 || (cull > 0.0 && dist >= cull)));
    return o;
}

// The box itself, 36 vertices (its back faces: they are there whether the camera is in or out
// of it).
@vertex
fn vs_box(p: PlantIn) -> VsOut {
    var o = plant_out(p);
    if (o.clip.w == 0.0) {
        o.clip = vec4f(2.0, 2.0, 2.0, 1.0);
        return o;
    }
    let info = variants[o.ids.x];
    let q = mix(info.bmin.xyz, info.bmax.xyz, box_corner(p.vi));
    let rot = mat3x3f(o.x_axis, o.y_axis, o.z_axis);
    o.clip = jittered(frame.view_proj * vec4f(p.pos + rot * (q * o.misc.x) - frame.cam_pos.xyz, 1.0));
    return o;
}

// A rectangle, 4 vertices: facing the camera through the box's centre, as wide and as high as
// the box seen from there (the sum of its half sides along each of the rectangle's axes), grown
// for the box's nearer half (perspective) and by a pixel for the offset rays. The whole screen
// if the camera is in or close to the box. Cheaper per plant than the box, more fragments.
@vertex
fn vs(p: PlantIn) -> VsOut {
    var o = plant_out(p);
    if (o.clip.w == 0.0) {
        o.clip = vec4f(2.0, 2.0, 2.0, 1.0);
        return o;
    }
    let info = variants[o.ids.x];
    let scale = o.misc.x;
    let corner = vec2f(f32(p.vi & 1u), f32(p.vi >> 1u)) * 2.0 - 1.0;
    let half = 0.5 * (info.bmax.xyz - info.bmin.xyz);
    let mid = 0.5 * (info.bmax.xyz + info.bmin.xyz);
    let to_cam = o.origin - mid;           // plant space
    let dist = length(to_cam);
    let v = to_cam / dist;
    let depth = dot(abs(v), half);
    if (dist - depth < 0.3 * dist) {
        o.clip = vec4f(corner, 0.5, 1.0);
        return o;
    }
    let b = frame_basis(v);
    let grow = dist / (dist - depth);
    let ext = vec2f(dot(abs(b.r), half), dot(abs(b.u), half)) * grow + vec2f(1.5 * frame.cam_up.w * dist);
    let q = mid + b.r * (corner.x * ext.x) + b.u * (corner.y * ext.y);
    let rot = mat3x3f(o.x_axis, o.y_axis, o.z_axis);
    o.clip = jittered(frame.view_proj * vec4f(p.pos + rot * (q * scale) - frame.cam_pos.xyz, 1.0));
    return o;
}

// ------------------------------------------------------------------------ the march (impostor.rint)

struct Ctx {
    layer: i32,
    n: f32,          // frames per side
    res: vec2f,      // texels per frame at level 0
    uv_scale: vec2f, // the variant's atlas within its layer
    lod: f32,
    march_lod: f32,
    thr: f32,
}

fn atlas_uv(m: Ctx, cell: vec2f, uv: vec2f) -> vec2f {
    let pad = exp2(m.lod) * 0.5 / m.res;
    return (cell + clamp(uv, pad, 1.0 - pad)) / m.n * m.uv_scale;
}
fn in_frame(uv: vec2f) -> bool { return all(uv >= vec2f(0.0)) && all(uv <= vec2f(1.0)); }

const SHELL: f32 = 0.12;

// Is the point (frame space: uv, height) in the shell behind the frame's baked surface?
fn solid(m: Ctx, cell: vec2f, s: vec3f) -> bool {
    if (!in_frame(s.xy)) { return false; }
    count(4u, 1u);
    let dz = textureSampleLevel(atlas_depth, atlas_sampler, atlas_uv(m, cell, s.xy), m.layer, m.march_lod).rg;
    let h = dz.x * 2.0 - 1.0;
    return dz.y > 0.02 && s.z <= h && s.z >= h - SHELL;
}
fn coverage_at(m: Ctx, cell: vec2f, uv: vec2f) -> f32 {
    if (!in_frame(uv)) { return 0.0; }
    count(4u, 1u);
    return textureSampleLevel(atlas_depth, atlas_sampler, atlas_uv(m, cell, uv), m.layer, m.march_lod).g;
}

struct Hit { hit: bool, t: f32, uv: vec2f }

// Where frame `cell` has anything at the march's level: a box in frame space (the shell behind
// the deepest surface included).
struct FrameBox { lo: vec3f, hi: vec3f }
//#if SKIP
fn frame_box(first_row: f32, m: Ctx, cell: vec2f) -> FrameBox {
    let at = vec2i(2 * i32(cell.y * m.n + cell.x), i32(first_row + m.march_lod));
    let a = textureLoad(bounds, at, 0);
    let b = textureLoad(bounds, at + vec2i(1, 0), 0);
    return FrameBox(vec3f(a.xy, b.x - SHELL), vec3f(a.zw, b.y));
}
//#endif

// The primary ray's march of one frame (marchFrame with frontOnly, not layered): the ray
// o + d t, t in [t0, t1], against the height field of frame `cell`. Only a crossing from free
// space into the shell counts; at the crossing, refined by six halvings, the texel's coverage
// decides by chance (m.thr) whether the ray is stopped or goes on through the foliage.
fn march_frame(info: VariantInfo, m: Ctx, cell: vec2f, o: vec3f, d: vec3f, t0: f32, t1: f32) -> Hit {
    let f = frame_dir(cell, m.n);
    let b = frame_basis(f);
    let s = 0.5 / info.frame.xy;
    let radius = info.center_radius.w;
    let q0 = o - info.center_radius.xyz;
    // frame space is linear in t: S(t) = A + B t (uv in [0, 1], height in [-1, 1])
    let A = vec3f(dot(q0, b.r) * s.x + 0.5, dot(q0, b.u) * s.y + 0.5, dot(q0, f) / radius);
    let B = vec3f(dot(d, b.r) * s.x, dot(d, b.u) * s.y, dot(d, f) / radius);

    let depth_span = abs(B.z) * (t1 - t0);
    let steps = clamp(i32(ceil(depth_span / (0.8 * SHELL))), 6, 40);
    let dt = (t1 - t0) / f32(steps);

    // The samples are the desktop's, at t0 + dt i. With SKIP, those that cannot be solid because
    // they lie outside the box that holds everything the frame has are not read: the loop runs
    // only over the samples inside it, and its state on entering is what the full loop's would
    // be (nothing solid seen yet). The result is the same, sample for sample.
    var i_first = 0;
    var i_last = steps;
//#if SKIP
    {
        let fb = frame_box(info.res.w, m, cell);
        var near = t0;
        var far = t1;
        for (var k = 0; k < 3; k++) {
            if (abs(B[k]) < 1e-9) {
                // (the ray runs along this pair of sides: inside them all the way, or never)
                if (A[k] + B[k] * t0 < fb.lo[k] || A[k] + B[k] * t0 > fb.hi[k]) { return Hit(false, 0.0, vec2f(0.0)); }
            } else {
                let ta = (fb.lo[k] - A[k]) / B[k];
                let tb = (fb.hi[k] - A[k]) / B[k];
                near = max(near, min(ta, tb));
                far = min(far, max(ta, tb));
            }
        }
        if (!(near <= far)) { return Hit(false, 0.0, vec2f(0.0)); }
        // one sample of slack either side, for the rounding of the bounds against the samples
        i_first = max(i32(floor((near - t0) / dt)) - 1, 0);
        i_last = min(i32(ceil((far - t0) / dt)) + 1, steps);
    }
//#endif

    var t_prev = t0 + dt * f32(max(i_first - 1, 0));
    var inside = false;
    for (var i = i_first; i <= i_last; i++) {
        let t = t0 + dt * f32(i);
        count(5u, 1u);
        let sol = solid(m, cell, A + B * t);
        if (inside || i == 0) {
            inside = sol;
            t_prev = t;
            continue;
        }
        if (sol) {
            var lo = t_prev;
            var hi = t;
            for (var k = 0; k < 6; k++) {
                let mid = 0.5 * (lo + hi);
                if (solid(m, cell, A + B * mid)) { hi = mid; } else { lo = mid; }
            }
            // one draw at the crossing: stopped with probability = coverage
            let sc = A + B * hi;
            if (coverage_at(m, cell, sc.xy) > m.thr) { return Hit(true, hi, sc.xy); }
            // through this layer of foliage: behind the surface now, only a later re-entry can hit
            inside = true;
        }
        t_prev = t;
    }
    return Hit(false, 0.0, vec2f(0.0));
}

// One of the three frames around direction v (from the plant towards the viewer), with
// probability = its barycentric weight to the fourth power (pickFrame).
fn pick_frame(n: f32, v: vec3f, xi: f32) -> vec2f {
    let gp = hemi_oct_encode(v) * (n - 1.0);
    let base = min(floor(gp), vec2f(n - 2.0));
    let fr = gp - base;
    var c0 = base;
    var w = vec3f(1.0 - fr.x - fr.y, fr.x, fr.y);
    if (fr.x + fr.y >= 1.0) {
        c0 = base + vec2f(1.0, 1.0);
        w = vec3f(fr.x + fr.y - 1.0, 1.0 - fr.y, 1.0 - fr.x);
    }
    w = w * w;
    w = w * w;
    w = w / (w.x + w.y + w.z);
    if (!STOCHASTIC) {
        // (no chance: the heaviest frame)
        if (w.x >= w.y && w.x >= w.z) { return c0; }
        if (w.y >= w.z) { return base + vec2f(1.0, 0.0); }
        return base + vec2f(0.0, 1.0);
    }
    if (xi < w.x) { return c0; }
    if (xi < w.x + w.y) { return base + vec2f(1.0, 0.0); }
    return base + vec2f(0.0, 1.0);
}

// rt.glsl lodRand: one number per (pixel, frame, plant, channel).
fn lod_rand(px: vec2u, tree: u32, channel: u32) -> f32 {
    return rnd01(hash2(px) ^ pcg(mp.counts.x * 2654435761u + tree * 97u + channel));
}

struct FsOut {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
}

// The camera ray through this fragment's pixel (with the frame's sub-pixel offset), unit length.
fn pixel_ray(frag: vec2f) -> vec3f {
    let s = frag + mp.jitter.xy;
    let ndc = vec2f(s.x * frame.size.z * 2.0 - 1.0, 1.0 - s.y * frame.size.w * 2.0);
    let th = frame.cam_pos.w;
    return normalize(frame.cam_fwd.xyz + frame.cam_right.xyz * (ndc.x * th * frame.cam_right.w) + frame.cam_up.xyz * (ndc.y * th));
}
// The depth-buffer value of the point `t` along the unit ray `dir` (reverse Z, infinite far).
fn depth_of(dir: vec3f, t: f32) -> f32 {
    return frame.cam_fwd.w / max(t * dot(dir, frame.cam_fwd.xyz), 1e-6);
}

@fragment
fn fs(v: VsOut) -> FsOut {
    let info = variants[v.ids.x];
    let px = vec2u(v.clip.xy);
    let tree = v.ids.z;
    let scale = v.misc.x;
    let dist_tree = v.misc.y;
    let rot = mat3x3f(v.x_axis, v.y_axis, v.z_axis);
    count(0u, 1u);

    // the ray in plant space, not normalised, so t is the world's distance
    let dir = pixel_ray(v.clip.xy);
    let o = v.origin;
    let d = (dir * rot) / scale;
    let inv = 1.0 / d;
    let ta = (info.bmin.xyz - o) * inv;
    let tb = (info.bmax.xyz - o) * inv;
    let tmn = min(ta, tb);
    let tmx = max(ta, tb);
    let t0 = max(max(max(tmn.x, tmn.y), tmn.z), 0.0);
    let t1 = min(min(tmx.x, tmx.y), tmx.z);
    if (!(t0 < t1)) { discard; }
    count(1u, 1u);

    // already hidden by what was drawn before this group (the terrain, nearer groups): the hit
    // would be at or behind the box's entry, so it cannot be seen
//#if SLABS
    if (depth_of(dir, t0) < textureLoad(depth_before, vec2i(px), 0)) {
        count(6u, 1u);
        discard;
    }
//#endif

    // one representation per (pixel, frame, plant) in the hand-over band
    if (v.misc.z < 1.0 && lod_rand(px, tree, 7u) >= v.misc.z) { discard; }
    // small plants dissolve over the last fifth of their draw distance
    let xi = lod_rand(px, tree, 3u);
    let cull = info.frame.z;
    if (cull > 0.0 && xi >= 1.0 - smoothstep(cull * 0.8, cull, dist_tree)) { discard; }

    var m: Ctx;
    m.layer = i32(info.res.z);
    m.n = info.atlas.z;
    m.res = info.res.xy;
    m.uv_scale = info.atlas.xy;
    // the atlas level from the ray's footprint where it enters the box, 0.75 of a level finer
    let texel = 2.0 * info.frame.x * scale / m.res.x;
    let lod_exact = log2(max(t0 * frame.cam_up.w / texel, 1e-6));
    m.lod = clamp(lod_exact + LOD_BIAS, 0.0, info.atlas.w - 1.0);
    m.march_lod = floor(m.lod + 0.5);
    // coverage by chance: one threshold per (pixel, frame, plant)
    m.thr = mix(0.03, 0.97, rnd01(hash2(px) ^ pcg(mp.counts.x * 7919u + tree * 104729u)));
    if (!STOCHASTIC) { m.thr = 0.5; }

    let cell = pick_frame(m.n, -normalize(d), xi);
    count(2u, 1u);
    let h = march_frame(info, m, cell, o, d, t0, t1);
    if (!h.hit) { discard; }
    count(3u, 1u);

    let auv = atlas_uv(m, cell, h.uv);
    var tx: Texel;
    tx.albedo_ao = textureSampleLevel(atlas_albedo, atlas_sampler, auv, m.layer, m.lod);
    tx.normal = normalize(rot * oct_decode(textureSampleLevel(atlas_normal, atlas_sampler, auv, m.layer, m.lod).rg * 2.0 - 1.0));
    tx.vis = textureSampleLevel(atlas_vis, atlas_sampler, auv, m.layer, clamp(m.lod - 1.0, 0.0, max(info.atlas.w - 2.0, 0.0)));
    var look: PlantLook;
    look.seed = (v.ids.y >> 8u) & 0x1FFFu;
    look.dry = f32((v.ids.y >> 21u) & 15u) / 15.0;
    look.species_class = info.frame.w;
    look.trans = info.trans.rgb;

    var out: FsOut;
    out.color = vec4f(shade_plant(frame, tx, look, 1.0, dir, h.t), 1.0);
    if (frame.counters.w == 20u) {
        // (a view of this technique's own: the hit's distance, for comparing two marches)
        out.color = vec4f(fract(h.t / vec3f(1.0, 16.0, 256.0)), 1.0);
    }
    out.depth = depth_of(dir, h.t);
    return out;
}

// ------------------------------------------------------- the far representation (a stand-in)
// What takes over from the march below the hand-over size, so that hand-over experiments have a
// whole picture to compare: the plant as a flat picture of one frame, picked by chance as the
// march picks it, read where the ray meets the frame's plane through the plant's centre
// (FAR == 2: read again where the ray meets the height found there, one step of parallax). Four
// or five texture reads instead of the march's twenty to forty. Another session builds the real
// far field (points); this is only the simplest thing that can stand next to the march.

@vertex
fn vs_far(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32, @location(0) pos: vec3f, @location(1) packed: u32, @location(2) data: u32, @location(3) tilt: vec2f) -> VsOut {
    let vid = data & 0xFFu;
    let info = variants[vid];
    let pl = place(packed, tilt);
    let rot = pl.rot;
    let scale = pl.scale;
    let cam = frame.cam_pos.xyz;
    let center_w = pos + rot * (info.center_radius.xyz * scale);
    let to_cam = cam - center_w;
    let dist = length(to_cam);

    var o: VsOut;
    o.origin = ((cam - pos) * rot) / scale;
    o.x_axis = rot[0];
    o.y_axis = rot[1];
    o.z_axis = rot[2];
    o.ids = vec3u(vid, data, ii);
    let share = march_share(crown_px(info, scale, dist));
    o.misc = vec4f(scale, dist, share, 0.0);
    let cull = info.frame.z;
    let radius = info.center_radius.w * scale;
    if (share >= 1.0 || (cull > 0.0 && dist >= cull) || dist < radius * 1.5) {
        o.clip = vec4f(2.0, 2.0, 2.0, 1.0);
        return o;
    }
    // a frame-sized rectangle through the centre, facing the camera, grown for the nearer half
    // of the plant (perspective) and by a pixel for the offset rays
    let v_plant = (to_cam / dist) * rot;
    let b = frame_basis(v_plant);
    let grow = dist / (dist - radius) + frame.cam_up.w * dist / (info.frame.x * scale);
    let corner = (vec2f(f32(vi & 1u), f32(vi >> 1u)) * 2.0 - 1.0) * grow;
    let p = info.center_radius.xyz + b.r * (corner.x * info.frame.x) + b.u * (corner.y * info.frame.y);
    o.clip = jittered(frame.view_proj * vec4f(pos + rot * (p * scale) - cam, 1.0));
    return o;
}

@fragment
fn fs_far(v: VsOut) -> FsOut {
    let info = variants[v.ids.x];
    let px = vec2u(v.clip.xy);
    let tree = v.ids.z;
    let scale = v.misc.x;
    let rot = mat3x3f(v.x_axis, v.y_axis, v.z_axis);
    count(8u, 1u);
    // the march's pixels of this plant are not ours (the same number decides in both shaders)
    if (v.misc.z > 0.0 && lod_rand(px, tree, 7u) < v.misc.z) { discard; }
    let xi = lod_rand(px, tree, 3u);
    let cull = info.frame.z;
    if (cull > 0.0 && xi >= 1.0 - smoothstep(cull * 0.8, cull, v.misc.y)) { discard; }

    let dir = pixel_ray(v.clip.xy);
    let o = v.origin;
    let d = (dir * rot) / scale;
    var m: Ctx;
    m.layer = i32(info.res.z);
    m.n = info.atlas.z;
    m.res = info.res.xy;
    m.uv_scale = info.atlas.xy;
    let texel = 2.0 * info.frame.x * scale / m.res.x;
    m.lod = clamp(log2(max(v.misc.y * frame.cam_up.w / texel, 1e-6)) + LOD_BIAS, 0.0, info.atlas.w - 1.0);
    m.march_lod = floor(m.lod + 0.5);
    m.thr = mix(0.03, 0.97, rnd01(hash2(px) ^ pcg(mp.counts.x * 7919u + tree * 104729u)));
    if (!STOCHASTIC) { m.thr = 0.5; }

    let cell = pick_frame(m.n, -normalize(d), xi);
    let f = frame_dir(cell, m.n);
    let b = frame_basis(f);
    let s = 0.5 / info.frame.xy;
    let radius = info.center_radius.w;
    let q0 = o - info.center_radius.xyz;
    let A = vec3f(dot(q0, b.r) * s.x + 0.5, dot(q0, b.u) * s.y + 0.5, dot(q0, f) / radius);
    let B = vec3f(dot(d, b.r) * s.x, dot(d, b.u) * s.y, min(dot(d, f) / radius, -1e-6));
    var t = -A.z / B.z;
    var uv = A.xy + B.xy * t;
    if (FAR == 2u) {
        if (!in_frame(uv)) { discard; }
        let h0 = textureSampleLevel(atlas_depth, atlas_sampler, atlas_uv(m, cell, uv), m.layer, m.march_lod).r * 2.0 - 1.0;
        t = (h0 - A.z) / B.z;
        uv = A.xy + B.xy * t;
    }
    if (!in_frame(uv)) { discard; }
    let dz = textureSampleLevel(atlas_depth, atlas_sampler, atlas_uv(m, cell, uv), m.layer, m.march_lod).rg;
    if (dz.y <= max(m.thr, 0.02)) { discard; }
    count(9u, 1u);
    t = max((dz.x * 2.0 - 1.0 - A.z) / B.z, 0.0);

    let auv = atlas_uv(m, cell, uv);
    var tx: Texel;
    tx.albedo_ao = textureSampleLevel(atlas_albedo, atlas_sampler, auv, m.layer, m.lod);
    tx.normal = normalize(rot * oct_decode(textureSampleLevel(atlas_normal, atlas_sampler, auv, m.layer, m.lod).rg * 2.0 - 1.0));
    tx.vis = textureSampleLevel(atlas_vis, atlas_sampler, auv, m.layer, clamp(m.lod - 1.0, 0.0, max(info.atlas.w - 2.0, 0.0)));
    var look: PlantLook;
    look.seed = (v.ids.y >> 8u) & 0x1FFFu;
    look.dry = f32((v.ids.y >> 21u) & 15u) / 15.0;
    look.species_class = info.frame.w;
    look.trans = info.trans.rgb;
    var out: FsOut;
    out.color = vec4f(shade_plant(frame, tx, look, 1.0, dir, t), 1.0);
    out.depth = depth_of(dir, t);
    return out;
}
