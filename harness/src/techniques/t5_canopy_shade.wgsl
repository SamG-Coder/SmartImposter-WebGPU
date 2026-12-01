// Technique "canopy", pass 2: every pixel is lit once, with its shadow.
//
// A full-screen pass over the frame's depth and pass 1's G-buffer. A pixel is sky (left as the
// harness drew it), a drawn plant (lit as the desktop lights an impostor texel, common.wgsl
// shade_plant, with the sun's visibility from the canopy height map), or ground. The ground is
// the harness's own ground (env.wgsl, reproduced here from the same data) with three things
// changed: its sun shadow comes from the canopy height map, its sky light from the canopy's gap
// fraction, and where trees have been left out by thinning it shows the forest that a pixel
// would hold: the geometric-optical mixture of sunlit crown, shaded crown, sunlit ground and
// shaded ground (canopy_go.wgsl), with the crowns' colour from the table measured off the atlases.

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> cu: CanopyU;
@group(0) @binding(2) var depth_tex: texture_depth_2d;
@group(0) @binding(3) var g_albedo: texture_2d<f32>;
@group(0) @binding(4) var g_normal: texture_2d<f32>;
@group(0) @binding(5) var g_hit: texture_2d<f32>;
@group(0) @binding(6) var height_map: texture_2d<f32>;   // r ground - base, g canopy top over ground, b canopy bottom over ground, a extinction (1/m); coarser levels: r max ground, g max top over it
@group(0) @binding(7) var hazel_map: texture_2d<f32>;    // the same for plants with a draw distance, one level
@group(0) @binding(8) var dens0: texture_2d<f32>;        // r a_top, g a_side per m^2 of ground, b crown centre height, a crown half height (m)
@group(0) @binding(9) var dens1: texture_2d<f32>;        // shares of the cover by tree variant (slots 0..3; the rest is slot 4)
@group(0) @binding(10) var far_mask: texture_2d<f32>;
@group(0) @binding(11) var terrain_nrm: texture_2d<f32>; // per terrain vertex: normal, nearness of water
@group(0) @binding(12) var terrain_water: texture_2d<f32>; // per terrain vertex: water depth
@group(0) @binding(13) var<storage, read> grid_xs: array<f32>;
@group(0) @binding(14) var<storage, read> tables: array<vec4f>;
@group(0) @binding(15) var lin: sampler;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0, 0.0, 1.0);
}

// ------------------------------------------------------------------ the terrain, as env.wgsl has it

struct Cell { k: i32, f: f32 }
fn grid_cell(v: f32) -> Cell {
    let n = i32(arrayLength(&grid_xs));
    var lo = 0;
    var hi = n - 1;
    for (var i = 0; i < 13; i++) {
        let mid = (lo + hi) / 2;
        if (grid_xs[mid] <= v) { lo = mid; } else { hi = mid; }
    }
    let k = clamp(lo, 0, n - 2);
    return Cell(k, clamp((v - grid_xs[k]) / (grid_xs[k + 1] - grid_xs[k]), 0.0, 1.0));
}

struct Ground { nrm: vec3f, bank: f32, water: f32 }
// The terrain mesh's interpolated vertex data at (x, z): two triangles per cell, split along
// the diagonal from (i + 1, j) to (i, j + 1).
fn ground_at(xz: vec2f) -> Ground {
    let cx = grid_cell(xz.x);
    let cz = grid_cell(xz.y);
    let c = vec2i(cx.k, cz.k);
    let a = textureLoad(terrain_nrm, c, 0);
    let b = textureLoad(terrain_nrm, c + vec2i(1, 0), 0);
    let cc = textureLoad(terrain_nrm, c + vec2i(0, 1), 0);
    let d = textureLoad(terrain_nrm, c + vec2i(1, 1), 0);
    let wa = textureLoad(terrain_water, c, 0).r;
    let wb = textureLoad(terrain_water, c + vec2i(1, 0), 0).r;
    let wc = textureLoad(terrain_water, c + vec2i(0, 1), 0).r;
    let wd = textureLoad(terrain_water, c + vec2i(1, 1), 0).r;
    var v: vec4f;
    var w: f32;
    if (cx.f + cz.f <= 1.0) {
        v = a + (b - a) * cx.f + (cc - a) * cz.f;
        w = wa + (wb - wa) * cx.f + (wc - wa) * cz.f;
    } else {
        v = d + (cc - d) * (1.0 - cx.f) + (b - d) * (1.0 - cz.f);
        w = wd + (wc - wd) * (1.0 - cx.f) + (wb - wd) * (1.0 - cz.f);
    }
    return Ground(v.xyz, v.w, w);
}

