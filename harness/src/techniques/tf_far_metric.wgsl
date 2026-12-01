// How much the far field's picture changes from frame to frame (tf_far.rs, `metric:1`; not
// part of any timed run). shaders/common.wgsl is in front of this file.
//
// Every pixel's displayed luminance is compared with last frame's at the place the same point
// of the scene was then (reprojected with this frame's depth and last frame's camera, read
// bilinearly), and the absolute differences are summed per row: over the pixels the far field
// drew in both frames, and over all pixels. With a still camera this is the picture's noise in
// time; along the camera path it is flicker on top of what the motion itself changes, so it
// compares techniques flown along the same path.

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var hdr: texture_2d<f32>;
@group(0) @binding(2) var<storage, read> depthbuf: array<u32>;
@group(0) @binding(3) var<storage, read> ids: array<u32>;
@group(0) @binding(4) var prev: texture_2d<f32>;
@group(0) @binding(5) var lin: sampler;
@group(0) @binding(6) var next: texture_storage_2d<rgba16float, write>;
@group(0) @binding(7) var<storage, read_write> sums: array<atomic<u32>>;

@compute @workgroup_size(8, 8)
fn cs_metric(@builtin(global_invocation_id) gid: vec3u) {
    let size = vec2u(frame.size.xy);
    if (any(gid.xy >= size)) { return; }
    let p = vec2i(gid.xy);
    let i = gid.y * size.x + gid.x;
    let lum = dot(display(frame, textureLoad(hdr, p, 0).rgb), vec3f(0.2126, 0.7152, 0.0722));
    let is_far = ids[i] != 0u;
    textureStore(next, p, vec4f(lum, select(0.0, 1.0, is_far), 0.0, 1.0));
    let depth = bitcast<f32>(depthbuf[i]);
    if (depth <= 0.0) { return; }
    let ndc = (vec2f(gid.xy) + 0.5) * frame.size.zw * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    let t = frame.cam_pos.w;
    let dir = frame.cam_fwd.xyz + frame.cam_right.xyz * (ndc.x * t * frame.cam_right.w) + frame.cam_up.xyz * (ndc.y * t);
    let world = dir * (frame.cam_fwd.w / depth) + frame.cam_pos.xyz;
    let pc = frame.prev_view_proj * vec4f(world - frame.prev_cam_pos.xyz, 1.0);
    if (pc.w <= 0.0) { return; }
    let uv = vec2f(pc.x / pc.w * 0.5 + 0.5, 0.5 - pc.y / pc.w * 0.5);
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { return; }
    let old = textureSampleLevel(prev, lin, uv, 0.0);
    let d = u32(abs(lum - old.r) * 65535.0);
    let row = gid.y * 4u;
    atomicAdd(&sums[row + 2u], d);
    atomicAdd(&sums[row + 3u], 1u);
    if (is_far && old.g > 0.5) {
        atomicAdd(&sums[row], d);
        atomicAdd(&sums[row + 1u], 1u);
    }
}
