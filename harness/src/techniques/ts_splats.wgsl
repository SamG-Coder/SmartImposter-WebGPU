// Technique "splats": the passes. ts_splats.rs compiles each section (between `//## NAME` lines)
// with ts_splats_common.wgsl and harness common.wgsl in front.
//
//   lod      one thread per plant: frustum, how many points (a prefix of the species' ordered
//            surfels), and items of 64 points appended for the passes that draw them
//   args     the indirect dispatch and draw sizes from the item count
//   rast     the compute rasteriser: `depth` keeps the nearest disc per pixel with a 32-bit
//            atomicMax on reverse-Z depth bits, `ident` writes the point's number where its
//            depth won (the far session's two-pass form)
//   resolve  full screen: shade the winning point of each pixel, write colour and depth
//   draw     hardware paths: quads (discs or gaussians), points, blended and sorted gaussians
//   wbcomp   weighted blended transparency: composite onto the frame

//## lod
@group(1) @binding(0) var<storage, read_write> items: array<vec2u>;
@group(1) @binding(1) var<storage, read_write> counters: array<atomic<u32>, 8>;
@group(1) @binding(2) var<storage, read_write> inst_n: array<u32>;
@group(1) @binding(7) var<storage, read_write> tiny: array<u32>;

@compute @workgroup_size(64)
fn lod(@builtin(global_invocation_id) gid: vec3u, @builtin(num_workgroups) nwg: vec3u) {
    let i = gid.x + gid.y * nwg.x * 64u;
    if (i >= P.a.y) { return; }
    let p = splat_plant(i);
    let info = variants[p.vid];
    let c = p.pos + p.rot * (info.center_radius.xyz * p.scale);
    let rad = info.center_radius.w * p.scale;
    var visible = true;
    for (var k = 0; k < 5; k++) {
        if (dot(P.planes[k].xyz, c) + P.planes[k].w < -rad) { visible = false; }
    }
    if (!visible) { inst_n[i] = 0u; return; }
    let px = plant_px(p);
    var n: u32;
    if (P.c.y > 0u) {
        n = P.c.y;
    } else {
        n = u32(ceil(P.b.x * px.x * px.y));
    }
    n = clamp(n, max(P.c.z, 1u), P.a.z);
    // `tiny`: a plant of at most P.e.y points goes into a list of single points, one thread each,
    // instead of a 64-thread item of its own (most lanes of which would have nothing to do)
    if (n <= P.e.y && P.a.x == MODE_CS) {
        let tb = atomicAdd(&counters[5], n);
        if (tb + n > P.e.z) {
            atomicAdd(&counters[2], 1u);
            inst_n[i] = 0u;
            return;
        }
        inst_n[i] = n;
        atomicAdd(&counters[1], n);
        for (var j = 0u; j < n; j++) { tiny[tb + j] = (i << 3u) | j; }
        return;
    }
    let n_items = (n + 63u) / 64u;
    let base = atomicAdd(&counters[0], n_items);
    if (base + n_items > u32(P.d.w)) {
        atomicAdd(&counters[2], 1u);
        inst_n[i] = 0u;
        return;
    }
    inst_n[i] = n;
    atomicAdd(&counters[1], n);
    for (var t = 0u; t < n_items; t++) {
        items[base + t] = vec2u(i, t);
    }
}

//## args
@group(1) @binding(1) var<storage, read_write> counters: array<atomic<u32>, 8>;
@group(1) @binding(3) var<storage, read_write> args: array<u32, 12>;

@compute @workgroup_size(1)
fn args_main() {
    let n = min(atomicLoad(&counters[0]), u32(P.d.w));
    let x = min(n, 65535u);
    args[0] = max(x, 1u);
    args[1] = select(1u, (n + 65534u) / 65535u, n > 0u);
    args[2] = select(0u, 1u, n > 0u);
    // draw_indirect: vertices per point, points
    args[4] = select(4u, 1u, P.a.x == MODE_PT);
    args[5] = n * 64u;
    args[6] = 0u;
    args[7] = 0u;
    atomicStore(&counters[4], n);
    // the single points' dispatch: 64 a workgroup
    let t = min(atomicLoad(&counters[5]), P.e.z);
    atomicStore(&counters[6], t);
    let g = (t + 63u) / 64u;
    args[8] = max(min(g, 65535u), 1u);
    args[9] = select(1u, (g + 65534u) / 65535u, g > 0u);
    args[10] = select(0u, 1u, g > 0u);
}

//## rast
@group(1) @binding(0) var<storage, read> items: array<vec2u>;
@group(1) @binding(1) var<storage, read_write> counters: array<atomic<u32>, 8>;
@group(1) @binding(2) var<storage, read> inst_n: array<u32>;
@group(1) @binding(7) var<storage, read> tiny: array<u32>;
@group(1) @binding(4) var<storage, read_write> zbuf: array<atomic<u32>>;
@group(1) @binding(5) var<storage, read_write> ids: array<atomic<u32>>;