// ------------------------------------------------------------------ the canopy height map

const MARCH_STEPS: i32 = 96;
const MARCH_RANGE: f32 = 3000.0; // horizontal reach of a shadow ray (m): hills beyond it do not shade

// The share of the sun that reaches p through the terrain and the crowns of the trees that are
// always drawn, by walking the height map towards the sun. The ray only rises, so a texel of any
// level whose highest canopy top is under the ray where it enters is crossed in one step
// (maximum mipmaps: Tevs, Ihrke, Seidel 2008).
fn canopy_march(p: vec3f, L: vec3f) -> f32 {
    if (L.y <= 0.0) { return 0.0; }
    let org = cu.map.x;
    let cell = cu.map.y;
    let n = cu.map.z;
    let base = cu.hazel.w;
    let hl = max(length(L.xz), 1e-5);
    let dir = L.xz / cell;                 // level-0 texels per metre of ray
    let binary = cu.opt0.x < 1.5;
    let hier = cu.opt0.w > 0.5;
    let top_lvl = i32(cu.map.w);
    let t_end = min((cu.dens.w - p.y) / L.y, MARCH_RANGE / hl);
    var t = 0.0;
    var tau = 0.0;
    var lvl = select(0, min(2, top_lvl), hier);
    for (var i = 0; i < MARCH_STEPS; i++) {
        if (t >= t_end) { break; }
        let q = p + L * t;
        let g = (q.xz - org) / cell;
        if (g.x < 0.0 || g.y < 0.0 || g.x >= n || g.y >= n) { break; }
        let sz = f32(1u << u32(lvl));
        let c = vec2i(floor(g / sz));
        let tx = textureLoad(height_map, c, lvl);
        let lo = vec2f(c) * sz;
        let ex = select((lo.x - g.x) / dir.x, (lo.x + sz - g.x) / dir.x, dir.x > 0.0);
        let ez = select((lo.y - g.y) / dir.y, (lo.y + sz - g.y) / dir.y, dir.y > 0.0);
        var dt = t_end - t;
        if (abs(dir.x) > 1e-6) { dt = min(dt, ex); }
        if (abs(dir.y) > 1e-6) { dt = min(dt, ez); }
        dt = max(dt, 0.0) + 0.02 * cell;
        if (q.y > base + tx.r + tx.g) {
            t += dt;
            if (hier) { lvl = min(lvl + 1, top_lvl); }
            continue;
        }
        if (lvl > 0) { lvl -= 1; continue; }
        let ground = base + tx.r;
        if (q.y < ground - 1.5) { return 0.0; }  // under the ground: a hill is in the way
        if (tx.a > 0.0) {
            let y0 = max(q.y, ground + tx.b);
            let y1 = min(q.y + L.y * dt, ground + tx.g);
            if (y1 > y0) {
                if (binary) { return 0.0; }
                tau += tx.a * (y1 - y0) / L.y;
                if (tau > 6.0) { return 0.0; }
            }
        }
        t += dt;
    }
    return exp(-tau);
}

