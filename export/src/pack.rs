//! `pack`: write the web pack (web/README.md, "Pack format") from the staging folder.
//!
//! Runs with the staging folder as its working directory, as the desktop engine does, because the
//! engine code it shares finds its assets by relative path.

use crate::asset::TreeAsset;
use crate::catalog::{Catalog, Kind};
use crate::world::{TreeInstance, World, NEAR_HALF, TERRAIN_HALF};
use crate::{atlas, biome, catalog, Args};
use anyhow::{bail, Context, Result};
use glam::{Affine3A, Quat, Vec3};
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};

// ---- the desktop renderer's atlas arithmetic (src/renderer.rs: ImpostorSettings::res_for,
// atlas_mips, frame_res; main.rs: the default settings). Private there, so repeated here; the
// result is checked against what the baked file's header says.
const IMP_GRID: u32 = 12;
const IMP_TEXEL: f32 = 0.055;
const IMP_MAX_RES: u32 = 448;
const FAR_RES: usize = 2048;
/// renderer.rs TRANS_GAIN, and how an impostor's mean leaf transmission comes from the species'
/// translucency tint there: 0.33 (the translucency mask's mean) x 2 (Unreal tints: 0.5 is
/// neutral) x TRANS_GAIN x the tint.
const TRANS_GAIN: f32 = 8.0;
const IMPOSTOR_TRANS: f32 = 0.33 * 2.0 * TRANS_GAIN;

fn res_for(radius: f32, lod_scale: f32) -> u32 {
    let r = (2.0 * radius / (IMP_TEXEL * lod_scale.max(0.35))).round() as u32;
    (r.div_ceil(32) * 32).clamp(32, IMP_MAX_RES)
}

fn atlas_mips(res: u32) -> u32 {
    let mut m = 1;
    while (res >> m) >= 8 && (res >> m) % 4 == 0 {
        m += 1;
    }
    m
}

fn frame_res(square: u32, mips: u32, across: f32, up: f32) -> [u32; 2] {
    let step = 4 << (mips - 1);
    let margin = (1 << (mips - 1)) as f32 + 1.0;
    let side = |reach: f32| {
        let want = (2.0 * (reach + margin)).ceil() as u32;
        let mut s = (want.div_ceil(step).max(2) * step).min(square);
        if (square - s) % (2 * step) != 0 {
            s += step;
        }
        s
    };
    [side(across), side(up)]
}

/// A camera: position, yaw and pitch in degrees (main.rs Camera::basis: forward is
/// (sin yaw cos pitch, sin pitch, -cos yaw cos pitch)).
#[derive(Clone, Copy)]
struct Cam {
    pos: Vec3,
    yaw: f32,
    pitch: f32,
}

struct Variant {
    name: String,
    species: String,
    kind: Kind,
    alpha: bool,
    height: f32,
    lod_scale: f32,
    cull: f32,
    texel_scale: f32,
    bmin: Vec3,
    bmax: Vec3,
    center: Vec3,
    radius: f32,
    frame_half: [f32; 2],
    grid: u32,
    res: [u32; 2],
    mips: u32,
    square: u32,
    leaf_tint: [f32; 3],
    bark_tint: [f32; 3],
    trans_tint: [f32; 3],
    tris: u64,
    parts: usize,
    atlas_file: String,
    atlas_bytes: u64,
    mesh_file: String,
}

fn kind_id(k: Kind) -> u32 {
    match k {
        Kind::Tree => 0,
        Kind::Shrub => 1,
        Kind::Plant => 2,
        Kind::Grass => 3,
        Kind::Rock => 4,
    }
}

fn kind_name(k: Kind) -> &'static str {
    ["tree", "shrub", "plant", "grass", "rock"][kind_id(k) as usize]
}

