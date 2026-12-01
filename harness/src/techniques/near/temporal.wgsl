// The temporal pass (near/temporal.rs): the desktop's taa.comp in WGSL, at the picture's own
// resolution, with one change: a still camera's picture becomes exactly the plain average of
// its frames.
//
// Moving (the camera is not where it was last frame): the surface under the pixel is found in
// last frame's picture from the depth buffer and last frame's view matrix, that history is
// checked against the distance stored with it, clipped to the spread of this frame's 3 x 3
// neighbourhood (in tonemapped YCoCg, 1.25 standard deviations), and blended 9 : 1 with this
// frame. A pixel with no valid history shows this frame alone.
//
// Still: `mean` holds the plain running average of the frames drawn since the camera stopped,
// in 32-bit floats, with nothing clipped and nothing reprojected. The picture shown fades from
// the moving history to that average over the first `fade.y` frames (so stopping does not pop),
// and from then on the picture IS the average.

struct Temporal {
    inv_view_proj: mat4x4f,   // clip -> (world - camera), this frame, without the jitter
    prev_view_proj: mat4x4f,  // (world - last frame's camera) -> clip, without the jitter
    cam_delta: vec4f,         // camera - last frame's camera
    params: vec4f,            // x frames the camera has stood still, y 1 = there is no history, z this frame's weight when moving, w clip width (standard deviations; 0 = no clip)
    fade: vec4f,              // x the history's weight in frames when the camera stops, y frames it fades over
    size: vec4f,              // xy pixels, zw one over them
}

@group(0) @binding(0) var<uniform> u: Temporal;
@group(0) @binding(1) var cur_tex: texture_2d<f32>;
@group(0) @binding(2) var depth_tex: texture_depth_2d;
@group(0) @binding(3) var hist_tex: texture_2d<f32>;   // rgb the picture so far, a the distance of what it shows
@group(0) @binding(4) var mean_tex: texture_2d<f32>;   // rgb the plain average of the still frames

struct Out {
    @location(0) color: vec4f,
    @location(1) hist: vec4f,
    @location(2) mean: vec4f,
}

const MAX_DIST: f32 = 60000.0; // (a distance a 16-bit float holds)

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return vec4f(p, 0.0, 1.0);
}

fn tm(c: vec3f) -> vec3f { return c / (1.0 + max(c.r, max(c.g, c.b))); }
fn itm(c: vec3f) -> vec3f { return c / max(1.0 - max(c.r, max(c.g, c.b)), 1e-4); }
fn to_y(c: vec3f) -> vec3f { return vec3f(0.25 * c.r + 0.5 * c.g + 0.25 * c.b, 0.5 * c.r - 0.5 * c.b, -0.25 * c.r + 0.5 * c.g - 0.25 * c.b); }
fn from_y(c: vec3f) -> vec3f { return vec3f(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z); }

fn hist_at(q: vec2i) -> vec3f {
    let size = vec2i(u.size.xy);
    return tm(textureLoad(hist_tex, clamp(q, vec2i(0), size - 1), 0).rgb);
}

fn history_catmull_rom(pos: vec2f) -> vec3f {
    let s = pos - 0.5;
    let i = floor(s);
    let f = s - i;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let wx = array<f32, 4>(w0.x, w1.x, w2.x, w3.x);
    let wy = array<f32, 4>(w0.y, w1.y, w2.y, w3.y);
    var sum = vec3f(0.0);
    let base = vec2i(i) - 1;
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            sum += hist_at(base + vec2i(x, y)) * (wx[x] * wy[y]);
        }
    }
    return max(sum, vec3f(0.0));
}