// The plants with a draw distance (here the hazel) shade the ground only while they are drawn.
fn hazel_march(p: vec3f, L: vec3f, cam_dist: f32) -> f32 {
    let fade = 1.0 - smoothstep(cu.hazel.z * 0.8, cu.hazel.z, cam_dist);
    if (fade <= 0.0 || cu.opt3.z < 0.5 || L.y <= 0.0) { return 1.0; }
    let org = cu.map.x;
    let cell = cu.hazel.x;
    let n = i32(cu.hazel.y);
    let stp = cell * 0.7 / max(length(L.xz), 0.2);
    var tau = 0.0;
    for (var i = 0; i < 10; i++) {
        let q = p + L * (stp * (f32(i) + 0.5));
        let c = vec2i(floor((q.xz - org) / cell));
        if (c.x < 0 || c.y < 0 || c.x >= n || c.y >= n) { break; }
        let tx = textureLoad(hazel_map, c, 0);
        let above = q.y - (cu.hazel.w + tx.r);
        if (above > 6.0) { break; }
        if (tx.a > 0.0 && above > tx.b && above < tx.g) { tau += tx.a * stp; }
    }
    if (cu.opt0.x < 1.5 && tau > 0.0) { return 1.0 - fade; }
    return mix(1.0, exp(-tau), fade);
}

// ------------------------------------------------------------------ the stand at a point

struct Stand { st: GoStand, h: f32, b: f32, shares: vec4f }
fn stand_at(xz: vec2f) -> Stand {
    let uv = (xz - cu.map.x) / (cu.dens.x * cu.dens.y);
    var s: Stand;
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) {
        s.st = GoStand(0.0, 0.0, 2.0, cu.opt0.z);
        s.h = 10.0;
        s.b = 4.0;
        s.shares = vec4f(0.0);
        return s;
    }
    let d0 = textureSampleLevel(dens0, lin, uv, 0.0);
    s.shares = textureSampleLevel(dens1, lin, uv, 0.0);
    // (heights are stored times the cover, so that they filter as cover-weighted means)
    let w = max(d0.r, 1e-5);
    s.h = d0.b / w;
    s.b = max(d0.a / w, 0.5);
    s.st = GoStand(d0.r, d0.g, s.h / s.b, cu.opt0.z);
    return s;
}

fn table_at(i: i32) -> vec4f { return tables[i]; }

// A crown's mean light by view zenith angle and azimuth from the sun, off the table measured
// from the atlases (web/canopy-study/crowns.py), already cut at this frame's sun elevation:
// direct light per unit of sun colour (rgb) and the share of the covered crown the sun reaches (a).
fn crown_direct(variant: i32, view_zen: f32, rel_az: f32) -> vec4f {
    let nv = i32(cu.tab.x);
    let na = i32(cu.tab.y);
    let fv = clamp(view_zen / radians(87.5), 0.0, 1.0) * f32(nv - 1);
    let fa = clamp(rel_az / PI, 0.0, 1.0) * f32(na - 1);
    let iv = min(i32(fv), nv - 2);
    let ia = min(i32(fa), na - 2);
    let o = variant * (nv + nv * na) + nv;
    let a = mix(table_at(o + iv * na + ia), table_at(o + iv * na + ia + 1), fa - f32(ia));
    let b = mix(table_at(o + (iv + 1) * na + ia), table_at(o + (iv + 1) * na + ia + 1), fa - f32(ia));
    return mix(a, b, fv - f32(iv));
}
// Its sky light (rgb, occlusion applied), by view zenith angle.
fn crown_ambient(variant: i32, view_zen: f32) -> vec3f {
    let nv = i32(cu.tab.x);
    let na = i32(cu.tab.y);
    let fv = clamp(view_zen / radians(87.5), 0.0, 1.0) * f32(nv - 1);
    let iv = min(i32(fv), nv - 2);
    let o = variant * (nv + nv * na);
    return mix(table_at(o + iv).gba, table_at(o + iv + 1).gba, fv - f32(iv));
}