pub fn run(args: &Args) -> Result<()> {
    let stage = args.path("--stage")?;
    let out = args.path("--out")?;
    let protocol_path = args.path("--protocol")?;
    let protocol: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&protocol_path)?).context("parsing the protocol")?;
    let scenes: Vec<(String, f32)> = args
        .need("--scenes")?
        .split(',')
        .map(|s| {
            let (n, r) = s.split_once(':').context("--scenes name:radius,...")?;
            Ok((n.to_string(), r.parse::<f32>().context("scene radius")?))
        })
        .collect::<Result<_>>()?;
    if !args.0.iter().any(|a| a == "--species") {
        // world.rs reads the process arguments: with --species every loaded species grows
        bail!("pass --species <filter> (the same value the desktop reference run gets): the engine's forest code reads it from the command line");
    }
    if let Some(name) = args.get("--biome") {
        biome::set(biome::find(name).with_context(|| format!("unknown biome {name}"))?);
    }
    std::fs::create_dir_all(&out)?;
    std::env::set_current_dir(&stage).with_context(|| format!("entering {}", stage.display()))?;

    let (tp, cat) = catalog::load("assets/species", "", "", args.get("--species"))?;
    if tp.trees.is_empty() {
        bail!("no species in {}/assets/species: run `si_web_export stage` first", stage.display());
    }
    println!("Catalog: {} species, {} variants", cat.species.len(), tp.trees.len());

    // ---- plants: numbers, meshes, atlases
    let bounds: Vec<(Vec3, Vec3)> = tp.meshes.iter().map(|m| m.bounds()).collect();
    let mut variants = Vec::new();
    for (v, t) in tp.trees.iter().enumerate() {
        let vi = &cat.variants[v];
        let sp = &cat.species[vi.species];
        let center = (t.bmin + t.bmax) * 0.5;
        let radius = (t.bmax - t.bmin).length() * 0.5;
        let square = res_for(radius / vi.texel_scale, vi.lod_scale);
        let mips = atlas_mips(square);
        let texels = square as f32 / (2.0 * radius);
        let reach = t.reach(&tp.meshes, &bounds);
        let res = frame_res(square, mips, reach.0 * texels, reach.1 * texels);

        let atlas_file = format!("atlas_{v:02}.bin");
        let atlas_bytes = export_atlas(&t.name, IMP_GRID, res, mips, &out.join(&atlas_file))?;
        let mesh_file = format!("mesh_{v:02}.mtree");
        let stem = std::fs::read_dir("assets/species")?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|x| x == "json") && std::fs::read_to_string(p).is_ok_and(|s| s.contains(&format!("\"{}\"", t.name))))
            .context("the species pack of a variant")?;
        std::fs::copy(stem.with_extension("mtree"), out.join(&mesh_file))?;
        variants.push(Variant {
            name: t.name.clone(),
            species: sp.name.clone(),
            kind: vi.kind,
            alpha: t.parts.iter().any(|p| cat.mesh_alpha[p.mesh as usize]),
            height: vi.height,
            lod_scale: vi.lod_scale,
            cull: vi.cull,
            texel_scale: vi.texel_scale,
            bmin: t.bmin,
            bmax: t.bmax,
            center,
            radius,
            frame_half: [radius * res[0] as f32 / square as f32, radius * res[1] as f32 / square as f32],
            grid: IMP_GRID,
            res,
            mips,
            square,
            leaf_tint: sp.leaf_tint,
            bark_tint: sp.bark_tint,
            trans_tint: sp.trans_tint,
            tris: t.expanded_tris(&tp.meshes),
            parts: t.parts.len(),
            atlas_file,
            atlas_bytes,
            mesh_file,
        });
        let x = variants.last().unwrap();
        println!(
            "  {:<32} {:<5} {:>5.1} m, frames {:>3}x{:<3} of {:>3}, {} levels, atlas {:>6.1} MB, mesh {:>5.2}M triangles in {} parts",
            x.name,
            kind_name(x.kind),
            x.height,
            res[0],
            res[1],
            square,
            mips,
            atlas_bytes as f64 / 1e6,
            x.tris as f64 / 1e6,
            x.parts
        );
    }
    write_plants(&out.join("plants.bin"), &variants)?;

    // ---- scenes: the engine's forest at each radius
    let bp = biome::current();
    let mut scene_json = Vec::new();
    let mut last_world = None;
    for (name, radius) in &scenes {
        println!("---- scene {name}: forest radius {radius} m");
        let world = World::generate(&tp.trees, &cat, *radius);
        let file = format!("scene_{name}.bin");
        let s = write_scene(&out.join(&file), &world, &tp.trees, &cat, *radius)?;
        println!(
            "  {} plants: {} trees, {} other upright plants, {} lying on the slope; record round trip error {:.2e} m; {:.1} MB",
            s.upright + s.tilted,
            s.trees,
            s.upright - s.trees,
            s.tilted,
            s.max_err,
            std::fs::metadata(out.join(&file))?.len() as f64 / 1e6
        );
        scene_json.push(json!({
            "name": name,
            "file": file,
            "forest_radius": radius,
            "plants": s.upright + s.tilted,
            "trees": s.trees,
            "upright": s.upright,
            "tilted": s.tilted,
            "per_variant": s.per_variant,
            "desktop_args": ["--radius", format!("{radius}")],
        }));
        last_world = Some(world);
    }
    let world = last_world.context("no scenes")?;

    // ---- terrain (the same under every scene)
    let n = write_terrain(&out.join("terrain.bin"), &world)?;
    println!("Terrain: {n} x {n} heights to +-{:.0} km", TERRAIN_HALF / 1000.0);

    // ---- cameras: the stations and the path, resolved against the terrain
    let view_cam = |v: &serde_json::Value| -> Result<([f32; 5], Cam)> {
        let a: Vec<f32> = v.as_array().context("a view is five numbers")?.iter().filter_map(|x| x.as_f64().map(|x| x as f32)).collect();
        if a.len() != 5 {
            bail!("a view is x, height above ground, z, yaw, pitch");
        }
        Ok(([a[0], a[1], a[2], a[3], a[4]], Cam { pos: Vec3::new(a[0], world.surface_at(a[0], a[2]) + a[1], a[2]), yaw: a[3], pitch: a[4] }))
    };
    let cam_json = |c: &Cam| json!([c.pos.x, c.pos.y, c.pos.z, c.yaw, c.pitch]);
    let mut stations = Vec::new();
    for s in protocol["stations"].as_array().context("protocol stations")? {
        let (view, cam) = view_cam(&s["view"])?;
        stations.push(json!({ "name": s["name"], "about": s["about"], "view": view, "cam": cam_json(&cam) }));
    }
    let keys: Vec<(f32, Cam)> = protocol["path"]["keys"]
        .as_array()
        .context("protocol path keys")?
        .iter()
        .map(|k| Ok((k["t"].as_f64().context("key t")? as f32, view_cam(&k["view"])?.1)))
        .collect::<Result<_>>()?;
    let frames = protocol["path"]["frames"].as_u64().context("path frames")? as usize;
    let path: Vec<Cam> = fly(&keys, frames, &world);

    let manifest = json!({
        "format": 1,
        "name": out.file_name().map(|n| n.to_string_lossy().into_owned()),
        "biome": bp.name,
        "species_filter": args.get("--species"),
        "world_code": env!("SI_WORLD_CODE"),
        "camera": { "fov_y_deg": protocol["fov_y_deg"], "resolution": protocol["resolution"],
                    "warmup_frames": protocol["warmup_frames"], "station_frames": protocol["station_frames"] },
        "light": { "sun_azimuth_deg": bp.sun[0], "sun_elevation_deg": bp.sun[1], "sun_intensity": 4.6,
                   "exposure": 2.2 * bp.exposure, "haze": bp.haze },
        "terrain": { "file": "terrain.bin", "n": n, "half": TERRAIN_HALF, "near_half": NEAR_HALF },
        "plants": "plants.bin",
        "variants": variants.iter().map(|v| json!({
            "name": v.name, "species": v.species, "kind": kind_name(v.kind), "alpha_cards": v.alpha,
            "height": v.height, "lod_scale": v.lod_scale, "cull": v.cull,
            "bmin": v.bmin.to_array(), "bmax": v.bmax.to_array(), "center": v.center.to_array(), "radius": v.radius,
            "frame_half": v.frame_half, "grid": v.grid, "res": v.res, "mips": v.mips, "square": v.square,
            "leaf_tint": v.leaf_tint, "bark_tint": v.bark_tint, "trans_tint": v.trans_tint,
            "impostor_trans": v.trans_tint.map(|t| IMPOSTOR_TRANS * t),
            "atlas": v.atlas_file, "atlas_bytes": v.atlas_bytes, "mesh": v.mesh_file,
            "mesh_triangles": v.tris, "mesh_parts": v.parts,
        })).collect::<Vec<_>>(),
        "scenes": scene_json,
        "stations": stations,
        "path": path.iter().map(cam_json).collect::<Vec<_>>(),
    });
    std::fs::write(out.join("pack.json"), serde_json::to_string(&manifest)?)?;
    println!("Pack written to {}", out.display());
    Ok(())
}

