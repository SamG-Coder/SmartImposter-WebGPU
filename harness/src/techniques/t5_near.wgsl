// Technique `near`: real meshes close to the camera, octahedral impostors beyond, and the
// desktop's stochastic dissolve between the two (t5_near.rs has the whole story).
//
// Two draws share this file:
//   vs_mesh / fs_mesh   a plant's parts, instanced, at the level of detail the CPU picked;
//                       tri.rchit's materials and main.rgen's lighting of a triangle hit.
//   vs_imp / fs_imp     every plant as a camera-facing impostor quad: the baseline's shader
//                       (t0_baseline.wgsl) with the dissolve and the leaf modes added.
// One random number per (pixel, frame, plant) decides which of the two a pixel shows inside the
// band (rt.glsl lodRand, channel 1): the mesh keeps the pixel where it is under the fade, the
// impostor where it is not, so exactly one copy of the plant is seen.

struct VariantInfo {
    center_radius: vec4f, // the frames' centre in plant space, w the plant's radius
    frame: vec4f,         // xy half the width and height of a frame (m), z draw distance (0: none), w species class
    atlas: vec4f,         // xy uv scale of this variant's atlas in its layer, z frames per side, w levels
    res: vec4f,           // xy texels per frame at level 0, z layer, w the mesh <-> impostor distance scale
    trans: vec4f,         // rgb an impostor texel's mean leaf transmission per unit of albedo, w 1 if alpha-tested cards
    leaf_tint: vec4f,     // rgb the species' leaf tint (Unreal's, 0.5 = neutral), w foliage brightness scale
    bark_tint: vec4f,     // rgb the bark tint
    trans_tint: vec4f,    // rgb 2 x 8 x the translucency tint, w 0.33 / the translucency map's mean
}

struct Near {
    lod: vec4f,   // x the mesh <-> impostor distance (m), y the band's width (m), z impostor level bias, w alpha cutoff
    mode: vec4u,  // x leaf mode, y dissolve mode, z flags, w the frame's random seed
}
// leaf modes: how an opacity under 1 (a card's cover, a grass card's texture alpha, an impostor
// texel's coverage) becomes pixels
const LEAF_TEST: u32 = 0u;   // opaque over the cutoff, nothing under it
const LEAF_A2C: u32 = 1u;    // alpha to coverage (the mesh pass is multisampled)
const LEAF_HASHED: u32 = 2u; // hashed alpha testing (Wyman and McGuire 2017): noise fixed to the surface
const LEAF_BLUE: u32 = 3u;   // a screen-space blue-noise threshold, shifted every frame
const LEAF_WHITE: u32 = 4u;  // a white-noise threshold per pixel and frame (the desktop's)
// dissolve modes
const DISSOLVE_HARD: u32 = 0u;   // no band: mesh inside the distance, impostor outside (it pops)
const DISSOLVE_FRAME: u32 = 1u;  // the desktop's: per pixel and frame
const DISSOLVE_STILL: u32 = 2u;  // per pixel only (a fixed screen door)
// flags
const FLAG_BAKED_AO: u32 = 1u;   // meshes take their occlusion from the impostor bake
const FLAG_FALLING_CUTOFF: u32 = 2u; // the desktop's alpha cutoff, lower on coarser texture levels
const FLAG_HASH_TIME: u32 = 4u;  // hashed alpha: shift the threshold every frame