// The sunlit share of the crown that is seen in a stand of cover index a_top, counted by
// casting rays at randomly placed spheres (web/canopy-study/go_table.py), cut at this frame's
// sun. Primed view zenith angle (rad), azimuth between sun and viewer (rad).
fn lit_counted(cover: f32, view_zen_p: f32, rel_az: f32) -> f32 {
    let nc = i32(cu.tab2.x);
    let nv = i32(cu.tab2.y);
    let np = i32(cu.tab2.z);
    let o = i32(cu.tab.z);
    // the table's own axes come first: cover, view zenith, azimuth
    var fc = 0.0;
    var ic = 0;
    for (var k = 0; k < nc - 1; k++) {
        if (cover >= tables[o + k].x) { ic = k; }
    }
    fc = clamp((cover - tables[o + ic].x) / (tables[o + ic + 1].x - tables[o + ic].x), 0.0, 1.0);
    var iv = 0;
    for (var k = 0; k < nv - 1; k++) {
        if (view_zen_p >= tables[o + k].y) { iv = k; }
    }
    let fv = clamp((view_zen_p - tables[o + iv].y) / (tables[o + iv + 1].y - tables[o + iv].y), 0.0, 1.0);
    var ip = 0;
    for (var k = 0; k < np - 1; k++) {
        if (rel_az >= tables[o + k].z) { ip = k; }
    }
    let fp = clamp((rel_az - tables[o + ip].z) / (tables[o + ip + 1].z - tables[o + ip].z), 0.0, 1.0);
    let body = o + 8;
    var acc = 0.0;
    for (var k = 0; k < 8; k++) {
        let dc = k & 1;
        let dv = (k >> 1) & 1;
        let dp = (k >> 2) & 1;
        let w = select(1.0 - fc, fc, dc == 1) * select(1.0 - fv, fv, dv == 1) * select(1.0 - fp, fp, dp == 1);
        acc += w * tables[body + ((ic + dc) * nv + (iv + dv)) * np + ip + dp].x;
    }
    return acc;
}

// ------------------------------------------------------------------ the far forest in a pixel

struct Far {
    crown: f32,        // share of the pixel that is crown of the trees left out
    crown_lit: f32,    // of that crown, the share in the sun
    ground_sun: f32,   // of the ground seen, the share in the sun
    sky: f32,          // share of the sky the ground sees through the canopy
    colour: vec3f,     // the crowns' direct light per unit of sun colour
    ambient: vec3f,    // the crowns' sky light
    k: vec4f,          // the four proportions with every tree in the model: sunlit crown, shaded crown, sunlit ground, shaded ground
}

// tan of the zenith angle of a ray leaving sloping ground, measured from the slope: the ray
// climbs cot(zenith) per metre, the ground `rise` per metre along it.
fn slope_tan(cos_zen: f32, sin_zen: f32, rise: f32) -> f32 {
    let climb = cos_zen / max(sin_zen, 1e-4) - rise;
    return 1.0 / max(climb, 0.02);
}