// ------------------------------------------------------------------------------------ atlases

/// The engine's cached bake of `name` (atlas.rs: `<name>-<key>.bc`), rewritten with a region
/// table in front. Returns the bytes written.
fn export_atlas(name: &str, grid: u32, res: [u32; 2], mips: u32, out: &Path) -> Result<u64> {
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    let prefix = format!("{clean}-");
    let mut found: Vec<PathBuf> = std::fs::read_dir(atlas::DIR)
        .map(|rd| rd.flatten().map(|e| e.path()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            let f = p.file_name().unwrap().to_string_lossy().into_owned();
            // (`Tree_X_01_A-<16 hex>.bc`, and not `Tree_X_01_A_Snow-...`)
            f.strip_prefix(&prefix).is_some_and(|rest| rest.len() == 16 + 3 && rest.ends_with(".bc"))
        })
        .collect();
    found.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    let Some(path) = found.pop() else {
        bail!("no baked atlas for {name} in {}/{}: run the desktop engine in the staging folder first (web/tools/reference.py bake)", std::env::current_dir()?.display(), atlas::DIR);
    };
    let data = std::fs::read(&path)?;
    const HEADER: usize = 8 + 8 + 5 * 4;
    if data.len() < HEADER || &data[..8] != b"SIIMP\0\0\x03" {
        bail!("{} is not a version 3 impostor atlas", path.display());
    }
    let u = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
    let (g, r, m, len) = (u(16), [u(20), u(24)], u(28), u(32) as usize);
    if (g, r, m) != (grid, res, mips) {
        bail!("{}: baked as grid {g}, frames {r:?}, {m} levels; this tool works out grid {grid}, frames {res:?}, {mips} levels: the atlas arithmetic here no longer matches the engine's", path.display());
    }
    let regions = atlas::layout(grid, res, mips);
    if len as u64 != atlas::stream_bytes(grid, res, mips) || data.len() != HEADER + len {
        bail!("{} is truncated", path.display());
    }
    let mut f = std::io::BufWriter::new(std::fs::File::create(out)?);
    f.write_all(b"SIAT")?;
    for v in [1u32, grid, res[0], res[1], mips, regions.len() as u32, 0] {
        f.write_all(&v.to_le_bytes())?;
    }
    let base = 32 + regions.len() as u64 * 32;
    for r in &regions {
        for v in [r.img as u32, r.level, r.size[0], r.size[1]] {
            f.write_all(&v.to_le_bytes())?;
        }
        f.write_all(&(base + r.offset).to_le_bytes())?;
        f.write_all(&r.bytes.to_le_bytes())?;
    }
    f.write_all(&data[HEADER..])?;
    f.flush()?;
    Ok(base + len as u64)
}

