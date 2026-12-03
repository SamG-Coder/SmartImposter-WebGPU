// Technique "splats": what every pass of it shares (ts_splats.rs puts this in front of each
// pass's own section). Group 0 is the same bind group for every pass.

struct VariantInfo {
    center_radius: vec4f, // frames' centre (plant space), w radius
    frame: vec4f,         // xy frame half size (m), z draw distance (0 none), w species class
    atlas: vec4f,         // xy uv scale in its layer, z frames per side, w levels
    res: vec4f,           // xy texels per frame at level 0, z layer
    trans: vec4f,         // rgb impostor transmission
    bmin: vec4f,          // the plant's box
    bmax: vec4f,
}

struct Params {
    // x mode, y instances, z surfels in the file, w the splat species' variant
    a: vec4u,
    // x points per crown pixel (k), y area factor, z size rule (0 area kept, 1 coverage kept, 2 none), w oriented
    b: vec4f,
    // x shading (0 baked AO + visibility, 1 normal only), y fixed count (0: by k), z least points, w mask output
    c: vec4u,
    // x gaussian peak opacity, y largest footprint radius (px), z the species' mesh area (m^2), w item capacity
    d: vec4f,
    // box of the surfel positions; lo.w where the order in use starts in `surfels`
    lo: vec4f,
    hi: vec4f,
    // x added to the frame number in every random number (another sequence of the same estimator)
    e: vec4u,
    planes: array<vec4f, 5>,
    // per frame of the atlas, two numbers: the share of the frame's area that is covered, and the
    // effective area the points fall in, over the frame's area (the union rule)
    cover: array<vec4f, 72>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> P: Params;
@group(0) @binding(2) var<uniform> variants: array<VariantInfo, 64>;
@group(0) @binding(3) var<storage, read> surfels: array<vec4u>;
@group(0) @binding(4) var<storage, read> inst: array<u32>;      // 6 words per splat plant
@group(0) @binding(5) var atlas_albedo: texture_2d_array<f32>;
@group(0) @binding(6) var atlas_normal: texture_2d_array<f32>;
@group(0) @binding(7) var atlas_depth: texture_2d_array<f32>;
@group(0) @binding(8) var atlas_vis: texture_2d_array<f32>;
@group(0) @binding(9) var atlas_sampler: sampler;
@group(0) @binding(10) var<storage, read> imp_inst: array<u32>; // 8 words per impostor plant

const MODE_CS: u32 = 0u;     // compute rasteriser, discs
const MODE_QUAD: u32 = 1u;   // hardware quads, discs
const MODE_PT: u32 = 2u;     // hardware points, one pixel, written by chance
const MODE_STO: u32 = 3u;    // gaussians, stochastic transparency
const MODE_HASH: u32 = 4u;   // gaussians, hashed alpha
const MODE_WB: u32 = 5u;     // gaussians, weighted blended order-independent transparency
const MODE_SORT: u32 = 6u;   // gaussians, sorted back to front and blended (reference)
const MODE_IMP: u32 = 7u;    // no splats: the species as impostors too

struct Plant {
    pos: vec3f,
    rot: mat3x3f,
    scale: f32,
    data: u32,
    vid: u32,
}

fn rot_y(yaw: f32) -> mat3x3f {
    let c = cos(yaw);
    let s = sin(yaw);
    return mat3x3f(vec3f(c, 0.0, -s), vec3f(0.0, 1.0, 0.0), vec3f(s, 0.0, c));
}

// v turned by the rotation that takes +y to the unit vector n (t0_baseline.wgsl).
fn arc(n: vec3f, v: vec3f) -> vec3f {
    let a = vec3f(n.z, 0.0, -n.x);
    return v * n.y + cross(a, v) + a * (dot(a, v) / (1.0 + n.y));
}

fn splat_plant(i: u32) -> Plant {
    let o = i * 6u;
    var p: Plant;
    p.pos = vec3f(bitcast<f32>(inst[o]), bitcast<f32>(inst[o + 1u]), bitcast<f32>(inst[o + 2u]));
    p.scale = bitcast<f32>(inst[o + 3u]);
    p.rot = rot_y(bitcast<f32>(inst[o + 4u]));
    p.data = inst[o + 5u];
    p.vid = p.data & 0xFFu;
    return p;
}

fn imp_plant(i: u32) -> Plant {
    let o = i * 8u;
    var p: Plant;
    p.pos = vec3f(bitcast<f32>(imp_inst[o]), bitcast<f32>(imp_inst[o + 1u]), bitcast<f32>(imp_inst[o + 2u]));
    p.scale = bitcast<f32>(imp_inst[o + 3u]);
    var r = rot_y(bitcast<f32>(imp_inst[o + 4u]));
    let t = vec2f(bitcast<f32>(imp_inst[o + 5u]), bitcast<f32>(imp_inst[o + 6u]));
    if (t.x != 0.0 || t.y != 0.0) {
        let n = vec3f(t.x, sqrt(max(1.0 - dot(t, t), 0.0)), t.y);
        r = mat3x3f(arc(n, r[0]), n, arc(n, r[2]));
    }
    p.rot = r;
    p.data = imp_inst[o + 7u];
    p.vid = p.data & 0xFFu;
    return p;
}

fn plant_look(p: Plant) -> PlantLook {
    var look: PlantLook;
    look.seed = (p.data >> 8u) & 0x1FFFu;
    look.dry = f32((p.data >> 21u) & 15u) / 15.0;
    look.species_class = variants[p.vid].frame.w;
    look.trans = variants[p.vid].trans.rgb;
    return look;
}

// The tree's height on screen in pixels, from the camera's distance to the frames' centre.
fn plant_px(p: Plant) -> vec3f {
    let info = variants[p.vid];
    let c = p.pos + p.rot * (info.center_radius.xyz * p.scale);
    let dist = max(length(c - frame.cam_pos.xyz), 0.01);
    let k = p.scale / (dist * frame.cam_up.w);
    return vec3f(2.0 * info.frame.x * k, 2.0 * info.frame.y * k, dist);
}

// The mask view's colour (`mask:1`): which pixels the species drew and how tall its tree is.
fn mask_colour(h_px: f32) -> vec3f {
    let band = clamp(i32(floor(log2(max(h_px, 0.25)))) + 2, 0, 15);
    return vec3f(1.0, f32(band) / 16.0, 0.0);
}

// ---------------------------------------------------------------- one surfel

struct Surfel {
    p: vec3f,       // plant space
    n: vec3f,       // plant space, unit
    albedo_ao: vec4f,
    vis: vec4f,
}

fn surfel(i: u32) -> Surfel {
    let r = surfels[i + u32(P.lo.w)];
    var s: Surfel;
    let q = vec3f(f32(r.x & 0xFFFFu), f32(r.x >> 16u), f32(r.y & 0xFFFFu)) / 65535.0;
    s.p = P.lo.xyz + q * (P.hi.xyz - P.lo.xyz);
    let e = vec2f(f32(i32((r.y >> 16u) << 24u) >> 24u), f32(i32((r.y >> 24u) << 24u) >> 24u)) / 127.0;
    s.n = oct_decode(e);
    s.albedo_ao = unpack4x8unorm(r.z);
    s.vis = unpack4x8unorm(r.w);
    return s;
}

// For the frame nearest to the plant-space view direction `v` (towards the viewer): the share of
// its area the atlas covers, and the effective area of the union rule over the frame's area.
fn frame_cover(vid: u32, v: vec3f) -> vec2f {
    let n = variants[vid].atlas.z;
    let g = clamp(floor(hemi_oct_encode(v) * (n - 1.0) + 0.5), vec2f(0.0), vec2f(n - 1.0));
    let k = u32(g.y * n + g.x);
    let c = P.cover[k / 2u];
    return select(c.xy, c.zw, (k & 1u) == 1u);
}

// Everything a pass needs to draw point `idx` of a plant drawn with `count` points.
struct Placed {
    world: vec3f,      // camera-relative
    n: vec3f,          // world, unit
    clip: vec4f,
    area_px: f32,      // the screen area the point stands for (pixels)
    depth: f32,        // reverse-Z depth of its centre
    tex: Texel,
    view_d: vec3f,     // unit view ray to it
    dist: f32,
}

fn place(p: Plant, idx: u32, count: u32) -> Placed {
    let s = surfel(idx);
    let info = variants[p.vid];
    var o: Placed;
    o.world = p.pos - frame.cam_pos.xyz + p.rot * (s.p * p.scale);
    o.n = normalize(p.rot * s.n);
    o.dist = max(length(o.world), 1e-4);
    o.view_d = o.world / o.dist;
    o.clip = frame.view_proj * vec4f(o.world, 1.0);
    o.depth = o.clip.z / max(o.clip.w, 1e-9);
    let zv = max(dot(o.world, frame.cam_fwd.xyz), 1e-4);
    let px_m = 1.0 / (zv * frame.cam_up.w); // pixels per metre at the point
    let rule = u32(P.b.z);
    let nf = f32(max(count, 1u));
    var orient = 0.5;
    if (P.b.w > 0.5) { orient = abs(dot(o.n, o.view_d)); }
    var s_m2: f32;
    if (rule == 4u) {
        // the geometric mean of the area-kept and the coverage-kept sizes
        let frame_area = 4.0 * info.frame.x * info.frame.y * p.scale * p.scale;
        let phi = clamp(frame_cover(p.vid, -(o.view_d * p.rot)).x, 0.0, 0.999);
        s_m2 = sqrt(P.d.z / nf * orient * frame_area * (1.0 - pow(1.0 - phi, 1.0 / nf)));
    } else if (rule == 1u || rule == 3u) {
        // coverage kept: n discs dropped at random in an area F cover F (1 - (1 - a/F)^n); choose
        // a so that this is the area the atlas covers for this view, C = phi x the frame's area.
        // rule 1: F = the frame's area. rule 3 (union): F such that n -> infinity gives the full
        // set's own projected area (-F ln(1 - C/F) = A / 2), so the rule is exact at n = 1
        // (one disc of area C) and at the full set.
        let frame_area = 4.0 * info.frame.x * info.frame.y * p.scale * p.scale;
        let v_plant = -(o.view_d * p.rot);
        let fc = frame_cover(p.vid, v_plant);
        var F = frame_area;
        if (rule == 3u) { F = frame_area * fc.y; }
        let phi = clamp(fc.x * frame_area / F, 0.0, 0.999);
        s_m2 = F * (1.0 - pow(1.0 - phi, 1.0 / nf));
    } else if (rule == 0u) {
        // area kept: each of n points stands for 1/n of the mesh's area
        s_m2 = P.d.z / nf * orient;
    } else {
        // no compensation: the full set's own size
        s_m2 = P.d.z / f32(P.a.z) * orient;
    }
    o.area_px = P.b.y * s_m2 * px_m * px_m;
    var t: Texel;
    t.albedo_ao = s.albedo_ao;
    t.normal = o.n;
    t.vis = s.vis;
    if (P.c.x == 1u) {
        t.albedo_ao.a = 1.0;
        t.vis = vec4f(1.0, 1.0, 0.5, 1.0);
    }
    o.tex = t;
    return o;
}

fn shade_point(p: Plant, o: Placed) -> vec3f {
    if (P.c.w != 0u) { return mask_colour(plant_px(p).y); }
    return shade_plant(frame, o.tex, plant_look(p), 1.0, o.view_d, o.dist);
}

// screen position (pixels, y down) of a clip-space point
fn to_screen(clip: vec4f) -> vec2f {
    let ndc = clip.xy / clip.w;
    return vec2f((ndc.x * 0.5 + 0.5) * frame.size.x, (0.5 - ndc.y * 0.5) * frame.size.y);
}