struct PartRec { m0: vec4f, m1: vec4f, m2: vec4f }
struct TreeRec {
    pos: vec3f,
    scale: f32,
    yaw: f32,
    up_x: f32,
    up_z: f32,
    fade: f32,      // 1 = the mesh alone, 0 = the impostor alone
    data: u32,      // the pack's plant data
    plant: u32,     // its number in the scene (the impostor draw's instance index)
    first_part: u32,
    pad: u32,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> variants: array<VariantInfo, 64>;
@group(0) @binding(2) var atlas_albedo: texture_2d_array<f32>;
@group(0) @binding(3) var atlas_normal: texture_2d_array<f32>;
@group(0) @binding(4) var atlas_depth: texture_2d_array<f32>;
@group(0) @binding(5) var atlas_vis: texture_2d_array<f32>;
@group(0) @binding(6) var atlas_sampler: sampler;
@group(0) @binding(7) var<uniform> near: Near;
@group(0) @binding(8) var<storage, read> parts: array<PartRec>;
@group(0) @binding(9) var<storage, read> trees: array<TreeRec>;
@group(0) @binding(10) var blue_noise: texture_2d<f32>;

@group(1) @binding(0) var foliage_ca: texture_2d<f32>;
@group(1) @binding(1) var foliage_nt: texture_2d<f32>;
@group(1) @binding(2) var bark_c: texture_2d<f32>;
@group(1) @binding(3) var bark_nah: texture_2d<f32>;
@group(1) @binding(4) var mat_sampler: sampler;

// ---------------------------------------------------------------- shared
// v turned by the rotation that takes +y to the unit vector n.
fn arc(n: vec3f, v: vec3f) -> vec3f {
    let a = vec3f(n.z, 0.0, -n.x);
    return v * n.y + cross(a, v) + a * (dot(a, v) / (1.0 + n.y));
}

fn plant_rot(yaw: f32, tilt: vec2f) -> mat3x3f {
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
    return mat3x3f(x_axis, y_axis, z_axis);
}

// rt.glsl bandFade: 1 below the band, 0 above it.
fn band_fade(centre: f32, width: f32, d: f32) -> f32 {
    let x = clamp((centre + 0.5 * width - d) / max(width, 1e-3), 0.0, 1.0);
    return x * x * (3.0 - 2.0 * x);
}

// rt.glsl lodRand: one number per (pixel, frame, plant, channel).
fn lod_rand(px: vec2u, plant: u32, channel: u32) -> f32 {
    var seed = near.mode.w;
    if (near.mode.y == DISSOLVE_STILL) { seed = 0u; }
    return rnd01(hash2(px) ^ pcg(seed * 2654435761u + plant * 97u + channel));
}

// Does the mesh copy of a plant show at this pixel? (the impostor copy shows where it does not)
fn mesh_wins(px: vec2u, plant: u32, fade: f32) -> bool {
    if (near.mode.y == DISSOLVE_HARD) { return fade >= 0.5; }
    return lod_rand(px, plant, 1u) < fade;
}

// Hashed alpha testing (Wyman and McGuire, I3D 2017, listing 1): a threshold fixed to the
// surface at about a pixel's scale, blended between two octaves so it does not swim.
fn hash2d(v: vec2f) -> f32 { return fract(1.0e4 * sin(17.0 * v.x + 0.1 * v.y) * (0.1 + abs(sin(13.0 * v.y + v.x)))); }
fn hash3d(v: vec3f) -> f32 { return hash2d(vec2f(hash2d(v.xy), v.z)); }
fn hashed_threshold(p: vec3f, dx: vec3f, dy: vec3f) -> f32 {
    let max_deriv = max(length(dx), length(dy));
    let pix_scale = 1.0 / max(max_deriv, 1e-8);
    let lg = log2(pix_scale);
    let s = vec2f(exp2(floor(lg)), exp2(ceil(lg)));
    let a2 = vec2f(hash3d(floor(s.x * p)), hash3d(floor(s.y * p)));
    let lerp_f = fract(lg);
    let x = (1.0 - lerp_f) * a2.x + lerp_f * a2.y;
    let a = min(lerp_f, 1.0 - lerp_f);
    let cases = vec3f(x * x / (2.0 * a * (1.0 - a)), (x - 0.5 * a) / (1.0 - a), 1.0 - ((1.0 - x) * (1.0 - x) / (2.0 * a * (1.0 - a))));
    var t = cases.z;
    if (x < 1.0 - a) { t = select(cases.y, cases.x, x < a); }
    return clamp(t, 1.0e-6, 1.0);
}

// The threshold an opacity is tested against at this pixel, by the leaf mode. `channel` keeps
// the numbers of different tests apart; `p`, `dx`, `dy` are a surface position and its screen
// derivatives (the hashed mode).
fn leaf_threshold(px: vec2u, channel: u32, p: vec3f, dx: vec3f, dy: vec3f) -> f32 {
    let mode = near.mode.x;
    let time = f32(near.mode.w % 4096u) * 0.61803398875;
    if (mode == LEAF_HASHED) {
        let t = hashed_threshold(p, dx, dy);
        if ((near.mode.z & FLAG_HASH_TIME) != 0u) { return clamp(fract(t + time), 1.0e-6, 1.0); }
        return t;
    }
    if (mode == LEAF_BLUE) {
        // (each test its own shift of the tile, so two tests at a pixel are not the same number)
        let at = (px + vec2u(channel * 23u, channel * 41u)) & vec2u(63u);
        let b = textureLoad(blue_noise, at, 0).r;
        return clamp(fract(b + time) * (255.0 / 256.0) + 0.5 / 256.0, 1.0e-6, 1.0);
    }
    if (mode == LEAF_WHITE) {
        return max(rnd01(hash2(px) ^ pcg(near.mode.w * 747796405u + channel * 7919u + 13u)), 1.0e-6);
    }
    return near.lod.w;
}

// ---------------------------------------------------------------- meshes
struct MeshIn {
    @location(0) pos: vec3f,
    @location(1) packed: vec4u,  // normal (octahedral x, y), flags (bit 7 leaf, bits 0..5 the leaf's number), cover
    @location(2) uv: vec2f,
    @location(3) inst: vec2u,    // the plant's slot in `trees`, the part in `parts`
    @builtin(instance_index) index: u32,
}

struct MeshOut {
    @builtin(position) clip: vec4f,
    @location(0) rel: vec3f,                          // world position - camera
    @location(1) normal: vec3f,                       // world
    @location(2) uv: vec2f,
    @location(3) p_plant: vec3f,                      // plant space (metres at scale 1)
    @location(4) cover: f32,
    @location(5) @interpolate(flat) ids: vec4u,       // vertex flags, plant data, plant number, part within the plant
    @location(6) @interpolate(flat) fade: f32,
    @location(7) @interpolate(flat) view_plant: vec3f, // unit vector from the plant's centre to the camera, plant space
    @location(8) @interpolate(flat) scale_dist: vec2f, // the plant's scale, the camera's distance to its centre
    @location(9) @interpolate(flat) index: u32,        // the part instance's number in this frame's list
}

@vertex
fn vs_mesh(v: MeshIn) -> MeshOut {
    let tree = trees[v.inst.x];
    let part = parts[v.inst.y];
    let vid = tree.data & 0xFFu;
    let info = variants[vid];
    let p4 = vec4f(v.pos, 1.0);
    let p_plant = vec3f(dot(part.m0, p4), dot(part.m1, p4), dot(part.m2, p4));
    let n_obj = oct_decode((vec2f(v.packed.xy) - 128.0) / 127.0);
    let n_plant = vec3f(dot(part.m0.xyz, n_obj), dot(part.m1.xyz, n_obj), dot(part.m2.xyz, n_obj));
    let rot = plant_rot(tree.yaw, vec2f(tree.up_x, tree.up_z));
    let world = tree.pos + rot * (p_plant * tree.scale);
    let centre_w = tree.pos + rot * (info.center_radius.xyz * tree.scale);
    let to_cam = frame.cam_pos.xyz - centre_w;
    let dist = length(to_cam);
    var o: MeshOut;
    o.clip = frame.view_proj * vec4f(world - frame.cam_pos.xyz, 1.0);
    o.rel = world - frame.cam_pos.xyz;
    o.normal = rot * normalize(n_plant);
    o.uv = v.uv;
    o.p_plant = p_plant;
    o.cover = f32(v.packed.w) / 255.0;
    o.ids = vec4u(v.packed.z, tree.data, tree.plant, v.inst.y - tree.first_part);
    o.fade = tree.fade;
    o.view_plant = (to_cam / dist) * rot;
    o.scale_dist = vec2f(tree.scale, dist);
    o.index = v.index;
    return o;
}

// Unreal material tints are around 0.5 = neutral; applied at reduced strength (tri.rchit ueTint).
fn ue_tint(t: vec3f) -> vec3f { return mix(vec3f(1.0), clamp(t * 2.0, vec3f(0.0), vec3f(2.0)), 0.6); }

struct MeshFrag {
    @location(0) color: vec4f,
}

// The occlusion the impostor bake holds for the point `p` of the plant, read from the atlas
// frame nearest the view direction. The desktop traces this for a mesh; a rasteriser has no rays,
// and the bake is the same plant's own traced occlusion, so mesh and impostor agree at the handover.
fn baked_occlusion(info: VariantInfo, p: vec3f, view_plant: vec3f, scale: f32, dist: f32) -> f32 {
    let nf = info.atlas.z;
    let cell = clamp(round(hemi_oct_encode(view_plant) * (nf - 1.0)), vec2f(0.0), vec2f(nf - 1.0));
    let f = frame_dir(cell, nf);
    let b = frame_basis(f);
    let q = p - info.center_radius.xyz;
    let s = 0.5 / info.frame.xy;
    let uv = vec2f(dot(q, b.r) * s.x + 0.5, dot(q, b.u) * s.y + 0.5);
    let texel = 2.0 * info.frame.x * scale / info.res.x;
    // (a level and a half coarser than the pixel: occlusion is smooth, and the mesh's own leaves
    // do not stand exactly where the bake's texels are)
    let lod = clamp(log2(max(dist * frame.cam_up.w / texel, 1e-6)) + 1.5, 0.0, info.atlas.w - 1.0);
    let pad = exp2(lod) * 0.5 / info.res.xy;
    let at = (cell + clamp(uv, pad, 1.0 - pad)) / nf * info.atlas.xy;
    let layer = i32(info.res.z);
    let cov = textureSampleLevel(atlas_depth, atlas_sampler, at, layer, lod).g;
    let a = textureSampleLevel(atlas_albedo, atlas_sampler, at, layer, lod).a;
    let vis = textureSampleLevel(atlas_vis, atlas_sampler, at, layer, clamp(lod - 1.0, 0.0, max(info.atlas.w - 2.0, 0.0)));
    let sky_vis = clamp(vis.x + (2.0 / 3.0) * (vis.z - 0.5) * 3.0, 0.0, 1.0);
    return mix(1.0, a * mix(0.7, 1.0, sky_vis), smoothstep(0.1, 0.5, cov));
}

// tri.rchit's material and main.rgen's lighting of a triangle hit. Returns the colour and the
// surface's opacity (a card's cover, a grass card's texture alpha).
fn mesh_color(v: MeshOut) -> vec4f {
    let flags = v.ids.x;
    let data = v.ids.y;
    let vid = data & 0xFFu;
    let info = variants[vid];
    let leaf = (flags & 128u) != 0u;
    let leaf_id = flags & 63u;
    let seed = (data >> 8u) & 0x1FFFu;
    let dry = f32((data >> 21u) & 15u) / 15.0;

    // (textures are read before anything branches: derivatives need uniform control flow)
    let ca = textureSample(foliage_ca, mat_sampler, v.uv);
    let nt = textureSample(foliage_nt, mat_sampler, v.uv);
    let bc = textureSample(bark_c, mat_sampler, v.uv);
    let bn = textureSample(bark_nah, mat_sampler, v.uv);
    let dpx = dpdx(v.rel);
    let dpy = dpdy(v.rel);
    let dux = dpdx(v.uv);
    let duy = dpdy(v.uv);

    let t = length(v.rel);
    let d = v.rel / t;
    var n = normalize(v.normal);
    var ng = normalize(cross(dpx, dpy));
    if (dot(ng, d) > 0.0) { ng = -ng; }
    // (the side by the modelled normal, not by winding: a card stands for a leaf either way round)
    let underside = leaf && dot(n, d) > 0.0;

    // tangent frame from the uv gradients (image space, v down)
    let det = dux.x * duy.y - dux.y * duy.x;
    let r = select(0.0, 1.0 / det, abs(det) > 1e-14);
    var T = (dpx * duy.y - dpy * dux.y) * r;
    var B = (dpy * dux.x - dpx * duy.x) * r;
    T = normalize(T - n * dot(n, T) + 1e-9);
    B = normalize(B - n * dot(n, B) + 1e-9);

    var albedo: vec3f;
    var trans = vec3f(0.0);
    var ao = 1.0;
    var glossy = false;
    var opacity = v.cover;
    var nrm_tex: vec3f;
    if (leaf) {
        // subtle per-leaf variation on top of the texture
        let inst_id = v.ids.w + (v.ids.z & 0xFFFFFFu) * 2053u;
        let lr = pcg(leaf_id * 7919u + inst_id * 104729u + 17u);
        let h1 = f32(lr & 0xFFFFu) / 65535.0;
        let h2 = f32(lr >> 16u) / 65535.0;
        let hue = mix(vec3f(1.06, 1.0, 0.88), vec3f(0.94, 1.0, 1.08), h1) * mix(0.88, 1.12, h2);
        albedo = ca.rgb * ue_tint(info.leaf_tint.rgb) * info.leaf_tint.w * hue * tree_tint(seed, 1.0);
        albedo = dry_tint(albedo, dry);
        if (underside) { albedo *= vec3f(1.18, 1.15, 1.25); }
        trans = albedo * info.trans_tint.rgb * (nt.b * info.trans_tint.w);
        glossy = !underside;
        nrm_tex = nt.rgb;
        if (info.trans.w > 0.5) { opacity *= ca.a; }
    } else {
        albedo = bc.rgb * ue_tint(info.bark_tint.rgb);
        nrm_tex = bn.rgb;
        ao = pow(bn.b, 1.5);
    }
    // normal map (DirectX convention); the back of a leaf sees the mirrored bumps
    let xy = nrm_tex.rg * 2.0 - 1.0;
    let z = sqrt(max(1.0 - dot(xy, xy), 0.0));
    let nb = select(n, -n, underside);
    n = normalize(T * xy.x + B * xy.y + nb * z);
    if (underside) { n = -n; }

    // ---- main.rgen: a triangle hit's light
    if (dot(n, ng) < 0.0) { n = -n; }
    let nv = dot(n, -d);
    if (nv < 0.03) { n = normalize(n - d * (0.03 - nv)); }
    if ((near.mode.z & FLAG_BAKED_AO) != 0u) {
        ao *= baked_occlusion(info, v.p_plant, v.view_plant, v.scale_dist.x, v.scale_dist.y);
    }
    let L = frame.sun_dir.xyz;
    let E = sun_color(frame);
    let ndl = dot(n, L);
    // (the sun's shadow: the desktop traces it; this technique has none, as the baseline)
    var sh = 0.0;
    if (ndl > 0.0 || leaf) { sh = 1.0; }
    var direct = albedo / PI * E * max(ndl, 0.0) * sh;
    if (leaf) { direct += trans * 2.0 / PI * E * max(-ndl, 0.0) * sh; }
    if (glossy && ndl > 0.0) {
        // waxy leaf tops: a GGX highlight of the sun (F0 0.04, roughness 0.35)
        let V = -d;
        let H = normalize(L + V);
        let n_h = max(dot(n, H), 0.0);
        let n_v = max(dot(n, V), 1e-3);
        let a = 0.35 * 0.35;
        let a2 = a * a;
        let dd = n_h * n_h * (a2 - 1.0) + 1.0;
        let D = a2 / (PI * dd * dd);
        let F = 0.04 + 0.96 * pow(1.0 - max(dot(H, V), 0.0), 5.0);
        let k = a * 0.5;
        let G = ndl / (ndl * (1.0 - k) + k) * n_v / (n_v * (1.0 - k) + k);
        direct += E * (D * F * G / (4.0 * n_v)) * sh;
    }
    let sky_up = vec3f(0.13, 0.20, 0.36);
    let ground = vec3f(0.05, 0.06, 0.035);
    let amb = mix(ground, sky_up, n.y * 0.5 + 0.5);
    if (frame.counters.w != 0u) {
        return vec4f(debug_view(frame, n, albedo, ao, sh, albedo / PI * E * max(ndl, 0.0) * sh + albedo * amb * ao), opacity);
    }
    return vec4f(apply_haze(frame, direct + albedo * amb * ao, d, t), opacity);
}

// Is the fragment kept? Opacity against the leaf mode's threshold, and the dissolve. `dx`, `dy`:
// the screen derivatives of the plant-space position (taken before anything branches).
fn mesh_kept(v: MeshOut, opacity: f32, lod_tex: f32, dx: vec3f, dy: vec3f) -> bool {
    let px = vec2u(v.clip.xy);
    if (v.fade < 1.0 && !mesh_wins(px, v.ids.z, v.fade)) { return false; }
    if (near.mode.x == LEAF_A2C) { return true; }
    var thr = leaf_threshold(px, 2u + (v.ids.z & 255u), v.p_plant, dx, dy);
    if (near.mode.x == LEAF_TEST && (near.mode.z & FLAG_FALLING_CUTOFF) != 0u) {
        // (tri.rahit: box-filtered levels thin the blades' coverage, so the cutoff falls with them)
        thr = mix(0.5, 0.25, clamp(lod_tex / 6.0, 0.0, 1.0));
    }
    return opacity >= thr;
}

fn texture_level(uv: vec2f) -> f32 {
    let dx = dpdx(uv) * 2048.0;
    let dy = dpdy(uv) * 2048.0;
    return 0.5 * log2(max(max(dot(dx, dx), dot(dy, dy)), 1e-8));
}

@fragment
fn fs_mesh(v: MeshOut) -> MeshFrag {
    let lod_tex = texture_level(v.uv);
    let dx = dpdx(v.p_plant);
    let dy = dpdy(v.p_plant);
    let c = mesh_color(v);
    if (!mesh_kept(v, c.a, lod_tex, dx, dy)) { discard; }
    return MeshFrag(vec4f(c.rgb, 1.0));
}

// The visibility measurement (`occl=1`): which part instance a pixel of the finished frame shows.
@fragment
fn fs_mesh_id(v: MeshOut) -> @location(0) u32 {
    let lod_tex = texture_level(v.uv);
    let dx = dpdx(v.p_plant);
    let dy = dpdy(v.p_plant);
    let c = mesh_color(v);
    if (!mesh_kept(v, c.a, lod_tex, dx, dy)) { discard; }
    return v.index + 1u;
}

// The multisampled pass: opacity goes out as alpha, and alpha to coverage makes samples of it.
@fragment
fn fs_mesh_a2c(v: MeshOut) -> MeshFrag {
    let lod_tex = texture_level(v.uv);
    let dx = dpdx(v.p_plant);
    let dy = dpdy(v.p_plant);
    let c = mesh_color(v);
    let fw = fwidth(c.a);
    if (!mesh_kept(v, c.a, lod_tex, dx, dy)) { discard; }
    var a = c.a;
    if (variants[v.ids.y & 0xFFu].trans.w > 0.5) {
        // a texture's alpha edge, sharpened to a pixel (the usual alpha-to-coverage edge)
        a = clamp((a - near.lod.w) / max(fw, 1e-4) + 0.5, 0.0, 1.0);
    }
    return MeshFrag(vec4f(c.rgb, a));
}

// ---------------------------------------------------------------- impostors
struct ImpOut {
    @builtin(position) clip: vec4f,
    @location(0) p: vec3f,                              // the quad's point, plant space
    @location(1) @interpolate(flat) origin: vec3f,      // the camera, plant space
    @location(2) @interpolate(flat) cells: vec4f,       // xy first frame, z which triangle of the grid cell, w level
    @location(3) @interpolate(flat) weights: vec3f,
    @location(4) @interpolate(flat) ids: vec3u,         // variant, plant data, plant number
    @location(5) @interpolate(flat) x_axis: vec3f,      // plant -> world rotation
    @location(6) @interpolate(flat) y_axis: vec3f,
    @location(7) @interpolate(flat) z_axis: vec3f,
    @location(8) @interpolate(flat) scale: f32,
    @location(9) @interpolate(flat) fades: vec2f,       // the mesh's share of the pixels, the share gone by draw distance
}

@vertex
fn vs_imp(@builtin(vertex_index) vi: u32, @builtin(instance_index) plant: u32, @location(0) pos: vec3f, @location(1) packed: u32, @location(2) data: u32, @location(3) tilt: vec2f) -> ImpOut {
    let vid = data & 0xFFu;
    let info = variants[vid];
    let yaw = f32(packed & 0xFFFFu) * (2.0 * PI / 65536.0);
    let scale = f32(packed >> 16u) * (4.0 / 65535.0);
    let rot = plant_rot(yaw, tilt);

    let center_w = pos + rot * (info.center_radius.xyz * scale);
    let to_cam = frame.cam_pos.xyz - center_w;
    let dist = length(to_cam);
    let v_plant = (to_cam / dist) * rot; // (the transpose: world -> plant)

    var o: ImpOut;
    // the mesh's share (rt.glsl meshFade); where it is all the mesh's, no quad
    var fade = 0.0;
    if (near.lod.x > 0.0) { fade = band_fade(near.lod.x, near.lod.y, dist / info.res.w); }
    if (near.mode.y == DISSOLVE_HARD) { fade = select(0.0, 1.0, fade >= 0.5); }
    // small plants dissolve over the last fifth of their draw distance
    let cull = info.frame.z;
    var gone = 0.0;
    if (cull > 0.0) { gone = smoothstep(cull * 0.8, cull, dist); }
    if (near.mode.x == LEAF_TEST || near.mode.x == LEAF_A2C) {
        // (no stochastic resolve: plant by plant, as the baseline)
        gone = select(0.0, 1.0, rnd01((data >> 8u) * 7919u + 3u) >= 1.0 - gone);
    }

    let b = frame_basis(v_plant);
    let corner = vec2f(f32(vi & 1u), f32(vi >> 1u)) * 2.0 - 1.0;
    let p = info.center_radius.xyz + b.r * (corner.x * info.frame.x) + b.u * (corner.y * info.frame.y);
    let world = pos + rot * (p * scale);
    o.clip = frame.view_proj * vec4f(world - frame.cam_pos.xyz, 1.0);
    if (fade >= 1.0 || gone >= 1.0) { o.clip = vec4f(2.0, 2.0, 2.0, 1.0); }
    o.p = p;
    o.origin = ((frame.cam_pos.xyz - pos) * rot) / scale;

    // the three frames around the view direction (impostor.rint pickFrame), weights sharpened
    let n_frames = info.atlas.z;
    let gp = hemi_oct_encode(v_plant) * (n_frames - 1.0);
    let base = min(floor(gp), vec2f(n_frames - 2.0));
    let fr = gp - base;
    var w: vec3f;
    var tri = 0.0;
    if (fr.x + fr.y < 1.0) {
        w = vec3f(1.0 - fr.x - fr.y, fr.x, fr.y);
    } else {
        tri = 1.0;
        w = vec3f(fr.x + fr.y - 1.0, 1.0 - fr.y, 1.0 - fr.x);
    }
    w = w * w;
    w = w * w;
    o.weights = w / (w.x + w.y + w.z);

    // the atlas level whose texels are a pixel's size at the plant (the desktop reads 0.75 of a
    // level finer and lets its temporal filter resolve it: near.lod.z, set when there is one)
    let texel = 2.0 * info.frame.x * scale / info.res.x;
    let lod = clamp(log2(max(dist * frame.cam_up.w / texel, 1e-6)) + near.lod.z, 0.0, info.atlas.w - 1.0);
    o.cells = vec4f(base, tri, lod);
    o.ids = vec3u(vid, data, plant);
    o.x_axis = rot[0];
    o.y_axis = rot[1];
    o.z_axis = rot[2];
    o.scale = scale;
    o.fades = vec2f(fade, gone);
    return o;
}

@fragment
fn fs_imp(v: ImpOut) -> @location(0) vec4f {
    let info = variants[v.ids.x];
    let n_frames = info.atlas.z;
    let centre = info.center_radius.xyz;
    let radius = info.center_radius.w;
    let layer = i32(info.res.z);
    let lod = v.cells.w;
    let march_lod = floor(lod + 0.5);
    let pad = exp2(lod) * 0.5 / info.res.xy;
    let px = vec2u(v.clip.xy);
    let dpx = dpdx(v.p);
    let dpy = dpdy(v.p);

    let ray = v.p - v.origin;
    let d = normalize(ray);
    let q0 = v.p - centre;
    let s = 0.5 / info.frame.xy;
    var cells: array<vec2f, 3>;
    if (v.cells.z < 0.5) {
        cells = array<vec2f, 3>(v.cells.xy, v.cells.xy + vec2f(1.0, 0.0), v.cells.xy + vec2f(0.0, 1.0));
    } else {
        cells = array<vec2f, 3>(v.cells.xy + vec2f(1.0, 1.0), v.cells.xy + vec2f(1.0, 0.0), v.cells.xy + vec2f(0.0, 1.0));
    }

    var cover = 0.0;
    var albedo = vec4f(0.0);
    var normal = vec3f(0.0);
    var vis = vec4f(0.0);
    for (var k = 0; k < 3; k++) {
        let w = v.weights[k];
        if (w < 0.004) { continue; }
        let f = frame_dir(cells[k], n_frames);
        let b = frame_basis(f);
        // the ray in the frame's space: uv across the frame, height towards its viewer in radii
        let A = vec3f(dot(q0, b.r) * s.x + 0.5, dot(q0, b.u) * s.y + 0.5, dot(q0, f) / radius);
        let B = vec3f(dot(d, b.r) * s.x, dot(d, b.u) * s.y, min(dot(d, f) / radius, -0.05 / radius));
        var uv = A.xy;
        for (var it = 0; it < 2; it++) {
            let at = (cells[k] + clamp(uv, pad, 1.0 - pad)) / n_frames * info.atlas.xy;
            let h = textureSampleLevel(atlas_depth, atlas_sampler, at, layer, march_lod).r * 2.0 - 1.0;
            uv = A.xy + B.xy * ((h - A.z) / B.z);
        }
        if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { continue; }
        let at = (cells[k] + clamp(uv, pad, 1.0 - pad)) / n_frames * info.atlas.xy;
        let wc = w * textureSampleLevel(atlas_depth, atlas_sampler, at, layer, lod).g;
        cover += wc;
        albedo += wc * textureSampleLevel(atlas_albedo, atlas_sampler, at, layer, lod);
        normal += wc * oct_decode(textureSampleLevel(atlas_normal, atlas_sampler, at, layer, lod).rg * 2.0 - 1.0);
        vis += wc * textureSampleLevel(atlas_vis, atlas_sampler, at, layer, clamp(lod - 1.0, 0.0, max(info.atlas.w - 2.0, 0.0)));
    }
    // the mesh copy shows here instead (the same number as the mesh's own test)
    if (v.fades.x > 0.0 && mesh_wins(px, v.ids.z, v.fades.x)) { discard; }
    // the draw distance, pixel by pixel (impostor.rint, lodRand channel 3)
    if (v.fades.y > 0.0 && lod_rand(px, v.ids.z, 3u) < v.fades.y) { discard; }
    // coverage: by the leaf mode (the baseline's cutoff of a half, or by chance as the desktop)
    var thr = 0.5;
    if (near.mode.x >= LEAF_HASHED) { thr = leaf_threshold(px, 1u + (v.ids.z & 255u) * 3u, v.p, dpx, dpy); }
    if (cover < max(thr, 1.0e-4)) { discard; }

    let rot = mat3x3f(v.x_axis, v.y_axis, v.z_axis);
    var tx: Texel;
    tx.albedo_ao = albedo / cover;
    tx.normal = normalize(rot * normal);
    tx.vis = vis / cover;
    var look: PlantLook;
    look.seed = (v.ids.y >> 8u) & 0x1FFFu;
    look.dry = f32((v.ids.y >> 21u) & 15u) / 15.0;
    look.species_class = info.frame.w;
    look.trans = info.trans.rgb;
    return vec4f(shade_plant(frame, tx, look, 1.0, rot * d, length(ray) * v.scale), 1.0);
}