// ------------------------------------------------------------------------------------- plants

fn write_plants(path: &Path, variants: &[Variant]) -> Result<()> {
    const RECORD: usize = 256;
    let mut out = Vec::new();
    out.extend_from_slice(b"SIPL");
    for v in [1u32, variants.len() as u32, RECORD as u32] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in variants {
        let start = out.len();
        let text = |out: &mut Vec<u8>, s: &str, n: usize| {
            let b = s.as_bytes();
            let k = b.len().min(n - 1);
            out.extend_from_slice(&b[..k]);
            out.resize(out.len() + n - k, 0);
        };
        text(&mut out, &v.name, 64);
        text(&mut out, &v.species, 48);
        for x in [kind_id(v.kind), v.alpha as u32] {
            out.extend_from_slice(&x.to_le_bytes());
        }
        let f = |out: &mut Vec<u8>, xs: &[f32]| xs.iter().for_each(|x| out.extend_from_slice(&x.to_le_bytes()));
        f(&mut out, &[v.height, v.lod_scale, v.cull, v.texel_scale]);
        f(&mut out, &v.bmin.to_array());
        f(&mut out, &v.bmax.to_array());
        f(&mut out, &v.center.to_array());
        f(&mut out, &[v.radius]);
        f(&mut out, &v.frame_half);
        for x in [v.grid, v.res[0], v.res[1], v.mips, v.square] {
            out.extend_from_slice(&x.to_le_bytes());
        }
        f(&mut out, &v.leaf_tint);
        f(&mut out, &v.bark_tint);
        f(&mut out, &v.trans_tint);
        f(&mut out, &v.trans_tint.map(|t| IMPOSTOR_TRANS * t));
        assert!(out.len() - start <= RECORD);
        out.resize(start + RECORD, 0);
    }
    std::fs::write(path, out)?;
    Ok(())
}

