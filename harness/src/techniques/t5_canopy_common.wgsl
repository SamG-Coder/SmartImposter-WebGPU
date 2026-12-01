// Technique "canopy": what its two passes share. The uniform block, the thinning curve, and the
// geometric-optical canopy model (canopy_go.wgsl is the model alone, as a function that can be
// lifted out; it is put in front of this file's users by t5_canopy.rs).

struct VarInfo {
    a: vec4f, // x a_top, y a_side: covered area seen from above and from the side (m^2 at scale 1), z crown centre height, w crown half height (m)
    b: vec4f, // x crown radius (m), y draw distance (0: none), z 1 for a tree that is always drawn, w its slot in the density map's shares (0..4), -1 none
}

struct CanopyU {
    map: vec4f,   // x the maps' corner (the same in x and z, m), y height map cell (m), z its resolution, w its coarsest level
    hazel: vec4f, // x cell of the map of plants with a draw distance (m), y its resolution, z their draw distance (m), w height base (m)
    dens: vec4f,  // x density map cell (m), y its resolution, z the stand's mean b / r, w highest canopy top (m, absolute)
    opt0: vec4f,  // x shadow: 0 none, 1 height field, 2 height field with crowns that let light through; y transmittance law; z its parameter; w 1 = descend the maximum mipmaps
    opt1: vec4f,  // x thinning: 0 none, 1 the desktop globe's curve, 2 a ramp; y, z the ramp's start and end (m); w far ground: 0 as the harness, 1 the desktop's flat tint, 2 the model
    opt2: vec4f,  // x lit share of crowns: 0 all, 1 Li-sparse, 2 Li-dense, 3 counted table, 4 porous fit; y crown colour: 0 flat, 1 the atlas table; z, w where marched shadows hand over to the model (m)
    opt3: vec4f,  // x ground shade: 0 the harness's, 1 the model's sky visibility; y show: 1 the four proportions, 2 the model's chart; z hazel shadows on; w spare
    sun: vec4f,   // x tan of the sun's zenith angle, y, z the sun's horizontal direction (unit), w lit mode 4's extinction per crown crossed
    tab: vec4f,   // tables: x view zenith steps, y azimuth steps, z offset of the lit table, w variants
    tab2: vec4f,  // lit table: x cover steps, y view steps, z azimuth steps, w spare
    vars: array<VarInfo, 16>,
}

// The share of the trees that is still drawn at distance d (m).
fn canopy_keep(opt1: vec4f, d: f32) -> f32 {
    let mode = opt1.x;
    if (mode < 0.5) { return 1.0; }
    if (mode < 1.5) {
        // the desktop globe's curve (rt.glsl thinLevels): a quarter per doubling of distance
        // beyond 2443 m, faded in between 3 and 6 km
        let levels = max(log2(d / 2443.4), 0.0) * smoothstep(3000.0, 6000.0, d);
        return exp2(-2.0 * levels);
    }
    return 1.0 - smoothstep(opt1.y, opt1.z, d);
}