fn clip_to_box(bmin: vec3f, bmax: vec3f, h: vec3f) -> vec3f {
    let c = 0.5 * (bmax + bmin);
    let e = 0.5 * (bmax - bmin) + 1e-5;
    let v = h - c;
    let a = abs(v / e);
    let m = max(a.x, max(a.y, a.z));
    return select(h, c + v / m, m > 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> Out {
    let p = vec2i(pos.xy);
    let size = vec2i(u.size.xy);
    let cur = textureLoad(cur_tex, p, 0).rgb;
    let z = textureLoad(depth_tex, p, 0);
    let ndc = vec2f(pos.x * u.size.z * 2.0 - 1.0, 1.0 - pos.y * u.size.w * 2.0);
    let h4 = u.inv_view_proj * vec4f(ndc, z, 1.0);
    let sky = z <= 0.0;
    let dir = normalize(h4.xyz);
    var t = MAX_DIST;
    if (!sky) { t = min(length(h4.xyz / h4.w), MAX_DIST); }
    let still = u.params.x;

    if (u.params.y > 0.5) {
        return Out(vec4f(cur, 1.0), vec4f(cur, t), vec4f(cur, 1.0));
    }
    if (still > 0.5) {
        let n = still;
        let m_prev = textureLoad(mean_tex, p, 0).rgb;
        let m = m_prev + (cur - m_prev) / (n + 1.0);
        let d_prev = textureLoad(hist_tex, p, 0).rgb;
        let w_prev = u.fade.x * max(0.0, 1.0 - (n - 1.0) / u.fade.y);
        let w = u.fade.x * max(0.0, 1.0 - n / u.fade.y);
        var d = m;
        if (w > 0.0 && w_prev > 0.0) {
            // what was shown last frame was (w_prev h0 + n m_prev) / (w_prev + n): take h0, the
            // history the camera stopped with, back out of it and give it its smaller weight
            let h0 = max((d_prev * (w_prev + n) - n * m_prev) / w_prev, vec3f(0.0));
            d = (w * h0 + (n + 1.0) * m) / (w + n + 1.0);
        }
        return Out(vec4f(d, 1.0), vec4f(d, t), vec4f(m, 1.0));
    }

    // ---- moving: where was this surface last frame?
    var v = dir;
    var w4 = 0.0;
    var expected = MAX_DIST;
    if (!sky) {
        v = dir * t + u.cam_delta.xyz;
        w4 = 1.0;
        expected = min(length(v), MAX_DIST);
    }
    let pc = u.prev_view_proj * vec4f(v, w4);
    let pndc = pc.xy / pc.w;
    let ppos = vec2f(pndc.x * 0.5 + 0.5, 0.5 - pndc.y * 0.5) * u.size.xy;
    var valid = pc.w > 1e-3 && all(ppos >= vec2f(0.0)) && all(ppos < u.size.xy);
    if (valid) {
        let q = vec2i(floor(ppos - 0.5));
        var matched = false;
        for (var k = 0; k < 4; k++) {
            let hd = textureLoad(hist_tex, clamp(q + vec2i(k & 1, k >> 1), vec2i(0), size - 1), 0).a;
            matched = matched || abs(hd - expected) <= 0.08 * expected + 0.05;
        }
        valid = matched;
    }

    var m1 = vec3f(0.0);
    var m2 = vec3f(0.0);
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let c = to_y(tm(textureLoad(cur_tex, clamp(p + vec2i(dx, dy), vec2i(0), size - 1), 0).rgb));
            m1 += c;
            m2 += c * c;
        }
    }
    let mean = m1 / 9.0;
    let sigma = sqrt(max(m2 / 9.0 - mean * mean, vec3f(0.0)));
    let cur_y = to_y(tm(cur));
    var out_y = cur_y;
    if (valid) {
        var hist_y = to_y(history_catmull_rom(ppos));
        if (u.params.w > 0.0) { hist_y = clip_to_box(mean - u.params.w * sigma, mean + u.params.w * sigma, hist_y); }
        out_y = mix(hist_y, cur_y, u.params.z);
    }
    let d = itm(max(from_y(out_y), vec3f(0.0)));
    return Out(vec4f(d, 1.0), vec4f(d, t), vec4f(cur, 1.0));
}