// ------------------------------------------------------------------------------------- scenes

struct SceneStats {
    trees: usize,
    upright: usize,
    tilted: usize,
    per_variant: Vec<usize>,
    max_err: f32,
}

/// Position, uniform scale, yaw (radians, about +y) and the up axis the plant stands along
/// ((0, 1, 0) for all but what lies on the slope): the plant's matrix is
/// translate(pos) * arc(+y -> up) * rotate_y(yaw) * scale.
fn decompose(x: &Affine3A) -> (Vec3, f32, f32, Vec3) {
    let m = x.matrix3;
    let scale = m.x_axis.length();
    let up = Vec3::from(m.y_axis) / scale;
    let yaw = if up.y > 1.0 - 1e-6 {
        (-m.x_axis.z).atan2(m.x_axis.x)
    } else {
        let q = Quat::from_mat3a(&(m * (1.0 / scale)));
        let qy = Quat::from_rotation_arc(Vec3::Y, up.normalize()).inverse() * q;
        2.0 * qy.y.atan2(qy.w)
    };
    (Vec3::from(x.translation), scale, yaw, up)
}

fn recompose(pos: Vec3, scale: f32, yaw: f32, up: Vec3) -> Affine3A {
    let rot = if up.y > 1.0 - 1e-6 { Quat::from_rotation_y(yaw) } else { Quat::from_rotation_arc(Vec3::Y, up.normalize()) * Quat::from_rotation_y(yaw) };
    Affine3A::from_scale_rotation_translation(Vec3::splat(scale), rot, pos)
}

fn write_scene(path: &Path, world: &World, trees: &[TreeAsset], cat: &Catalog, radius: f32) -> Result<SceneStats> {
    let is_upright = |t: &TreeInstance| t.xform.matrix3.y_axis.y / t.xform.matrix3.x_axis.length() > 1.0 - 1e-6;
    let is_tree = |t: &TreeInstance| cat.variants[t.variant as usize].kind == Kind::Tree;
    // trees first, then the other upright plants, then what lies on the slope; the engine's
    // order within each
    let groups: [Vec<&TreeInstance>; 3] = [
        world.trees.iter().filter(|t| is_upright(t) && is_tree(t)).collect(),
        world.trees.iter().filter(|t| is_upright(t) && !is_tree(t)).collect(),
        world.trees.iter().filter(|t| !is_upright(t)).collect(),
    ];
    let (n_trees, n_upright, n_tilted) = (groups[0].len(), groups[0].len() + groups[1].len(), groups[2].len());
    let far = world.far_mask(FAR_RES, trees, cat);

    let mut f = std::io::BufWriter::with_capacity(1 << 22, std::fs::File::create(path)?);
    f.write_all(b"SISC")?;
    for v in [1u32, n_trees as u32, n_upright as u32, n_tilted as u32] {
        f.write_all(&v.to_le_bytes())?;
    }
    f.write_all(&radius.to_le_bytes())?;
    for v in [24u32, 32, FAR_RES as u32, 0, 0, 0] {
        f.write_all(&v.to_le_bytes())?;
    }
    let mut per_variant = vec![0usize; trees.len()];
    let mut max_err = 0.0f32;
    for (g, group) in groups.iter().enumerate() {
        for t in group {
            let (pos, scale, yaw, up) = decompose(&t.xform);
            let data = t.variant as u32 | (t.seed as u32) << 8 | (t.dry as u32 & 15) << 21 | (t.look as u32 & 15) << 28;
            per_variant[t.variant as usize] += 1;
            f.write_all(bytemuck::cast_slice(&[pos.x, pos.y, pos.z, scale, yaw]))?;
            if g == 2 {
                f.write_all(bytemuck::cast_slice(&[up.x, up.z]))?;
            }
            f.write_all(&data.to_le_bytes())?;
            // what a reader makes of the record against the engine's matrix, at the crown's top
            let back = recompose(pos, scale, yaw, if g == 2 { Vec3::new(up.x, (1.0 - up.x * up.x - up.z * up.z).max(0.0).sqrt(), up.z) } else { Vec3::Y });
            let top = trees[t.variant as usize].bmax;
            max_err = max_err.max((back.transform_point3(top) - t.xform.transform_point3(top)).length());
        }
    }
    f.write_all(&far)?;
    f.flush()?;
    Ok(SceneStats { trees: n_trees, upright: n_upright, tilted: n_tilted, per_variant, max_err })
}

