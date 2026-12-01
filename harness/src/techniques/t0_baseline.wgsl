// Technique 0, the baseline: every plant of the scene is one camera-facing quad showing its
// octahedral impostor, all in one instanced draw. No culling, no LOD, no shadows.
//
// Per quad (vertex stage): the three atlas frames around the direction from the plant to the
// camera and their weights. Per pixel: each of those frames is looked up where the view ray
// meets its baked surface (two steps of depth parallax from the quad's plane), the three are
// blended by weight x coverage, and the pixel is kept where the blended coverage is over a half.

struct VariantInfo {
    center_radius: vec4f, // the frames' centre in plant space, w the plant's radius
    frame: vec4f,         // xy half the width and height of a frame (m), z draw distance (0: none), w species class
    atlas: vec4f,         // xy uv scale of this variant's atlas in its layer, z frames per side, w levels
    res: vec4f,           // xy texels per frame at level 0, z layer
    trans: vec4f,         // rgb mean leaf transmission per unit of albedo
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> variants: array<VariantInfo, 64>;
@group(0) @binding(2) var atlas_albedo: texture_2d_array<f32>;
@group(0) @binding(3) var atlas_normal: texture_2d_array<f32>;
@group(0) @binding(4) var atlas_depth: texture_2d_array<f32>;
@group(0) @binding(5) var atlas_vis: texture_2d_array<f32>;
@group(0) @binding(6) var atlas_sampler: sampler;

// (the desktop samples 0.75 of a level finer than the pixel's footprint and lets its temporal
// filter resolve the extra detail; a single frame without one keeps the footprint's level)
const LOD_BIAS: f32 = 0.0;

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) p: vec3f,                              // the quad's point, plant space
    @location(1) @interpolate(flat) origin: vec3f,      // the camera, plant space
    @location(2) @interpolate(flat) cells: vec4f,       // xy first frame, z which triangle of the grid cell, w level
    @location(3) @interpolate(flat) weights: vec3f,
    @location(4) @interpolate(flat) ids: vec2u,         // variant, plant data
    @location(5) @interpolate(flat) x_axis: vec3f,      // plant -> world rotation
    @location(6) @interpolate(flat) y_axis: vec3f,
    @location(7) @interpolate(flat) z_axis: vec3f,
    @location(8) @interpolate(flat) scale: f32,
}

// v turned by the rotation that takes +y to the unit vector n.
fn arc(n: vec3f, v: vec3f) -> vec3f {
    let a = vec3f(n.z, 0.0, -n.x);
    return v * n.y + cross(a, v) + a * (dot(a, v) / (1.0 + n.y));
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) pos: vec3f, @location(1) packed: u32, @location(2) data: u32, @location(3) tilt: vec2f) -> VsOut {
    let vid = data & 0xFFu;
    let info = variants[vid];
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
    let rot = mat3x3f(x_axis, y_axis, z_axis);

    let center_w = pos + rot * (info.center_radius.xyz * scale);
    let to_cam = frame.cam_pos.xyz - center_w;
    let dist = length(to_cam);
    let v_plant = (to_cam / dist) * rot; // (the transpose: world -> plant)

    var o: VsOut;
    // Small plants dissolve over the last fifth of their draw distance: plant by plant here.
    let cull = info.frame.z;
    var gone = false;
    if (cull > 0.0) {
        gone = rnd01((data >> 8u) * 7919u + 3u) >= 1.0 - smoothstep(cull * 0.8, cull, dist);
    }

    let b = frame_basis(v_plant);
    let corner = vec2f(f32(vi & 1u), f32(vi >> 1u)) * 2.0 - 1.0;
    let p = info.center_radius.xyz + b.r * (corner.x * info.frame.x) + b.u * (corner.y * info.frame.y);
    let world = pos + rot * (p * scale);
    o.clip = frame.view_proj * vec4f(world - frame.cam_pos.xyz, 1.0);
    if (gone) { o.clip = vec4f(2.0, 2.0, 2.0, 1.0); }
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

    // the atlas level whose texels are a pixel's size at the plant
    let texel = 2.0 * info.frame.x * scale / info.res.x;
    let lod = clamp(log2(max(dist * frame.cam_up.w / texel, 1e-6)) + LOD_BIAS, 0.0, info.atlas.w - 1.0);
    o.cells = vec4f(base, tri, lod);
    o.ids = vec2u(vid, data);
    o.x_axis = x_axis;
    o.y_axis = y_axis;
    o.z_axis = z_axis;
    o.scale = scale;
    return o;
}

@fragment
fn fs(v: VsOut) -> @location(0) vec4f {
    let info = variants[v.ids.x];
    let n_frames = info.atlas.z;
    let centre = info.center_radius.xyz;
    let radius = info.center_radius.w;
    let layer = i32(info.res.z);
    let lod = v.cells.w;
    let march_lod = floor(lod + 0.5);
    let pad = exp2(lod) * 0.5 / info.res.xy;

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
    if (cover < 0.5) { discard; }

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
