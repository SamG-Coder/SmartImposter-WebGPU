// The harness's own part of every frame: the sky and the terrain, drawn before the technique,
// (the tonemap to the screen after it is present.wgsl). The same for every technique.
//
// The ground is a stand-in, not the desktop's: the desktop blends scanned ground materials and
// traces the trees' shadows onto them (tri.rchit); here the ground is a few flat colours mixed
// by the scene's far mask, darkened under the canopy by the mask's canopy cover.

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var far_mask: texture_2d<f32>;
@group(0) @binding(2) var mask_sampler: sampler;

struct SkyOut {
    @builtin(position) clip: vec4f,
    @location(0) ndc: vec2f,
}

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    // (depth 0: the far end of reverse Z)
    return SkyOut(vec4f(p, 0.0, 1.0), p);
}

@fragment
fn fs_sky(v: SkyOut) -> @location(0) vec4f {
    let t = frame.cam_pos.w;
    let d = normalize(frame.cam_fwd.xyz + frame.cam_right.xyz * (v.ndc.x * t * frame.cam_right.w) + frame.cam_up.xyz * (v.ndc.y * t));
    if (frame.counters.w != 0u) { return vec4f(0.35, 0.45, 0.6, 1.0); }
    return vec4f(sky_color(frame, d), 1.0);
}

struct TerrainIn {
    @location(0) pos: vec3f,
    @location(1) nrm_bank: vec4f, // xyz normal, w nearness of water
    @location(2) depth: f32,      // water over the bed (m)
}

struct TerrainOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) nrm: vec3f,
    @location(2) water: vec2f,
}

@vertex
fn vs_terrain(v: TerrainIn) -> TerrainOut {
    // (over water the surface is drawn, not the bed)
    let world = v.pos + vec3f(0.0, v.depth, 0.0);
    var o: TerrainOut;
    o.clip = frame.view_proj * vec4f(world - frame.cam_pos.xyz, 1.0);
    o.world = world;
    o.nrm = v.nrm_bank.xyz;
    o.water = vec2f(v.depth, v.nrm_bank.w);
    return o;
}

@fragment
fn fs_terrain(v: TerrainOut) -> @location(0) vec4f {
    let to = v.world - frame.cam_pos.xyz;
    let t = length(to);
    let d = to / t;
    let L = frame.sun_dir.xyz;
    let E = sun_color(frame);
    var n = normalize(v.nrm);
    let m = textureSampleLevel(far_mask, mask_sampler, v.world.xz / (2.0 * frame.params.w) + 0.5, 0.0);
    let r2 = dot(v.world.xz, v.world.xz);
    let alt = v.world.y + r2 / (2.0 * 6371000.0);
    let slope = 1.0 - n.y;

    var alb = mix(vec3f(0.095, 0.145, 0.035), vec3f(0.21, 0.18, 0.08), m.b * 0.7);
    alb = mix(alb, vec3f(0.07, 0.12, 0.03), m.g * 0.5);
    alb = mix(alb, vec3f(0.085, 0.07, 0.04), smoothstep(0.15, 0.6, m.r));
    // beyond the grown forest its canopy is painted on the ground
    alb = mix(alb, vec3f(0.035, 0.065, 0.02), m.a);
    alb = mix(alb, vec3f(0.20, 0.19, 0.18), max(smoothstep(0.3, 0.55, slope), smoothstep(1250.0, 1450.0, alt)));
    alb = mix(alb, vec3f(0.85), smoothstep(1650.0, 1800.0, alt) * (1.0 - smoothstep(0.45, 0.75, slope)));

    let cover = m.r;
    let sh = 1.0 - 0.8 * cover;
    let ao = 1.0 - 0.6 * cover;
    let sky_up = vec3f(0.13, 0.20, 0.36);
    let ground = vec3f(0.05, 0.06, 0.035);
    var col = alb / PI * E * max(dot(n, L), 0.0) * sh + alb * mix(ground, sky_up, n.y * 0.5 + 0.5) * ao;

    if (v.water.x > 0.02) {
        // water: its own dark colour, the sky mirrored at grazing angles
        let up = vec3f(0.0, 1.0, 0.0);
        let cosv = max(dot(-d, up), 0.0);
        let F = 0.02 + 0.98 * pow(1.0 - cosv, 5.0);
        let deep = vec3f(0.02, 0.045, 0.05) * (E.g * max(L.y, 0.0) / PI + 0.2);
        let shallow = smoothstep(0.02, 0.6, v.water.x);
        col = mix(col, mix(deep, sky_color(frame, reflect(d, up)), F), shallow);
    }
    if (frame.counters.w != 0u) {
        return vec4f(debug_view(frame, n, alb, ao, sh, col), 1.0);
    }
    return vec4f(apply_haze(frame, col, d, t), 1.0);
}