// ------------------------------------------------------------------------------------ terrain

fn write_terrain(path: &Path, world: &World) -> Result<usize> {
    let m = &world.terrain;
    let n = m.grid as usize;
    if n == 0 || m.positions.len() != n * n * 3 {
        bail!("the terrain is not the engine's grid mesh");
    }
    let xs: Vec<f32> = (0..n).map(|i| m.positions[i * 3]).collect();
    let heights: Vec<f32> = (0..n * n).map(|k| m.positions[k * 3 + 1]).collect();
    let depth: Vec<f32> = (0..n * n).map(|k| m.uvs[k * 2]).collect();
    let bank: Vec<u8> = (0..n * n).map(|k| (m.uvs[k * 2 + 1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
    let mut f = std::io::BufWriter::with_capacity(1 << 22, std::fs::File::create(path)?);
    f.write_all(b"SITR")?;
    for v in [1u32, n as u32] {
        f.write_all(&v.to_le_bytes())?;
    }
    for v in [TERRAIN_HALF, NEAR_HALF] {
        f.write_all(&v.to_le_bytes())?;
    }
    f.write_all(&[0u8; 12])?;
    f.write_all(bytemuck::cast_slice(&xs))?;
    f.write_all(bytemuck::cast_slice(&heights))?;
    f.write_all(bytemuck::cast_slice(&depth))?;
    f.write_all(&bank)?;
    f.write_all(&vec![0u8; (4 - bank.len() % 4) % 4])?;
    f.flush()?;
    Ok(n)
}

// ---------------------------------------------------------------------------------- the path

/// The camera at each frame of the flight through `keys` (t, camera): Catmull-Rom through the
/// positions, yaw and pitch, never closer than 2.5 m to the ground or the water.
fn fly(keys: &[(f32, Cam)], frames: usize, world: &World) -> Vec<Cam> {
    // yaw unwound so the camera turns the short way from key to key
    let mut yaws = vec![keys[0].1.yaw];
    for k in 1..keys.len() {
        let prev = yaws[k - 1];
        let mut y = keys[k].1.yaw;
        while y - prev > 180.0 {
            y -= 360.0;
        }
        while y - prev < -180.0 {
            y += 360.0;
        }
        yaws.push(y);
    }
    let cr = |p0: f32, p1: f32, p2: f32, p3: f32, u: f32| 0.5 * ((2.0 * p1) + (-p0 + p2) * u + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * u * u + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * u * u * u);
    (0..frames)
        .map(|fr| {
            let t = fr as f32 / (frames - 1).max(1) as f32;
            let i = (0..keys.len() - 1).rev().find(|&i| keys[i].0 <= t).unwrap_or(0);
            let u = ((t - keys[i].0) / (keys[i + 1].0 - keys[i].0)).clamp(0.0, 1.0);
            let at = |k: isize| (i as isize + k).clamp(0, keys.len() as isize - 1) as usize;
            let (a, b, c, d) = (at(-1), at(0), at(1), at(2));
            let ch = |g: &dyn Fn(usize) -> f32| cr(g(a), g(b), g(c), g(d), u);
            let mut pos = Vec3::new(ch(&|k| keys[k].1.pos.x), ch(&|k| keys[k].1.pos.y), ch(&|k| keys[k].1.pos.z));
            pos.y = pos.y.max(world.surface_at(pos.x, pos.z) + 2.5);
            Cam { pos, yaw: ch(&|k| yaws[k]).rem_euclid(360.0), pitch: ch(&|k| keys[k].1.pitch) }
        })
        .collect()
}
