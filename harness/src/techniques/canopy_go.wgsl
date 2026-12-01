// The geometric-optical canopy model as a WGSL function (no bindings: it can be lifted out).
//
// A stand of crowns seen from far enough that a pixel holds many of them is four things in fixed
// proportions: sunlit crown, shaded crown, sunlit ground, shaded ground. For crowns scattered at
// random (a Boolean model of spheroids of radius r, vertical radius b, centres at height h,
// lambda per square metre) the proportions follow from areas alone (Li and Strahler 1992; the
// kernel form of Wanner, Li and Strahler 1995, checked against Montero et al. 2024 eqs. 2 to 8):
//
//   a ray at zenith angle t meets on average  A sec t'  crowns,  A = lambda pi r^2,
//                                             tan t' = (b / r) tan t
//   ground seen                    gap(A sec v')
//   ground seen and sunlit         gap(A (sec s' + sec v' - O))
//   O (s', v', phi)                the overlap of one crown's view shadow and sun shadow on the
//                                  ground, in units of pi r^2: (t - sin t cos t)(sec s' + sec v') / pi,
//                                  cos t = (h / b) sqrt(D^2 + (tan s' tan v' sin phi)^2) / (sec s' + sec v'),
//                                  D^2 = tan^2 s' + tan^2 v' - 2 tan s' tan v' cos phi
//
// with gap(x) = exp(-x) for crowns placed at random. Here the stand is given by what the baked
// impostors measure instead of r and b: `a_top` and `a_side`, the covered area of its crowns
// seen from above and from the side, per square metre of ground (so A = a_top, b / r =
// a_side / a_top, and A sec t' = sqrt(a_top^2 + (a_side tan t)^2): the SGGX projected area of
// the stand, see web/canopy-study/REPORT.md).
//
// The sunlit share of the crown that is seen has no closed form that survives a count
// (REPORT.md, "Sunlit crown"): the kernel literature's (1 + cos xi') / 2 is the lit share of one
// crown alone. It is taken as an argument, so the caller can use the counted table.

struct GoStand {
    a_top: f32,     // crown cover index: covered crown area seen from above per m^2 of ground
    a_side: f32,    // the same seen from the side
    h_over_b: f32,  // crown centre height over crown half height
    law: f32,       // gap law parameter g: 0 exponential (random placing), 1 linear (crowns that never overlap), between: (1 - g x)^(1/g); below 0: clumped, (1 + |g| x)^(-1/|g|)
}

// The chance that a ray crossing on average x crowns meets none.
fn go_gap(x: f32, g: f32) -> f32 {
    if (abs(g) < 1e-3) { return exp(-x); }
    if (g > 0.0) { return pow(max(1.0 - g * x, 0.0), 1.0 / g); }
    return pow(1.0 - g * x, 1.0 / g);
}

// Mean number of crowns a ray of the given tan(zenith) crosses.
fn go_crossings(st: GoStand, tan_t: f32) -> f32 {
    return sqrt(st.a_top * st.a_top + st.a_side * st.a_side * tan_t * tan_t);
}

// O: tan of the primed sun and view zenith angles, cos and sin of the azimuth between them.
fn go_overlap(ti: f32, tv: f32, cos_phi: f32, sin_phi: f32, h_over_b: f32) -> f32 {
    let si = sqrt(1.0 + ti * ti);
    let sv = sqrt(1.0 + tv * tv);
    let d2 = max(ti * ti + tv * tv - 2.0 * ti * tv * cos_phi, 0.0);
    let x = ti * tv * sin_phi;
    let cos_t = clamp(h_over_b * sqrt(d2 + x * x) / (si + sv), 0.0, 1.0);
    let t = acos(cos_t);
    return (t - sin(t) * cos_t) * (si + sv) / PI;
}

// The lit share of one crown alone seen at phase angle xi' (Li-sparse).
fn go_lit_alone(ti: f32, tv: f32, cos_phi: f32) -> f32 {
    let ci = 1.0 / sqrt(1.0 + ti * ti);
    let cv = 1.0 / sqrt(1.0 + tv * tv);
    return 0.5 * (1.0 + ci * cv + (ti * ci) * (tv * cv) * cos_phi);
}

struct GoOut {
    crown: f32,       // share of the pixel that is crown (k_c + k_t)
    ground_sun: f32,  // of the ground that is seen, the share in the sun (k_g / (k_g + k_z))
    k_g: f32,         // sunlit ground
    dense_lit: f32,   // Li-dense's sunlit share of the seen crown
    alone_lit: f32,   // Li-sparse's
}

// tan_s, tan_v: tan of the sun's and the view's zenith angle (over sloping ground: measured
// from the slope, 1 / (cot t - rise of the ground along the ray)); phi: the azimuth between the
// direction to the sun and the direction to the viewer.
fn go_canopy(st: GoStand, tan_s: f32, tan_v: f32, cos_phi: f32, sin_phi: f32) -> GoOut {
    let ratio = st.a_side / max(st.a_top, 1e-6);
    let ti = ratio * tan_s;
    let tv = ratio * tan_v;
    let si = sqrt(1.0 + ti * ti);
    let sv = sqrt(1.0 + tv * tv);
    let o = go_overlap(ti, tv, cos_phi, sin_phi, st.h_over_b);
    var out: GoOut;
    let gap_v = go_gap(st.a_top * sv, st.law);
    out.k_g = go_gap(st.a_top * (si + sv - o), st.law);
    out.crown = 1.0 - gap_v;
    out.ground_sun = clamp(out.k_g / max(gap_v, 1e-6), 0.0, 1.0);
    out.alone_lit = go_lit_alone(ti, tv, cos_phi);
    out.dense_lit = clamp((1.0 - out.k_g) * out.alone_lit * sv / max(si + sv - o, 1e-6) / max(out.crown, 1e-6), 0.0, 1.0);
    return out;
}
