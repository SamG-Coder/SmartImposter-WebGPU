// The far field's per-variant tables, made once on the GPU from the atlases' coarsest level
// (tf_far.rs). shaders/common.wgsl is in front of this file.
//
// Per (variant, view): the view's mean texel, weighted by the chance that a sample is stopped
// there (4 vec4: sqrt of the mean albedo and the occlusion; the mean normal and the mean chance
// of being stopped over the whole frame; the mean visibility; unused).
// Per (variant, view, direction of the sun round the tree): the view's mean lit colour without
// haze, as A + tint x B (2 vec4). shade_plant is affine in the tree's tint, channel by channel,
// when the plant is not dry, so two evaluations (no tint, and one known tint) give A and B.

struct VariantInfo {
    center_radius: vec4f,
    frame: vec4f,
    atlas: vec4f,
    res: vec4f,
    trans: vec4f,
}

struct BakeU {
    variants: u32,
    bins: u32,
    mean_entries: u32,
    self_shadow: u32,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> variants: array<VariantInfo, 64>;
@group(0) @binding(2) var<uniform> bake: BakeU;
@group(0) @binding(3) var atlas_albedo: texture_2d_array<f32>;
@group(0) @binding(4) var atlas_normal: texture_2d_array<f32>;
@group(0) @binding(5) var atlas_depth: texture_2d_array<f32>;
@group(0) @binding(6) var atlas_vis: texture_2d_array<f32>;
@group(0) @binding(7) var<storage, read_write> tables: array<vec4f>;

// Does the sun reach the point `q` (plant space, relative to the frames' centre) past the
// plant's own crown? The view that faces the sun is the plant's shadow map.
fn self_lit(info: VariantInfo, q: vec3f, L: vec3f, level: u32) -> f32 {
    let n = info.atlas.z;
    let cell = floor(hemi_oct_encode(L) * (n - 1.0) + 0.5);
    let f = frame_dir(cell, n);
    let b = frame_basis(f);
    let uv = vec2f(dot(q, b.r), dot(q, b.u)) * (0.5 / info.frame.xy) + 0.5;
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { return 1.0; }
    let fsz = vec2u(info.res.xy) >> vec2u(level);
    let at = vec2u(cell) * fsz + min(vec2u(uv * vec2f(fsz)), fsz - 1u);
    let dz = textureLoad(atlas_depth, at, i32(info.res.z), level).rg;
    let h = dot(q, f) / info.center_radius.w;
    // (a layer of foliage 0.12 R nearer the sun than this point shades it by its coverage)
    if (dz.g > 0.02 && dz.r * 2.0 - 1.0 > h + 0.12) { return 1.0 - clamp((dz.g - 0.03) / 0.94, 0.0, 1.0); }
    return 1.0;
}

@compute @workgroup_size(64)
fn cs_bake(@builtin(global_invocation_id) gid: vec3u) {
    let per_cell = bake.bins + 1u;
    let job = gid.x + gid.y * 16384u;
    if (job >= bake.variants * 144u * per_cell) { return; }
    let bin = job % per_cell;
    let cell_index = (job / per_cell) % 144u;
    let vid = job / (per_cell * 144u);
    let info = variants[vid];
    let n = u32(info.atlas.z);
    let cell = vec2u(cell_index % n, cell_index / n);
    let level = u32(info.atlas.w) - 1u;
    let fsz = vec2u(info.res.xy) >> vec2u(level);
    let layer = i32(info.res.z);
    let f = frame_dir(vec2f(cell), f32(n));
    let b = frame_basis(f);

    // the sun in the plant's space for this bin's yaw
    let yaw = f32(bin) * (2.0 * PI / f32(max(bake.bins, 1u)));
    let cs = vec2f(cos(yaw), sin(yaw));
    let Lw = frame.sun_dir.xyz;
    let L = vec3f(cs.x * Lw.x - cs.y * Lw.z, Lw.y, cs.y * Lw.x + cs.x * Lw.z);
    var fr = frame;
    fr.sun_dir = vec4f(L, frame.sun_dir.w);
    fr.counters.w = 0u;
    var look: PlantLook;
    look.dry = 0.0;
    look.species_class = info.frame.w;
    look.trans = info.trans.rgb;

    var sw = 0.0;
    var s_alb = vec4f(0.0);
    var s_n = vec3f(0.0);
    var s_vis = vec4f(0.0);
    var s_r1 = vec3f(0.0);
    var s_r2 = vec3f(0.0);
    for (var j = 0u; j < fsz.y; j++) {
        for (var i = 0u; i < fsz.x; i++) {
            let at = cell * fsz + vec2u(i, j);
            let dz = textureLoad(atlas_depth, at, layer, level).rg;
            if (dz.g <= 0.02) { continue; }
            let w = clamp((dz.g - 0.03) / 0.94, 0.0, 1.0);
            if (w <= 0.0) { continue; }
            var tx: Texel;
            tx.albedo_ao = textureLoad(atlas_albedo, at, layer, level);
            tx.normal = oct_decode(textureLoad(atlas_normal, at, layer, level).rg * 2.0 - 1.0);
            tx.vis = textureLoad(atlas_vis, at, layer, max(level, 1u) - 1u);
            sw += w;
            if (bin == bake.bins) {
                s_alb += w * vec4f(tx.albedo_ao.rgb * tx.albedo_ao.rgb, tx.albedo_ao.a);
                s_n += w * tx.normal;
                s_vis += w * tx.vis;
            } else {
                var lit = 1.0;
                if (bake.self_shadow != 0u) {
                    let uv = (vec2f(f32(i), f32(j)) + 0.5) / vec2f(fsz);
                    let q = b.r * ((uv.x * 2.0 - 1.0) * info.frame.x) + b.u * ((uv.y * 2.0 - 1.0) * info.frame.y) + f * ((dz.r * 2.0 - 1.0) * info.center_radius.w);
                    lit = self_lit(info, q, L, level);
                }
                look.seed = 0u;
                s_r1 += w * shade_plant(fr, tx, look, lit, -f, 0.0);
                look.seed = 63u;
                s_r2 += w * shade_plant(fr, tx, look, lit, -f, 0.0);
            }
        }
    }
    let inv = 1.0 / max(sw, 1e-6);
    if (bin == bake.bins) {
        let o = (vid * 144u + cell_index) * 4u;
        let a = s_alb * inv;
        tables[o] = vec4f(sqrt(a.rgb), a.a);
        tables[o + 1u] = vec4f(s_n * inv, sw / f32(fsz.x * fsz.y));
        tables[o + 2u] = s_vis * inv;
        tables[o + 3u] = vec4f(0.0);
    } else {
        let o = bake.mean_entries + ((vid * 144u + cell_index) * bake.bins + bin) * 2u;
        let t2 = tree_tint(63u, 1.0);
        let r1 = s_r1 * inv;
        let r2 = s_r2 * inv;
        let B = (r1 - r2) / (vec3f(1.0) - t2);
        tables[o] = vec4f(r1 - B, sw / f32(fsz.x * fsz.y));
        tables[o + 1u] = vec4f(B, 0.0);
    }
}