fn far_forest(world: vec3f, n: vec3f, view: vec3f, dropped: f32) -> Far {
    let s = stand_at(world.xz);
    let L = frame.sun_dir.xyz;
    let grad = -n.xz / max(n.y, 0.2);
    let vh = length(view.xz);
    let lh = length(L.xz);
    let tan_v = slope_tan(view.y, vh, dot(grad, view.xz / max(vh, 1e-4)));
    let tan_s = slope_tan(L.y, lh, dot(grad, L.xz / max(lh, 1e-4)));
    var cos_phi = 1.0;
    var sin_phi = 0.0;
    if (vh > 1e-4 && lh > 1e-4) {
        cos_phi = clamp(dot(view.xz / vh, L.xz / lh), -1.0, 1.0);
        sin_phi = sqrt(1.0 - cos_phi * cos_phi);
    }
    let g = go_canopy(s.st, tan_s, tan_v, cos_phi, sin_phi);
    let ratio = s.st.a_side / max(s.st.a_top, 1e-6);
    let zen_p = atan(ratio * tan_v);
    let phi = acos(cos_phi);
    var lit = 1.0;
    let lit_mode = cu.opt2.x;
    if (lit_mode > 2.5) { lit = lit_counted(s.st.a_top, zen_p, phi); }
    else if (lit_mode > 1.5) { lit = g.dense_lit; }
    else if (lit_mode > 0.5) { lit = g.alone_lit; }

    var f: Far;
    f.k = vec4f(g.crown * lit, g.crown * (1.0 - lit), g.k_g, 1.0 - g.crown - g.k_g);
    // the trees left out cover the ground by their own share of the stand; all of them shade
    f.crown = 1.0 - go_gap(go_crossings(s.st, tan_v) * dropped, s.st.law);
    f.ground_sun = g.ground_sun;
    // sky seen from the ground: the gap fraction over the hemisphere, weighted by the cosine
    var sky = 0.0;
    for (var i = 0; i < 4; i++) {
        let u = (f32(i) + 0.5) * 0.25;   // sin^2 of the zenith angle
        sky += 0.25 * go_gap(go_crossings(s.st, sqrt(u / (1.0 - u))), s.st.law);
    }
    f.sky = sky;

    // the crowns' colour: the stand's mix of variants by their share of the cover
    let view_zen = acos(clamp(view.y, 0.0, 1.0));
    var direct = vec4f(0.0);
    var amb = vec3f(0.0);
    var alone = 0.0;
    let last = 1.0 - min(s.shares.x + s.shares.y + s.shares.z + s.shares.w, 1.0);
    let nvar = i32(cu.tab.w);
    for (var v = 0; v < nvar; v++) {
        let slot = i32(cu.vars[v].b.w);
        if (slot < 0) { continue; }
        var w = last;
        if (slot < 4) { w = s.shares[slot]; }
        if (w <= 0.0) { continue; }
        let c = crown_direct(v, view_zen, phi);
        direct += w * c;
        amb += w * crown_ambient(v, view_zen);
    }
    let wsum = max(s.shares.x + s.shares.y + s.shares.z + s.shares.w + last, 1e-4);
    direct /= wsum;
    amb /= wsum;
    if (cu.opt2.y < 0.5) {
        // one canopy colour (the desktop globe's): Lambert on level ground, its fixed occlusion
        let alb = vec3f(0.040, 0.062, 0.024);
        direct = vec4f(alb / PI * max(L.y, 0.0), 1.0);
        amb = alb * mix(vec3f(0.05, 0.06, 0.035), vec3f(0.13, 0.20, 0.36), 1.0) * 0.55;
        f.crown_lit = lit;
        f.colour = direct.rgb * lit;
        f.ambient = amb;
        return f;
    }
    // The table's crowns stand alone: their own shade is in it (direct.a is the share the sun
    // reaches). Standing among others, the share that is lit changes by the ratio of the
    // counted lit share in the stand to that of a crown alone.
    var mutual = 1.0;
    if (lit_mode > 3.5) {
        // porous crowns (fitted to the desktop's flat stands, web/canopy-study/REPORT.md): the
        // lone crown's lit share times the chance the sun gets through the neighbours, except
        // towards the hotspot, where the viewer sees what the sun sees
        let x_sun = go_crossings(s.st, tan_s);
        let ci = 1.0 / sqrt(1.0 + tan_s * tan_s);
        let cv = 1.0 / sqrt(1.0 + tan_v * tan_v);
        let cos_g = max(ci * cv + tan_s * ci * tan_v * cv * cos_phi, 0.0);
        let w = 0.70 * pow(cos_g, 8.0);
        mutual = exp(-cu.sun.w * x_sun) * (1.0 - w) + w;
    } else if (lit_mode > 0.5) {
        var lit0 = g.alone_lit;
        if (lit_mode > 2.5) { lit0 = lit_counted(0.0, zen_p, phi); }
        mutual = clamp(lit / max(lit0, 0.05), 0.0, 2.5);
    }
    f.crown_lit = clamp(direct.a * mutual, 0.0, 1.0);
    if (lit_mode > 3.5) { f.k = vec4f(g.crown * f.crown_lit, g.crown * (1.0 - f.crown_lit), g.k_g, 1.0 - g.crown - g.k_g); }
    f.colour = direct.rgb * mutual;
    f.ambient = amb;
    return f;
}