// One point: the pixels whose sample point its disc covers. `ident`: false = keep the nearest
// depth, true = write the point's number `id` where its depth is the nearest.
fn raster(plant: u32, idx: u32, id: u32, ident: bool) {
    let n = inst_n[plant];
    if (idx >= n) { return; }
    let p = splat_plant(plant);
    let o = place(p, idx, n);
    if (o.clip.w <= frame.cam_fwd.w) { return; }
    let c = to_screen(o.clip);
    var r = sqrt(o.area_px / PI);
    if (r > P.d.y) {
        r = P.d.y;
        if (!ident && idx % 64u == 0u) { atomicAdd(&counters[3], 1u); }
    }
    let x0 = max(i32(ceil(c.x - r - 0.5)), 0);
    let x1 = min(i32(floor(c.x + r - 0.5)), i32(frame.size.x) - 1);
    let y0 = max(i32(ceil(c.y - r - 0.5)), 0);
    let y1 = min(i32(floor(c.y + r - 0.5)), i32(frame.size.y) - 1);
    let zb = bitcast<u32>(o.depth);
    let w = u32(frame.size.x);
    for (var y = y0; y <= y1; y++) {
        let dy = f32(y) + 0.5 - c.y;
        for (var x = x0; x <= x1; x++) {
            let dx = f32(x) + 0.5 - c.x;
            if (dx * dx + dy * dy > r * r) { continue; }
            let pix = u32(y) * w + u32(x);
            if (ident) {
                if (atomicLoad(&zbuf[pix]) == zb) { atomicMax(&ids[pix], id); }
            } else {
                atomicMax(&zbuf[pix], zb);
            }
        }
    }
}

fn raster_item(wg: vec3u, lane: u32, ident: bool) {
    let item_i = wg.x + wg.y * 65535u;
    if (item_i >= atomicLoad(&counters[4])) { return; }
    let it = items[item_i];
    raster(it.x, it.y * 64u + lane, item_i * 64u + lane + 1u, ident);
}

// single points: id = 2^31 + their place in the list
fn raster_tiny(wg: vec3u, lane: u32, ident: bool) {
    let e = (wg.x + wg.y * 65535u) * 64u + lane;
    if (e >= atomicLoad(&counters[6])) { return; }
    let t = tiny[e];
    raster(t >> 3u, t & 7u, 0x80000000u | e, ident);
}

@compute @workgroup_size(64)
fn depth(@builtin(workgroup_id) wg: vec3u, @builtin(local_invocation_index) lane: u32) {
    raster_item(wg, lane, false);
}

@compute @workgroup_size(64)
fn ident(@builtin(workgroup_id) wg: vec3u, @builtin(local_invocation_index) lane: u32) {
    raster_item(wg, lane, true);
}

@compute @workgroup_size(64)
fn depth_tiny(@builtin(workgroup_id) wg: vec3u, @builtin(local_invocation_index) lane: u32) {
    raster_tiny(wg, lane, false);
}

@compute @workgroup_size(64)
fn ident_tiny(@builtin(workgroup_id) wg: vec3u, @builtin(local_invocation_index) lane: u32) {
    raster_tiny(wg, lane, true);
}

//## resolve
@group(1) @binding(0) var<storage, read> items: array<vec2u>;
@group(1) @binding(7) var<storage, read> tiny: array<u32>;
@group(1) @binding(2) var<storage, read> inst_n: array<u32>;
@group(1) @binding(4) var<storage, read> zbuf: array<u32>;
@group(1) @binding(5) var<storage, read> ids: array<u32>;

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
}

struct Out {
    @location(0) colour: vec4f,
    @builtin(frag_depth) depth: f32,
}

@fragment
fn fs_resolve(@builtin(position) pos: vec4f) -> Out {
    let pix = u32(pos.y) * u32(frame.size.x) + u32(pos.x);
    let id = ids[pix];
    if (id == 0u) { discard; }
    var plant: u32;
    var idx: u32;
    if ((id & 0x80000000u) != 0u) {
        let t = tiny[id & 0x7FFFFFFFu];
        plant = t >> 3u;
        idx = t & 7u;
    } else {
        let it = items[(id - 1u) / 64u];
        plant = it.x;
        idx = it.y * 64u + (id - 1u) % 64u;
    }
    let p = splat_plant(plant);
    let o = place(p, idx, inst_n[plant]);
    var out: Out;
    out.colour = vec4f(shade_point(p, o), 1.0);
    out.depth = bitcast<f32>(zbuf[pix]);
    return out;
}

//## draw
@group(1) @binding(0) var<storage, read> items: array<vec2u>;
@group(1) @binding(2) var<storage, read> inst_n: array<u32>;
@group(1) @binding(6) var<storage, read> sorted: array<u32>;

struct VOut {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(flat) centre: vec2f, // pixels
    @location(1) @interpolate(flat) size: vec2f,   // x disc radius or gaussian sigma (px), y view depth
    @location(2) @interpolate(flat) colour: vec3f,
    @location(3) @interpolate(flat) id: u32,
    @location(4) @interpolate(flat) depth: f32,
}

