// Technique "splats": the plants that are not splats, and the reference the splats are judged
// against, drawn the desktop's way: a port of shaders/impostor.rint's primary ray. Each plant's
// box is rasterised (back faces, so a camera inside the box still gets fragments), and each pixel
// marches its ray through the baked depth of ONE of the three frames round the view direction,
// chosen by chance with the desktop's sharpened weights, with the desktop's 0.12-radius shell,
// up to 40 steps, six bisections, and one coverage decision by chance at the crossing. The level
// is the ray footprint's, 0.75 finer (the desktop's bias). Plants with a draw distance dissolve
// per pixel and frame over its last fifth, as the desktop does. Lit by common.wgsl shade_plant
// with no shadow (sun_vis 1), as every harness technique so far.
//
// Then the still camera's mean (`accum`, `accout`): the desktop's reference pictures are 64
// accumulated frames; this is the running mean of the frames since the camera stopped.

//## imp
struct IOut {
    @builtin(position) clip: vec4f,
    @location(0) rel: vec3f,
    @location(1) @interpolate(flat) plant: u32,
}

const BOX_IDX = array<u32, 36>(0u, 2u, 1u, 1u, 2u, 3u, 4u, 5u, 6u, 5u, 7u, 6u, 0u, 1u, 4u, 1u, 5u, 4u, 2u, 6u, 3u, 3u, 6u, 7u, 0u, 4u, 2u, 2u, 4u, 6u, 1u, 3u, 5u, 3u, 7u, 5u);

