// Technique "march": the mean of the frames drawn since the camera stopped (tm_march.rs). The
// desktop accumulates in the same way while its camera is still; a reference picture is the mean
// of its frames.
@group(0) @binding(0) var acc_new: texture_2d<f32>;
@group(0) @binding(1) var acc_old: texture_2d<f32>;
struct AccParams { weight: vec4f }
@group(0) @binding(2) var<uniform> acc: AccParams;

@vertex
fn vs_screen(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    return vec4f(f32(vi & 1u) * 4.0 - 1.0, f32(vi >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}
// The mean of the frames drawn since the camera stopped.
@fragment
fn fs_accumulate(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let now = textureLoad(acc_new, vec2i(p.xy), 0);
    let before = textureLoad(acc_old, vec2i(p.xy), 0);
    return mix(before, now, acc.weight.x);
}
@fragment
fn fs_copy(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return textureLoad(acc_new, vec2i(p.xy), 0);
}