fn cull_out() -> VOut {
    var v: VOut;
    v.clip = vec4f(2.0, 2.0, 2.0, 1.0);
    return v;
}

fn make(plant: u32, idx: u32, corner: vec2f, id: u32) -> VOut {
    let n = inst_n[plant];
    if (idx >= n) { return cull_out(); }
    let p = splat_plant(plant);
    let o = place(p, idx, n);
    if (o.clip.w <= frame.cam_fwd.w) { return cull_out(); }
    var v: VOut;
    var half: f32;
    if (P.a.x == MODE_QUAD || P.a.x == MODE_PT) {
        v.size.x = sqrt(o.area_px / PI);
        half = v.size.x;
    } else {
        // a gaussian of peak opacity o whose integral is the point's area
        v.size.x = sqrt(o.area_px / (2.0 * PI * P.d.x));
        half = 3.0 * v.size.x;
    }
    v.size.y = dot(o.world, frame.cam_fwd.xyz);
    v.centre = to_screen(o.clip);
    v.clip = o.clip;
    if (P.a.x != MODE_PT) {
        v.clip = vec4f(o.clip.xy + corner * half * 2.0 * frame.size.zw * o.clip.w, o.clip.zw);
    }
    v.colour = shade_point(p, o);
    v.id = id;
    v.depth = o.depth;
    return v;
}

@vertex
fn vs_items(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
    let it = items[ii / 64u];
    let corner = vec2f(f32(vi & 1u), f32(vi >> 1u)) * 2.0 - 1.0;
    return make(it.x, it.y * 64u + ii % 64u, corner, ii + 1u);
}

@vertex
fn vs_sorted(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
    let s = sorted[ii];
    let corner = vec2f(f32(vi & 1u), f32(vi >> 1u)) * 2.0 - 1.0;
    return make(s >> 21u, s & 0x1FFFFFu, corner, ii + 1u);
}

struct DOut {
    @location(0) colour: vec4f,
    @builtin(frag_depth) depth: f32,
}

fn pixel_rnd(pos: vec2f, id: u32) -> f32 {
    return rnd01(hash2(vec2u(pos)) ^ pcg((frame.counters.x + P.e.x) * 7919u + id * 104729u));
}

@fragment
fn fs_disc(v: VOut) -> DOut {
    let d = v.clip.xy - v.centre;
    if (dot(d, d) > v.size.x * v.size.x) { discard; }
    return DOut(vec4f(v.colour, 1.0), v.depth);
}

@fragment
fn fs_point(v: VOut) -> DOut {
    // one pixel: covered with probability = the point's area in pixels
    let a = PI * v.size.x * v.size.x;
    if (pixel_rnd(v.clip.xy, v.id) >= a) { discard; }
    return DOut(vec4f(v.colour, 1.0), v.depth);
}

fn gauss_alpha(v: VOut) -> f32 {
    let d = v.clip.xy - v.centre;
    return P.d.x * exp(-dot(d, d) / (2.0 * v.size.x * v.size.x));
}

@fragment
fn fs_gauss(v: VOut) -> DOut {
    let a = gauss_alpha(v);
    var u: f32;
    if (P.a.x == MODE_HASH) {
        // hashed alpha: the threshold is fixed to the splat's own surface (cells of a pixel),
        // moved on by the golden ratio every frame
        let cell = vec2u(vec2i(floor(v.clip.xy - v.centre) + 4096.0));
        u = fract(rnd01(hash2(cell) ^ pcg(v.id * 104729u)) + f32((frame.counters.x + P.e.x)) * 0.618034);
    } else {
        u = pixel_rnd(v.clip.xy, v.id);
    }
    if (u >= a) { discard; }
    return DOut(vec4f(v.colour, 1.0), v.depth);
}

struct WbOut {
    @location(0) accum: vec4f,
    @location(1) reveal: vec4f,
}

@fragment
fn fs_wb(v: VOut) -> WbOut {
    let a = gauss_alpha(v);
    if (a < 1.0 / 255.0) { discard; }
    // McGuire and Bavoil 2013, eq. 9
    let w = a * clamp(0.03 / (1e-5 + pow(v.size.y / 200.0, 4.0)), 1e-2, 3e3);
    return WbOut(vec4f(v.colour * a, a) * w, vec4f(a));
}

@fragment
fn fs_sort(v: VOut) -> @location(0) vec4f {
    let a = gauss_alpha(v);
    if (a < 1.0 / 255.0) { discard; }
    return vec4f(v.colour * a, a);
}

//## wbcomp
@group(1) @binding(0) var wb_accum: texture_2d<f32>;
@group(1) @binding(1) var wb_reveal: texture_2d<f32>;

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_wbcomp(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2i(pos.xy);
    let acc = textureLoad(wb_accum, p, 0);
    let reveal = textureLoad(wb_reveal, p, 0).r;
    if (reveal >= 0.9999) { discard; }
    // blended over the frame with alpha = 1 - reveal
    return vec4f(acc.rgb / max(acc.a, 1e-5), 1.0 - reveal);
}
