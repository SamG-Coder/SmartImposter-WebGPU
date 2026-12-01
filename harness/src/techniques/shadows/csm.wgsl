// The control for the shadow experiments: classic cascaded shadow maps of the impostors.
//
// Every plant is one quad facing the sun, drawn into each cascade's depth map; the fragment
// stage looks the plant's sun-facing atlas frame up through two steps of depth parallax (the
// baseline's own lookup), keeps texels of coverage over a half, and writes the baked surface's
// depth. No culling per cascade: every plant goes through the vertex stage of every cascade.

struct VariantInfo {
    center_radius: vec4f,
    frame: vec4f,
    atlas: vec4f,
    res: vec4f,
    trans: vec4f,
    bmin: vec4f,
    bmax: vec4f,
}

struct Cascade {
    to_clip: mat4x4f, // (world - camera) -> the map's clip space, reverse Z (1 nearest the sun)
    info: vec4f,      // x a map texel's size in the world (m), y the depth range (m)
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> variants: array<VariantInfo, 64>;
@group(0) @binding(2) var<uniform> cascade: Cascade;
@group(0) @binding(3) var atlas_depth: texture_2d_array<f32>;
@group(0) @binding(4) var atlas_sampler: sampler;

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) p: vec3f,
    @location(1) @interpolate(flat) cell_lod: vec3f,
    @location(2) @interpolate(flat) to_sun: vec3f, // plant space, unit
    @location(3) @interpolate(flat) vid_scale: vec2f,
}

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
    let to_sun = normalize(frame.sun_dir.xyz * rot);

    // the same plants as the picture: small ones dissolve with distance from the camera
    let center_w = pos + rot * (info.center_radius.xyz * scale);
    var gone = false;
    let cull = info.frame.z;
    if (cull > 0.0) {
        gone = rnd01((data >> 8u) * 7919u + 3u) >= 1.0 - smoothstep(cull * 0.8, cull, distance(frame.cam_pos.xyz, center_w));
    }

    let b = frame_basis(to_sun);
    let corner = vec2f(f32(vi & 1u), f32(vi >> 1u)) * 2.0 - 1.0;
    let p = info.center_radius.xyz + b.r * (corner.x * info.frame.x) + b.u * (corner.y * info.frame.y);
    let world = pos + rot * (p * scale);
    var o: VsOut;
    o.clip = cascade.to_clip * vec4f(world - frame.cam_pos.xyz, 1.0);
    if (gone) { o.clip = vec4f(2.0, 2.0, 2.0, 1.0); }
    o.p = p;

    // the frame nearest the sun's direction
    let n_frames = info.atlas.z;
    let gp = hemi_oct_encode(to_sun) * (n_frames - 1.0);
    let cell = min(floor(gp + 0.5), vec2f(n_frames - 1.0));
    // the atlas level whose texels are a map texel's size
    let texel = 2.0 * info.frame.x * scale / info.res.x;
    let lod = clamp(log2(max(cascade.info.x / texel, 1e-6)), 0.0, info.atlas.w - 1.0);
    o.cell_lod = vec3f(cell, lod);
    o.to_sun = to_sun;
    o.vid_scale = vec2f(f32(vid), scale);
    return o;
}

@fragment
fn fs(v: VsOut) -> @builtin(frag_depth) f32 {
    let info = variants[u32(v.vid_scale.x)];
    let n_frames = info.atlas.z;
    let layer = i32(info.res.z);
    let lod = v.cell_lod.z;
    let level = floor(lod + 0.5);
    let pad = exp2(lod) * 0.5 / info.res.xy;
    let cell = v.cell_lod.xy;
    let d = -v.to_sun;
    let q0 = v.p - info.center_radius.xyz;
    let s = 0.5 / info.frame.xy;
    let f = frame_dir(cell, n_frames);
    let b = frame_basis(f);
    let radius = info.center_radius.w;
    let A = vec3f(dot(q0, b.r) * s.x + 0.5, dot(q0, b.u) * s.y + 0.5, dot(q0, f) / radius);
    let B = vec3f(dot(d, b.r) * s.x, dot(d, b.u) * s.y, min(dot(d, f) / radius, -0.05 / radius));
    var uv = A.xy;
    var along = 0.0;
    for (var it = 0; it < 2; it++) {
        let at = (cell + clamp(uv, pad, 1.0 - pad)) / n_frames * info.atlas.xy;
        let h = textureSampleLevel(atlas_depth, atlas_sampler, at, layer, level).r * 2.0 - 1.0;
        along = (h - A.z) / B.z;
        uv = A.xy + B.xy * along;
    }
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { discard; }
    let at = (cell + clamp(uv, pad, 1.0 - pad)) / n_frames * info.atlas.xy;
    if (textureSampleLevel(atlas_depth, atlas_sampler, at, layer, lod).g < 0.5) { discard; }
    // (the surface is `along` plant units down the light's ray from the quad: nearer the sun
    // when negative)
    return clamp(v.clip.z - along * v.vid_scale.y / cascade.info.y, 0.0, 1.0);
}
