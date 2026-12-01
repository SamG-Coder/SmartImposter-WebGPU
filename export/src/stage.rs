//! `stage`: build the private staging folder the desktop engine and the `pack` step work in.
//!
//! `<stage>/assets/species` gets one single-variant species pack (.mtree + .json) per chosen
//! variant, cut from the shared assets (read only); the texture paths in the .json become
//! absolute, so the textures themselves stay where they are. The erosion cache (the terrain) and,
//! unless `--no-tex-cache`, the engine's BC7 texture cache are copied in so the first desktop run
//! does not simulate or encode them again.

use crate::{asset, Args};
use anyhow::{bail, Context, Result};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The default set: eight temperate variants, one per species.
pub const DEFAULT_VARIANTS: [&str; 8] = [
    "Tree_English_Oak_Forest_01_A",
    "Tree_European_Beech_01_B",
    "Tree_Silver_Birch_01_A",
    "Tree_Norway_Spruce_01_A",
    "Tree_Baltic_Pine_01_C",
    "Tree_Common_Hazel_01_B",
    "Shrub_Heather_01_A",
    "Wild_Grass_Patch_A",
];

pub fn run(args: &Args) -> Result<()> {
    let assets = args.path("--assets")?;
    let stage = args.path("--stage")?;
    if stage.starts_with(&assets) || assets.starts_with(&stage) {
        bail!("the staging folder must be apart from the shared assets");
    }
    let wanted: Vec<String> = match args.get("--variants") {
        Some(v) => v.split(',').map(|s| s.trim().to_string()).collect(),
        None => DEFAULT_VARIANTS.iter().map(|s| s.to_string()).collect(),
    };
    let species_dir = assets.join("species");
    let out_dir = stage.join("assets").join("species");
    std::fs::create_dir_all(&out_dir)?;
    // (a staging folder made for another set: its packs go, or the engine would grow them too)
    for e in std::fs::read_dir(&out_dir)?.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "json" || x == "mtree") {
            std::fs::remove_file(p)?;
        }
    }

    let mut jsons: Vec<PathBuf> = std::fs::read_dir(&species_dir)
        .with_context(|| format!("reading {}", species_dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    jsons.sort();
    let mut found = vec![false; wanted.len()];
    for json in &jsons {
        let text = std::fs::read_to_string(json)?;
        let mut j: serde_json::Value = serde_json::from_str(&text).with_context(|| format!("parsing {}", json.display()))?;
        let names: Vec<String> = j["variants"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
        let keep: Vec<usize> = (0..names.len()).filter(|&k| wanted.contains(&names[k])).collect();
        if keep.is_empty() {
            continue;
        }
        if keep.len() > 1 {
            bail!("{}: more than one variant of a species was asked for; the set is one variant per species", json.display());
        }
        let k = keep[0];
        found[wanted.iter().position(|w| *w == names[k]).unwrap()] = true;
        let stem = json.file_stem().unwrap().to_string_lossy().into_owned();
        let pack = asset::load(&json.with_extension("mtree").to_string_lossy())?;
        let tree = pack.trees.iter().find(|t| t.name == names[k]).with_context(|| format!("{} is not in {stem}.mtree", names[k]))?;

        // only the meshes this variant places, renumbered
        let mut remap = vec![u32::MAX; pack.meshes.len()];
        let mut meshes = Vec::new();
        for p in &tree.parts {
            if remap[p.mesh as usize] == u32::MAX {
                remap[p.mesh as usize] = meshes.len() as u32;
                meshes.push(&pack.meshes[p.mesh as usize]);
            }
        }
        let mtree = out_dir.join(format!("{stem}.mtree"));
        write_mtree(&mtree, &meshes, tree, &remap)?;

        // the .json: this variant only, textures by absolute path
        j["variants"] = serde_json::json!([names[k]]);
        if let Some(h) = j["height"].as_array().and_then(|a| a.get(k)).cloned() {
            j["height"] = serde_json::json!([h]);
        }
        if let Some(tex) = j["textures"].as_object_mut() {
            for (_, v) in tex.iter_mut() {
                if let Some(rel) = v.as_str() {
                    let abs = normalize(&species_dir.join(rel.replace('\\', "/")));
                    *v = serde_json::Value::String(abs.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        std::fs::write(out_dir.join(format!("{stem}.json")), serde_json::to_string_pretty(&j)?)?;
        let tris: u64 = tree.parts.iter().map(|p| pack.meshes[p.mesh as usize].tri_count() as u64).sum();
        println!(
            "{:<34} {:>5} parts, {:>3} meshes, {:>6.2}M triangles placed -> {} ({:.1} MB)",
            names[k],
            tree.parts.len(),
            meshes.len(),
            tris as f64 / 1e6,
            mtree.display(),
            std::fs::metadata(&mtree)?.len() as f64 / 1e6
        );
    }
    for (w, f) in wanted.iter().zip(&found) {
        if !f {
            bail!("variant {w} is in no species pack of {}", species_dir.display());
        }
    }

    // the terrain's erosion run and the engine's encoded textures: copied, never linked
    let cache_out = stage.join("assets").join("cache");
    std::fs::create_dir_all(&cache_out)?;
    for e in std::fs::read_dir(assets.join("cache"))?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("erosion_") && name.ends_with(".bin") {
            copy_if_new(&e.path(), &cache_out.join(&name))?;
        }
    }
    if !args.0.iter().any(|a| a == "--no-tex-cache") {
        let (src, dst) = (assets.join("cache").join("tex"), cache_out.join("tex"));
        if src.is_dir() {
            std::fs::create_dir_all(&dst)?;
            let mut n = 0;
            for e in std::fs::read_dir(&src)?.flatten() {
                n += copy_if_new(&e.path(), &dst.join(e.file_name()))? as u32;
            }
            println!("texture cache: {n} files copied to {}", dst.display());
        }
    }
    println!("staged {} variants in {}", wanted.len(), stage.display());
    Ok(())
}

fn copy_if_new(src: &Path, dst: &Path) -> Result<bool> {
    if let (Ok(a), Ok(b)) = (std::fs::metadata(src), std::fs::metadata(dst)) {
        if a.len() == b.len() {
            return Ok(false);
        }
    }
    std::fs::copy(src, dst).with_context(|| format!("copying {}", src.display()))?;
    Ok(true)
}

/// `a/b/../c` -> `a/c` (the paths in the species .json climb out of `species`).
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// One plant as an .mtree v2 file (src/asset.rs, tools/mtree_io.py).
fn write_mtree(path: &Path, meshes: &[&asset::MeshData], tree: &asset::TreeAsset, remap: &[u32]) -> Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let string = |f: &mut std::io::BufWriter<std::fs::File>, s: &str| -> Result<()> {
        f.write_all(&(s.len() as u32).to_le_bytes())?;
        f.write_all(s.as_bytes())?;
        Ok(())
    };
    f.write_all(b"MTRE")?;
    f.write_all(&2u32.to_le_bytes())?;
    f.write_all(&(meshes.len() as u32).to_le_bytes())?;
    for m in meshes {
        string(&mut f, &m.name)?;
        f.write_all(&m.vertex_count().to_le_bytes())?;
        f.write_all(&m.tri_count().to_le_bytes())?;
        f.write_all(bytemuck::cast_slice(&m.positions))?;
        f.write_all(bytemuck::cast_slice(&m.normals))?;
        f.write_all(bytemuck::cast_slice(&m.uvs))?;
        f.write_all(bytemuck::cast_slice(&m.indices))?;
        f.write_all(&m.materials)?; // (already padded to a multiple of 4)
    }
    f.write_all(&1u32.to_le_bytes())?;
    string(&mut f, &tree.name)?;
    for v in [tree.bmin, tree.bmax] {
        f.write_all(bytemuck::cast_slice(&v.to_array()))?;
    }
    f.write_all(&(tree.parts.len() as u32).to_le_bytes())?;
    for p in &tree.parts {
        f.write_all(&remap[p.mesh as usize].to_le_bytes())?;
        let (m, t) = (p.xform.matrix3, p.xform.translation);
        // rows of the 3x4 (asset.rs reads them back into columns)
        let rows = [m.x_axis.x, m.y_axis.x, m.z_axis.x, t.x, m.x_axis.y, m.y_axis.y, m.z_axis.y, t.y, m.x_axis.z, m.y_axis.z, m.z_axis.z, t.z];
        f.write_all(bytemuck::cast_slice(&rows))?;
    }
    f.flush()?;
    Ok(())
}
