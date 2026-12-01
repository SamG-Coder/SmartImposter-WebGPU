// Small full-screen passes of the far field (tf_far.rs); nothing in front of this file.
// - the terrain's depth pyramid: each level the farthest (smallest, reverse Z) depth of the
//   texels under it;
// - a copy of a texture, for averaging frames while the camera stands still.

@group(0) @binding(0) var src_depth: texture_depth_2d;
@group(0) @binding(1) var src: texture_2d<f32>;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return vec4f(p, 0.0, 1.0);
}

@fragment
fn fs_pyramid_first(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let d = vec2i(pos.xy) * 2;
    let lim = vec2i(textureDimensions(src_depth)) - 1;
    var m = 1.0;
    for (var y = 0; y < 2; y++) {
        for (var x = 0; x < 2; x++) {
            m = min(m, textureLoad(src_depth, min(d + vec2i(x, y), lim), 0));
        }
    }
    return vec4f(m);
}

@fragment
fn fs_pyramid_next(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    // (three texels a side: a level of odd size has one more than twice the next)
    let d = vec2i(pos.xy) * 2;
    let lim = vec2i(textureDimensions(src)) - 1;
    var m = 1.0;
    for (var y = 0; y < 3; y++) {
        for (var x = 0; x < 3; x++) {
            m = min(m, textureLoad(src, min(d + vec2i(x, y), lim), 0).r);
        }
    }
    return vec4f(m);
}

@fragment
fn fs_copy(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return vec4f(textureLoad(src, vec2i(pos.xy), 0).rgb, 1.0);
}