// ------------------------------------------------------------------ the pass

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let px = vec2i(pos.xy);
    let depth = textureLoad(depth_tex, px, 0);
    let hit = textureLoad(g_hit, px, 0);
    if (depth <= 0.0) { discard; }
    let th = frame.cam_pos.w;
    let ndc = vec2f(pos.x * frame.size.z * 2.0 - 1.0, 1.0 - pos.y * frame.size.w * 2.0);
    let ray = frame.cam_fwd.xyz + frame.cam_right.xyz * (ndc.x * th * frame.cam_right.w) + frame.cam_up.xyz * (ndc.y * th);
    let d = normalize(ray);
    let L = frame.sun_dir.xyz;
    let E = sun_color(frame);
    let show = cu.opt3.y;

    if (hit.z > 0.5) {
        // ---- a drawn plant
        let t = hit.x;
        let world = frame.cam_pos.xyz + d * t;
        let a = textureLoad(g_albedo, px, 0);
        let nv = textureLoad(g_normal, px, 0);
        let variant = i32(hit.z + 0.5) - 1;
        let info = cu.vars[variant];
        var tx: Texel;
        tx.albedo_ao = a;
        tx.normal = oct_decode(nv.xy);
        tx.vis = vec4f(hit.y, nv.z, nv.w, 0.0);
        var look: PlantLook;
        let packed = u32(hit.w + 0.5);
        look.seed = packed & 0x1FFFu;
        look.dry = f32((packed >> 13u) & 15u) / 15.0;
        look.species_class = tables[i32(cu.tab.z) - 16 + variant].x;
        look.trans = tables[i32(cu.tab.z) - 16 + variant].yzw;
        var sun_vis = 1.0;
        if (cu.opt0.x > 0.5) {
            // (the desktop starts its shadow ray 0.05 m + 0.0002 x distance towards the sun)
            // (the desktop's shadow ray skips the tree's own instance: start this one past its own
            // crown, which is in the height map too. Its spheroid is at most 2 r across.)
            let own = 2.0 * info.b.x / max(length(L.xz), 0.25);
            let o = world + L * (0.05 + t * 2e-4 + own * cu.opt3.w);
            let marched = canopy_march(o, L) * hazel_march(o, L, t);
            sun_vis = marched;
            let far = smoothstep(cu.opt2.z, cu.opt2.w, t);
            if (far > 0.0 && info.b.z > 0.5) {
                // beyond the reach of marched shadows: the crown's share of sun from the model
                let up = vec3f(0.0, 1.0, 0.0);
                let ff = far_forest(world, up, -d, 1.0);
                sun_vis = mix(marched, ff.crown_lit, far);
            }
        }
        if (show > 0.5 && show < 1.5) { return vec4f(sun_vis, 1.0 - sun_vis, 0.0, 1.0); }
        return vec4f(shade_plant(frame, tx, look, sun_vis, d, t), 1.0);
    }

    // ---- ground (the depth buffer is the terrain's: reverse Z, depth = near / distance along the view axis)
    let world = frame.cam_pos.xyz + ray * (frame.cam_fwd.w / depth);
    let t = length(world - frame.cam_pos.xyz);
    let gr = ground_at(world.xz);
    var n = normalize(gr.nrm);
    let m = textureSampleLevel(far_mask, lin, world.xz / (2.0 * frame.params.w) + 0.5, 0.0);
    let r2 = dot(world.xz, world.xz);
    let alt = world.y + r2 / (2.0 * 6371000.0);
    let slope = 1.0 - n.y;

    var alb = mix(vec3f(0.095, 0.145, 0.035), vec3f(0.21, 0.18, 0.08), m.b * 0.7);
    alb = mix(alb, vec3f(0.07, 0.12, 0.03), m.g * 0.5);
    alb = mix(alb, vec3f(0.085, 0.07, 0.04), smoothstep(0.15, 0.6, m.r));
    alb = mix(alb, vec3f(0.035, 0.065, 0.02), m.a);
    alb = mix(alb, vec3f(0.20, 0.19, 0.18), max(smoothstep(0.3, 0.55, slope), smoothstep(1250.0, 1450.0, alt)));
    alb = mix(alb, vec3f(0.85), smoothstep(1650.0, 1800.0, alt) * (1.0 - smoothstep(0.45, 0.75, slope)));

    let cover = m.r;
    var sh = 1.0 - 0.8 * cover;
    var ao = 1.0 - 0.6 * cover;
    let sky_up = vec3f(0.13, 0.20, 0.36);
    let ground_c = vec3f(0.05, 0.06, 0.035);
    let ndl = max(dot(n, L), 0.0);
    let kept = canopy_keep(cu.opt1, t);
    let far_mode = cu.opt1.w;
    let inside = r2 < frame.params.z * frame.params.z * 1.02;
    var crown_share = 0.0;
    var crown_col = vec3f(0.0);
    var crown_sh = 0.0;

    if (cu.opt0.x > 0.5 && inside) {
        let o = world + L * (0.05 + t * 2e-4) + vec3f(0.0, 0.05, 0.0);
        sh = canopy_march(o, L) * hazel_march(o, L, t);
    }
    if (inside && (far_mode > 1.5 || cu.opt3.x > 0.5 || show > 0.5)) {
        let ff = far_forest(world, n, -d, 1.0 - kept);
        if (show > 0.5 && show < 1.5) { return vec4f(ff.k.x, ff.k.y, ff.k.z, 1.0); }
        if (cu.opt3.x > 0.5) { ao = ff.sky; }
        if (cu.opt0.x > 0.5) {
            // far away a pixel holds many crowns' shadows: the model's share of sunlit ground
            sh = mix(sh, ff.ground_sun, smoothstep(cu.opt2.z, cu.opt2.w, t));
        }
        if (far_mode > 1.5) {
            crown_share = ff.crown;
            crown_col = ff.colour * E + ff.ambient;
            crown_sh = ff.crown_lit;
        }
    }
    if (far_mode > 0.5 && far_mode < 1.5 && inside) {
        // the desktop globe's stand-in (globe.rchit): the canopy colour by the cover and the share left out
        let canopy = cover * 0.85 * (1.0 - kept);
        alb = mix(alb, vec3f(0.040, 0.062, 0.024), canopy);
        ao = mix(ao, 0.55, canopy);
    }

    var col = alb / PI * E * ndl * sh + alb * mix(ground_c, sky_up, n.y * 0.5 + 0.5) * ao;
    if (gr.water > 0.02) {
        let up = vec3f(0.0, 1.0, 0.0);
        let cosv = max(dot(-d, up), 0.0);
        let F = 0.02 + 0.98 * pow(1.0 - cosv, 5.0);
        let deep = vec3f(0.02, 0.045, 0.05) * (E.g * max(L.y, 0.0) / PI + 0.2);
        let shallow = smoothstep(0.02, 0.6, gr.water);
        col = mix(col, mix(deep, sky_color(frame, reflect(d, up)), F), shallow);
        crown_share *= 1.0 - shallow;
    }
    col = mix(col, crown_col, crown_share);
    if (frame.counters.w != 0u) {
        let shown_sh = mix(sh, crown_sh, crown_share);
        return vec4f(debug_view(frame, n, alb, ao, shown_sh, col), 1.0);
    }
    return vec4f(apply_haze(frame, col, d, t), 1.0);
}
