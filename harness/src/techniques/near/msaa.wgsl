// The `near` technique's multisampled mesh pass (leaf mode: alpha to coverage) needs what is in
// the frame so far, the sky and the terrain, in its multisampled targets, and its depth back in
// the frame's own depth afterwards: two full-screen passes.

@group(0) @binding(0) var src_color: texture_2d<f32>;
@group(0) @binding(1) var src_depth: texture_depth_2d;
@group(0) @binding(2) var src_depth_ms: texture_depth_multisampled_2d;

struct BlitOut {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
}

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return vec4f(p, 0.0, 1.0);
}

@fragment
fn fs_to_ms(@builtin(position) pos: vec4f) -> BlitOut {
    let p = vec2i(pos.xy);
    return BlitOut(textureLoad(src_color, p, 0), textureLoad(src_depth, p, 0));
}

@fragment
fn fs_depth_from_ms(@builtin(position) pos: vec4f) -> @builtin(frag_depth) f32 {
    let p = vec2i(pos.xy);
    // (reverse Z: the nearest sample is the largest)
    return max(max(textureLoad(src_depth_ms, p, 0), textureLoad(src_depth_ms, p, 1)), max(textureLoad(src_depth_ms, p, 2), textureLoad(src_depth_ms, p, 3)));
}
