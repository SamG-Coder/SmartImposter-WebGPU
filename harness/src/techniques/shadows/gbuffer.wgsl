// Sun shadows, pass 1: the baseline's primary visibility (one camera-facing impostor quad per
// plant, t0_baseline.wgsl, unchanged in what it draws) written to a G-buffer instead of being
// lit, so that the shadow of each visible texel is traced once, after depth has settled which
// plant the pixel shows.

struct VariantInfo {
    center_radius: vec4f, // the frames' centre in plant space, w the plant's radius
    frame: vec4f,         // xy half the width and height of a frame (m), z draw distance (0: none), w species class
    atlas: vec4f,         // xy uv scale of this variant's atlas in its layer, z frames per side, w levels
    res: vec4f,           // xy texels per frame at level 0, z layer
    trans: vec4f,         // rgb mean leaf transmission per unit of albedo
    bmin: vec4f,          // the plant's box in its own space
    bmax: vec4f,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> variants: array<VariantInfo, 64>;
@group(0) @binding(2) var atlas_albedo: texture_2d_array<f32>;
@group(0) @binding(3) var atlas_normal: texture_2d_array<f32>;
@group(0) @binding(4) var atlas_depth: texture_2d_array<f32>;
@group(0) @binding(5) var atlas_vis: texture_2d_array<f32>;
@group(0) @binding(6) var atlas_sampler: sampler;

const LOD_BIAS: f32 = 0.0;

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) p: vec3f,
    @location(1) @interpolate(flat) origin: vec3f,
    @location(2) @interpolate(flat) cells: vec4f,
    @location(3) @interpolate(flat) weights: vec3f,
    @location(4) @interpolate(flat) ids: vec2u,         // variant, plant index + 1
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
fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32, @location(0) pos: vec3f, @location(1) packed: u32, @location(2) data: u32, @location(3) tilt: vec2f) -> VsOut {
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
    let lod = clamp(log2(max(dist * frame.cam_up.w / texel, 1e-6)) + LOD_BIAS, 0.0, info.atlas.w - 1.0);
    o.cells = vec4f(base, tri, lod);
    o.ids = vec2u(vid, ii + 1u);
    o.x_axis = x_axis;
    o.y_axis = y_axis;
    o.z_axis = z_axis;
    o.scale = scale;
    return o;
}

struct GOut {
    @location(0) albedo_ao: vec4f, // as the atlas has it: rgb sqrt(albedo), a occlusion
    @location(1) normal: vec4f,    // xyz unit normal in world space, w how far behind the quad the texel lies along the view ray (m)
    @location(2) vis: vec4f,       // the visibility atlas's texel
    @location(3) id: u32,          // plant index + 1 (0: no plant)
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
    var behind = 0.0;
    var best = 0.0;
    for (var k = 0; k < 3; k++) {
        let w = v.weights[k];
        if (w < 0.004) { continue; }
        let f = frame_dir(cells[k], n_frames);
        let b = frame_basis(f);
        let A = vec3f(dot(q0, b.r) * s.x + 0.5, dot(q0, b.u) * s.y + 0.5, dot(q0, f) / radius);
        let B = vec3f(dot(d, b.r) * s.x, dot(d, b.u) * s.y, min(dot(d, f) / radius, -0.05 / radius));
        var uv = A.xy;
        var along = 0.0;
        for (var it = 0; it < 2; it++) {
            let at = (cells[k] + clamp(uv, pad, 1.0 - pad)) / n_frames * info.atlas.xy;
            let h = textureSampleLevel(atlas_depth, atlas_sampler, at, layer, march_lod).r * 2.0 - 1.0;
            along = (h - A.z) / B.z;
            uv = A.xy + B.xy * along;
        }
        if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { continue; }
        let at = (cells[k] + clamp(uv, pad, 1.0 - pad)) / n_frames * info.atlas.xy;
        let wc = w * textureSampleLevel(atlas_depth, atlas_sampler, at, layer, lod).g;
        cover += wc;
        albedo += wc * textureSampleLevel(atlas_albedo, atlas_sampler, at, layer, lod);
        normal += wc * oct_decode(textureSampleLevel(atlas_normal, atlas_sampler, at, layer, lod).rg * 2.0 - 1.0);
        vis += wc * textureSampleLevel(atlas_vis, atlas_sampler, at, layer, clamp(lod - 1.0, 0.0, max(info.atlas.w - 2.0, 0.0)));
        // where the texel is in space: the strongest frame's surface along the view ray
        if (wc > best) {
            best = wc;
            behind = along;
        }
    }
    if (cover < 0.5) { discard; }

    let rot = mat3x3f(v.x_axis, v.y_axis, v.z_axis);
    var o: GOut;
    o.albedo_ao = albedo / cover;
    o.normal = vec4f(normalize(rot * normal), behind * v.scale);
    o.vis = vis / cover;
    o.id = v.ids.y;
    return o;
}
