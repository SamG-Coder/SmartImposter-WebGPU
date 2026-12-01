// Technique "canopy", pass 1: the plants that are still drawn, into a G-buffer.
//
// The same quads and the same texel lookup as the baseline (t0_baseline.wgsl): three atlas frames
// around the view direction, two steps of depth parallax, kept where the blended coverage is over
// a half. What differs: nothing is lit here (the texel goes to three targets and pass 2 lights
// every pixel once, with its shadow), and trees thin out with distance by their rank
// (canopy_keep, shared with pass 2, which shades the ground for the ones left out).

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
@group(0) @binding(7) var<uniform> cu: CanopyU;

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) p: vec3f,
    @location(1) @interpolate(flat) origin: vec3f,
    @location(2) @interpolate(flat) cells: vec4f,
    @location(3) @interpolate(flat) weights: vec3f,
    @location(4) @interpolate(flat) ids: vec2u,
    @location(5) @interpolate(flat) x_axis: vec3f,
    @location(6) @interpolate(flat) y_axis: vec3f,
    @location(7) @interpolate(flat) z_axis: vec3f,
    @location(8) @interpolate(flat) scale: f32,
}

fn arc(n: vec3f, v: vec3f) -> vec3f {
    let a = vec3f(n.z, 0.0, -n.x);
    return v * n.y + cross(a, v) + a * (dot(a, v) / (1.0 + n.y));
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) pos: vec3f, @location(1) packed: u32, @location(2) data: u32, @location(3) tilt: vec2f, @location(4) rank: u32) -> VsOut {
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
    let v_plant = (to_cam / dist) * rot;

    var o: VsOut;
    let cull = info.frame.z;
    var gone = false;
    if (cull > 0.0) {
        gone = rnd01((data >> 8u) * 7919u + 3u) >= 1.0 - smoothstep(cull * 0.8, cull, dist);
    } else {
        // thinning: a tree stays while its rank is under the share kept at its distance
        gone = (f32(rank) + 0.5) * (1.0 / 65536.0) >= canopy_keep(cu.opt1, dist);
    }

    let b = frame_basis(v_plant);
    let corner = vec2f(f32(vi & 1u), f32(vi >> 1u)) * 2.0 - 1.0;
    let p = info.center_radius.xyz + b.r * (corner.x * info.frame.x) + b.u * (corner.y * info.frame.y);
    let world = pos + rot * (p * scale);
    o.clip = frame.view_proj * vec4f(world - frame.cam_pos.xyz, 1.0);
    if (gone) { o.clip = vec4f(2.0, 2.0, 2.0, 1.0); }
    o.p = p;
    o.origin = ((frame.cam_pos.xyz - pos) * rot) / scale;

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

    let texel = 2.0 * info.frame.x * scale / info.res.x;
    let lod = clamp(log2(max(dist * frame.cam_up.w / texel, 1e-6)), 0.0, info.atlas.w - 1.0);
    o.cells = vec4f(base, tri, lod);
    o.ids = vec2u(vid, data);
    o.x_axis = x_axis;
    o.y_axis = y_axis;
    o.z_axis = z_axis;
    o.scale = scale;
    return o;
}

struct GOut {
    @location(0) albedo_ao: vec4f,  // rgb sqrt(albedo) as the atlas has it, a baked occlusion
    @location(1) nrm_vis: vec4f,    // xy the normal (world, octahedral), z normal spread, w the visibility atlas's z term
    @location(2) hit: vec4f,        // x distance from the camera to the texel's surface (m), y sky visibility, z variant + 1, w tint seed
}

@fragment
fn fs(v: VsOut) -> GOut {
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
    var along = 0.0;
    for (var k = 0; k < 3; k++) {
        let w = v.weights[k];
        if (w < 0.004) { continue; }
        let f = frame_dir(cells[k], n_frames);
        let b = frame_basis(f);
        let A = vec3f(dot(q0, b.r) * s.x + 0.5, dot(q0, b.u) * s.y + 0.5, dot(q0, f) / radius);
        let B = vec3f(dot(d, b.r) * s.x, dot(d, b.u) * s.y, min(dot(d, f) / radius, -0.05 / radius));
        var uv = A.xy;
        var stp = 0.0;
        for (var it = 0; it < 2; it++) {
            let at = (cells[k] + clamp(uv, pad, 1.0 - pad)) / n_frames * info.atlas.xy;
            let h = textureSampleLevel(atlas_depth, atlas_sampler, at, layer, march_lod).r * 2.0 - 1.0;
            stp = (h - A.z) / B.z;
            uv = A.xy + B.xy * stp;
        }
        if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { continue; }
        let at = (cells[k] + clamp(uv, pad, 1.0 - pad)) / n_frames * info.atlas.xy;
        let wc = w * textureSampleLevel(atlas_depth, atlas_sampler, at, layer, lod).g;
        cover += wc;
        along += wc * stp;
        albedo += wc * textureSampleLevel(atlas_albedo, atlas_sampler, at, layer, lod);
        normal += wc * oct_decode(textureSampleLevel(atlas_normal, atlas_sampler, at, layer, lod).rg * 2.0 - 1.0);
        vis += wc * textureSampleLevel(atlas_vis, atlas_sampler, at, layer, clamp(lod - 1.0, 0.0, max(info.atlas.w - 2.0, 0.0)));
    }
    if (cover < 0.5) { discard; }

    let rot = mat3x3f(v.x_axis, v.y_axis, v.z_axis);
    let vm = vis / cover;
    var o: GOut;
    o.albedo_ao = albedo / cover;
    o.nrm_vis = vec4f(oct_encode(normalize(rot * normal)), vm.y, vm.z);
    // (the surface: the quad's point moved along the ray by the parallax step, clamped to the plant)
    let t_surface = (length(ray) + clamp(along / cover, -radius, radius)) * v.scale;
    o.hit = vec4f(t_surface, vm.x, f32(v.ids.x) + 1.0, f32((v.ids.y >> 8u) & 0x1FFFFu));
    return o;
}
