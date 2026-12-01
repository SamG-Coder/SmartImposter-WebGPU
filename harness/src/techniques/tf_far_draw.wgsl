// The far field's render passes (tf_far.rs). tf_far_core.wgsl is in front of this file.
//
// - the resolve: one full-screen pass that turns the rasteriser's buffers into colour and depth
//   in the frame's targets (a visibility buffer: each pixel lights the one tree that won it);
// - the controls: the same points drawn by the hardware, as a point list and as one-pixel quads;
// - the stand-in for the nearer band: every plant larger than the handover size as a quad that
//   runs this file's own sample test per pixel. Another session builds the real march; this is
//   here so that a capture is a whole picture and the handover can be looked at.

struct PassU {
    mode: u32,  // resolve: 0 the buffer holds trees, 1 colours, 2 packed depth + index
    a: u32,
    b: u32,
    c: u32,
}

@group(1) @binding(0) var<uniform> pass_u: PassU;
@group(1) @binding(1) var<storage, read> depthbuf: array<u32>;
@group(1) @binding(2) var<storage, read> ids: array<u32>;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return vec4f(p, 0.0, 1.0);
}

struct Lit {
    @location(0) colour: vec4f,
    @builtin(frag_depth) depth: f32,
}

@fragment
fn fs_resolve(@builtin(position) pos: vec4f) -> Lit {
    let p = vec2i(pos.xy);
    let i = u32(p.y) * u32(frame.size.x) + u32(p.x);
    let id = ids[i];
    var out: Lit;
    if (id == 0u) {
        if (MASK) {
            out.colour = vec4f(0.0, 0.0, 0.0, 1.0);
            out.depth = 0.0;
            return out;
        }
        discard;
    }
    if (pass_u.mode == 1u) {
        out.colour = vec4f(unpack_rgb9e5(id), 1.0);
        out.depth = bitcast<f32>(depthbuf[i]);
        return out;
    }
    var key = id - 1u;
    if (pass_u.mode == 2u) { key = id & 0xFFFFFFu; }
    var t: Tree;
    var v: TreeView;
    if (ID_GLOBAL) {
        t = load_record(0u, key);
        v = tree_view(t, 0u, 1u, false);
    } else {
        let tile = key >> TILE_RANK_BITS;
        let rank = key & TILE_RANK_MASK;
        let ti = tiles[tile];
        t = load_record(tile, ti.base + rank);
        v = tree_view(t, rank, ti.count, true);
    }
    let hit = eval_sample(v, p, key);
    out.colour = vec4f(colour_of(t, v, hit), 1.0);
    if (MASK) { out.colour = vec4f(1.0); }
    out.depth = bitcast<f32>(depthbuf[i]);
    if (pass_u.mode == 2u) { out.depth = hit.depth; }
    return out;
}

// ------------------------------------------------------------------------- hardware controls

struct HwOut {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(flat) key: u32,
}

// Record `key` as one pixel: `corner` in [-1, 1]^2 spans the pixel its centre falls in.
fn hw_vertex(key: u32, corner: vec2f) -> HwOut {
    var o: HwOut;
    o.key = key;
    let t = load_record(0u, key);
    let v = tree_view(t, 0u, 1u, false);
    if (!v.ok) {
        o.clip = vec4f(2.0, 2.0, 2.0, 1.0);
        return o;
    }
    let c = (floor(v.c_px) + 0.5 + corner * 0.5) * frame.size.zw;
    o.clip = vec4f(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, v.zc.x / v.zc.y, 1.0);
    return o;
}

@vertex
fn vs_point(@builtin(vertex_index) vi: u32) -> HwOut {
    return hw_vertex(vi, vec2f(0.0));
}

@vertex
fn vs_quad(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> HwOut {
    return hw_vertex(ii, vec2f(f32(vi & 1u), f32(vi >> 1u)) * 2.0 - 1.0);
}

@fragment
fn fs_hw(in: HwOut) -> @location(0) vec4f {
    let t = load_record(0u, in.key);
    let v = tree_view(t, 0u, 1u, false);
    let hit = eval_sample(v, vec2i(in.clip.xy), in.key);
    return vec4f(colour_of(t, v, hit), 1.0);
}

// ------------------------------------------------------------------- the nearer band's stand-in

struct MidOut {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(flat) pos: vec3f,
    @location(1) @interpolate(flat) scale_yaw: vec2f,
    @location(2) @interpolate(flat) ids: vec2u,
}

fn mid_tree(pos: vec3f, scale: f32, yaw: f32, data: u32) -> Tree {
    var t: Tree;
    t.pos = pos;
    t.scale = scale;
    t.yaw = yaw;
    t.vid = data & 0xFFu;
    t.seed = (data >> 8u) & 0x1FFFu;
    return t;
}

@vertex
fn vs_mid(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32, @location(0) pos: vec3f, @location(1) scale: f32, @location(2) yaw: f32, @location(3) data: u32) -> MidOut {
    var o: MidOut;
    o.pos = pos;
    o.scale_yaw = vec2f(scale, yaw);
    o.ids = vec2u(data, ii);
    let t = mid_tree(pos, scale, yaw, data);
    let v = tree_view(t, 0u, 1u, false);
    var gone = !v.ok;
    let info = variants[t.vid];
    if (info.res.w > 0.5) {
        // the far field has this tree while it is small: judged by the scale its record holds
        let wq = 2.0 * info.frame.x * far_scale(scale) / (v.dist * frame.cam_up.w);
        if (in_far_field(wq, t.seed)) { gone = true; }
    }
    if (gone) {
        o.clip = vec4f(2.0, 2.0, 2.0, 1.0);
        return o;
    }
    let corner = vec2f(f32(vi & 1u), f32(vi >> 1u)) * 2.0 - 1.0;
    var clip = frame.view_proj * vec4f(v.rel + v.rw * corner.x + v.uw * corner.y, 1.0);
    // (the hardware samples pixel centres; move the quad so that they see what this frame's
    // sample points see)
    let shift = (vec2f(0.5) - far.jitter.xy) * frame.size.zw * 2.0;
    clip = vec4f(clip.x + shift.x * clip.w, clip.y - shift.y * clip.w, clip.z, clip.w);
    o.clip = clip;
    return o;
}

@fragment
fn fs_mid(in: MidOut) -> Lit {
    let t = mid_tree(in.pos, in.scale_yaw.x, in.scale_yaw.y, in.ids.x);
    let v = tree_view(t, 0u, 1u, false);
    let hit = eval_sample(v, vec2i(in.clip.xy), in.ids.y);
    if (!hit.ok || hit.depth <= 0.0 || hit.depth >= 1.0) { discard; }
    var out: Lit;
    out.colour = vec4f(colour_of(t, v, hit), 1.0);
    out.depth = hit.depth;
    return out;
}
