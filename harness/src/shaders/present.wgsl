// The end of every frame: the HDR target exposed and tonemapped (common.wgsl display) to the
// screen and to the LDR target a capture reads back.

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var hdr: texture_2d<f32>;

struct PresentOut {
    @location(0) screen: vec4f,
    @location(1) ldr: vec4f,
}

@vertex
fn vs_present(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return vec4f(p, 0.0, 1.0);
}

@fragment
fn fs_present(@builtin(position) pos: vec4f) -> PresentOut {
    let c = vec4f(display(frame, textureLoad(hdr, vec2i(pos.xy), 0).rgb), 1.0);
    return PresentOut(c, c);
}
