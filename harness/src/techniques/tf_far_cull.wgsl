// The far field's tile culling on the GPU (tf_far.rs). tf_far_core.wgsl is in front of this
// file. One thread per tile: the tile's box against the frustum, against the far field's nearest
// distance, against the terrain's depth pyramid, and how long a prefix of the tile's order the
// thinning needs; what is left is appended, 64 records an item, to the rasteriser's item list
// with an atomic counter, and the rasteriser's indirect dispatch is sized to match.

@group(1) @binding(0) var<storage, read_write> out_items: array<u32>;
@group(1) @binding(1) var<storage, read_write> out_count: array<atomic<u32>>;
@group(1) @binding(2) var<storage, read_write> out_args: array<atomic<u32>>;
@group(1) @binding(3) var pyramid: texture_2d<f32>;

// How many of a tile's records, in its order, thinning can need when the nearest of them is
// `dmin` away (tf_far_core.wgsl thin_keep).
fn prefix_count(dmin: f32, ti: TileInfo) -> u32 {
    let d = max(dmin, 1.0);
    let L = thin_levels(d, ti.wmax / (d * frame.cam_up.w));
    if (THIN == 2u) { return u32(ceil(f32(ti.count) * exp2(-2.0 * floor(L)))); }
    let u = exp2(-2.0 * L);
    let t = min(far.thin.z, (1.0 - u) / max(u, 1e-6));
    return u32(ceil(f32(ti.count) * min(u * (1.0 + t), 1.0))) + 1u;
}

// Is the box behind the terrain? Its screen rectangle is looked up in the pyramid of farthest
// depths at the level where it spans at most two texels; hidden if its nearest point is farther
// than everything there.
fn occluded(lo: vec3f, hi: vec3f) -> bool {
    var zmax = 0.0;
    var mn = vec2f(1e9);
    var mx = vec2f(-1e9);
    for (var k = 0u; k < 8u; k++) {
        let c = vec3f(select(lo.x, hi.x, (k & 1u) != 0u), select(lo.y, hi.y, (k & 2u) != 0u), select(lo.z, hi.z, (k & 4u) != 0u));
        let cl = frame.view_proj * vec4f(c - frame.cam_pos.xyz, 1.0);
        if (cl.w <= 0.5) { return false; }
        let n = cl.xyz / cl.w;
        let uv = vec2f(n.x * 0.5 + 0.5, 0.5 - n.y * 0.5);
        mn = min(mn, uv);
        mx = max(mx, uv);
        zmax = max(zmax, n.z);
    }
    let dims = vec2f(textureDimensions(pyramid, 0));
    let a = clamp(mn, vec2f(0.0), vec2f(1.0)) * dims;
    let b = clamp(mx, vec2f(0.0), vec2f(1.0)) * dims;
    let ext = max(b.x - a.x, b.y - a.y);
    let level = clamp(i32(ceil(log2(max(ext, 1.0)))), 0, i32(textureNumLevels(pyramid)) - 1);
    let ld = vec2i(textureDimensions(pyramid, level));
    let p0 = clamp(vec2i(a) >> vec2u(u32(level)), vec2i(0), ld - 1);
    let p1 = clamp(vec2i(b) >> vec2u(u32(level)), vec2i(0), ld - 1);
    if (p1.x - p0.x > 1 || p1.y - p0.y > 1) { return false; }
    let occ = min(min(textureLoad(pyramid, p0, level).r, textureLoad(pyramid, vec2i(p1.x, p0.y), level).r),
                  min(textureLoad(pyramid, vec2i(p0.x, p1.y), level).r, textureLoad(pyramid, p1, level).r));
    return zmax < occ;
}

@compute @workgroup_size(64)
fn cs_cull(@builtin(global_invocation_id) gid: vec3u) {
    let tile = gid.x;
    if (tile >= far.misc.z) { return; }
    let ti = tiles[tile];
    if (ti.count == 0u) { return; }
    let side = u32(far.grid.z);
    let corner = far.grid.y + vec2f(f32(tile % side), f32(tile / side)) * far.grid.x;
    // (crowns reach over the tile's edge)
    let lo = vec3f(corner.x - ti.wmax, ti.lo, corner.y - ti.wmax);
    let hi = vec3f(corner.x + far.grid.x + ti.wmax, ti.hi, corner.y + far.grid.x + ti.wmax);
    for (var k = 0; k < 5; k++) {
        let pl = far.planes[k];
        let fp = select(lo, hi, pl.xyz >= vec3f(0.0));
        if (dot(pl.xyz, fp) + pl.w < 0.0) { return; }
    }
    let cam = frame.cam_pos.xyz;
    let dmin = distance(cam, clamp(cam, lo, hi));
    let dmax = distance(cam, select(lo, hi, abs(hi - cam) > abs(lo - cam)));
    if (!ALL && dmax < ti.far_min) { return; }
    var n = ti.count;
    if (THIN != 0u) { n = min(n, prefix_count(dmin, ti)); }
    if (HIZ && occluded(lo, hi)) { return; }
    let chunks = (n + 63u) / 64u;
    let start = atomicAdd(&out_count[0], chunks);
    for (var c = 0u; c < chunks; c++) {
        out_items[start + c] = tile | (c << 16u);
    }
    atomicMax(&out_args[1], (start + chunks + 255u) / 256u);
}