@vertex
fn vs_imp(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> IOut {
    var o: IOut;
    let p = imp_plant(ii);
    let info = variants[p.vid];
    let k = BOX_IDX[vi];
    let corner = vec3f(f32(k & 1u), f32((k >> 1u) & 1u), f32((k >> 2u) & 1u));
    let pad = (info.bmax.xyz - info.bmin.xyz) * 0.01;
    let local = mix(info.bmin.xyz - pad, info.bmax.xyz + pad, corner);
    o.rel = p.pos - frame.cam_pos.xyz + p.rot * (local * p.scale);
    o.clip = frame.view_proj * vec4f(o.rel, 1.0);
    o.plant = ii;
    let cull = info.frame.z;
    if (cull > 0.0) {
        let c = p.pos + p.rot * (info.center_radius.xyz * p.scale);
        if (distance(c, frame.cam_pos.xyz) > cull) { o.clip = vec4f(2.0, 2.0, 2.0, 1.0); }
    }
    return o;
}

struct Ctx {
    vid: u32,
    layer: i32,
    c: vec3f,
    R: f32,
    N: f32,
    res: vec2f,
    ext: vec2f,
    uvs: vec2f,
    lod: f32,
    march_lod: f32,
    thr: f32,
}

fn atlas_uv(m: Ctx, cell: vec2f, uv: vec2f) -> vec2f {
    let pad = exp2(m.lod) * 0.5 / m.res;
    return (cell + clamp(uv, pad, 1.0 - pad)) / m.N * m.uvs;
}

fn in_frame(uv: vec2f) -> bool { return all(uv >= vec2f(0.0)) && all(uv <= vec2f(1.0)); }

fn solid(m: Ctx, cell: vec2f, s: vec3f, thick: f32) -> bool {
    if (!in_frame(s.xy)) { return false; }
    var dz = textureSampleLevel(atlas_depth, atlas_sampler, atlas_uv(m, cell, s.xy), m.layer, m.march_lod).rg;
    dz.x = dz.x * 2.0 - 1.0;
    return dz.y > 0.02 && s.z <= dz.x && s.z >= dz.x - thick;
}

fn coverage_at(m: Ctx, cell: vec2f, uv: vec2f) -> f32 {
    if (!in_frame(uv)) { return 0.0; }
    return textureSampleLevel(atlas_depth, atlas_sampler, atlas_uv(m, cell, uv), m.layer, m.march_lod).g;
}

// impostor.rint marchFrame for a primary ray (frontOnly, not layered): x = hit, y = t, zw = uv
fn march(m: Ctx, cell: vec2f, o: vec3f, d: vec3f, t0: f32, t1: f32) -> vec4f {
    let f = frame_dir(cell, m.N);
    let b = frame_basis(f);
    let s = 0.5 / m.ext;
    let q0 = o - m.c;
    let A = vec3f(dot(q0, b.r) * s.x + 0.5, dot(q0, b.u) * s.y + 0.5, dot(q0, f) / m.R);
    let B = vec3f(dot(d, b.r) * s.x, dot(d, b.u) * s.y, dot(d, f) / m.R);
    let SHELL = 0.12;
    let span = abs(B.z) * (t1 - t0);
    let steps = clamp(i32(ceil(span / (0.8 * SHELL))), 6, 40);
    let dt = (t1 - t0) / f32(steps);
    var t_prev = t0;
    var inside = false;
    for (var i = 0; i <= steps; i++) {
        let t = t0 + dt * f32(i);
        let S = A + B * t;
        let sd = solid(m, cell, S, SHELL);
        if (inside || i == 0) {
            inside = sd;
            t_prev = t;
            continue;
        }
        if (sd) {
            var lo = t_prev;
            var hi = t;
            for (var k = 0; k < 6; k++) {
                let mid = 0.5 * (lo + hi);
                if (solid(m, cell, A + B * mid, SHELL)) { hi = mid; } else { lo = mid; }
            }
            let Sc = A + B * hi;
            if (coverage_at(m, cell, Sc.xy) > m.thr) { return vec4f(1.0, hi, Sc.xy); }
            inside = true;
        }
        t_prev = t;
    }
    return vec4f(0.0);
}

// impostor.rint pickFrame
fn pick_frame(n: f32, v: vec3f, xi: f32) -> vec2f {
    let gp = hemi_oct_encode(v) * (n - 1.0);
    let base = min(floor(gp), vec2f(n - 2.0));
    let fr = gp - base;
    var cells: array<vec2f, 3>;
    var w: vec3f;
    if (fr.x + fr.y < 1.0) {
        cells = array<vec2f, 3>(base, base + vec2f(1.0, 0.0), base + vec2f(0.0, 1.0));
        w = vec3f(1.0 - fr.x - fr.y, fr.x, fr.y);
    } else {
        cells = array<vec2f, 3>(base + vec2f(1.0, 1.0), base + vec2f(1.0, 0.0), base + vec2f(0.0, 1.0));
        w = vec3f(fr.x + fr.y - 1.0, 1.0 - fr.y, 1.0 - fr.x);
    }
    w = w * w;
    w = w * w;
    w /= (w.x + w.y + w.z);
    if (xi < w.x) { return cells[0]; }
    if (xi < w.x + w.y) { return cells[1]; }
    return cells[2];
}

fn lod_rand(pix: vec2u, tree: u32, channel: u32) -> f32 {
    return rnd01(hash2(pix) ^ pcg((frame.counters.x + P.e.x) * 2654435761u + tree * 97u + channel));
}

struct ImpOut {
    @location(0) colour: vec4f,
    @builtin(frag_depth) depth: f32,
}

@fragment
fn fs_imp(v: IOut) -> ImpOut {
    let p = imp_plant(v.plant);
    let info = variants[p.vid];
    let pix = vec2u(v.clip.xy);
    let dir = normalize(v.rel);
    // the ray in plant space, scaled so that t stays world metres
    let o = ((frame.cam_pos.xyz - p.pos) * p.rot) / p.scale;
    let d = (dir * p.rot) / p.scale;
    let inv = 1.0 / d;
    let ta = (info.bmin.xyz - o) * inv;
    let tb = (info.bmax.xyz - o) * inv;
    let tmn = min(ta, tb);
    let tmx = max(ta, tb);
    let t0 = max(max(max(tmn.x, tmn.y), tmn.z), frame.cam_fwd.w);
    let t1 = min(min(tmx.x, tmx.y), tmx.z);
    if (t0 >= t1) { discard; }
    let tree = v.plant;
    let xi = lod_rand(pix, tree, 3u);
    let cull = info.frame.z;
    if (cull > 0.0) {
        let c = p.pos + p.rot * (info.center_radius.xyz * p.scale);
        let d_tree = distance(c, frame.cam_pos.xyz);
        if (xi >= 1.0 - smoothstep(cull * 0.8, cull, d_tree)) { discard; }
    }
    var m: Ctx;
    m.vid = p.vid;
    m.layer = i32(info.res.z);
    m.c = info.center_radius.xyz;
    m.R = info.center_radius.w;
    m.N = info.atlas.z;
    m.res = info.res.xy;
    m.ext = info.frame.xy;
    m.uvs = info.atlas.xy;
    let texel = 2.0 * m.ext.x * p.scale / m.res.x;
    let lod_exact = log2(max(t0 * frame.cam_up.w / texel, 1e-6));
    m.lod = clamp(lod_exact - 0.75, 0.0, info.atlas.w - 1.0);
    m.march_lod = floor(m.lod + 0.5);
    let seed = hash2(pix) ^ pcg((frame.counters.x + P.e.x) * 7919u + tree * 104729u);
    m.thr = mix(0.03, 0.97, rnd01(seed));
    let dn = normalize(d);
    let cell = pick_frame(m.N, -dn, xi);
    let h = march(m, cell, o, d, t0, t1);
    if (h.x < 0.5) { discard; }
    let auv = atlas_uv(m, cell, h.zw);
    var tx: Texel;
    tx.albedo_ao = textureSampleLevel(atlas_albedo, atlas_sampler, auv, m.layer, m.lod);
    let nxy = textureSampleLevel(atlas_normal, atlas_sampler, auv, m.layer, m.lod).rg * 2.0 - 1.0;
    tx.normal = normalize(p.rot * oct_decode(nxy));
    tx.vis = textureSampleLevel(atlas_vis, atlas_sampler, auv, m.layer, clamp(m.lod - 1.0, 0.0, max(info.atlas.w - 2.0, 0.0)));
    var out: ImpOut;
    if (P.c.w != 0u) {
        if (p.vid == P.a.w) {
            out.colour = vec4f(mask_colour(plant_px(p).y), 1.0);
        } else {
            out.colour = vec4f(0.0, 0.0, 1.0, 1.0);
        }
    } else {
        out.colour = vec4f(shade_plant(frame, tx, plant_look(p), 1.0, dir, h.y), 1.0);
    }
    let clip = frame.view_proj * vec4f(dir * h.y, 1.0);
    out.depth = clip.z / clip.w;
    return out;
}

//## accum
@group(1) @binding(0) var hdr_in: texture_2d<f32>;
@group(1) @binding(1) var<storage, read_write> acc: array<vec4f>;
@group(1) @binding(2) var<uniform> accp: vec4u; // x 1 = start again, y frames in the mean

@compute @workgroup_size(8, 8)
fn accum(@builtin(global_invocation_id) gid: vec3u) {
    let w = u32(frame.size.x);
    if (gid.x >= w || gid.y >= u32(frame.size.y)) { return; }
    let c = textureLoad(hdr_in, vec2i(gid.xy), 0);
    let i = gid.y * w + gid.x;
    if (accp.x == 1u) { acc[i] = c; } else { acc[i] += c; }
}

//## accout
@group(1) @binding(1) var<storage, read> acc: array<vec4f>;
@group(1) @binding(2) var<uniform> accp: vec4u;

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_accout(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let i = u32(pos.y) * u32(frame.size.x) + u32(pos.x);
    return acc[i] / f32(max(accp.y, 1u));
}
