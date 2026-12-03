//! The desktop engine's impostor cache files (src/atlas.rs), read-only, and what the engine knows
//! about a variant that the cache does not hold (its bounding sphere and square frame, from the
//! species' .mtree and .json as src/catalog.rs and src/renderer.rs work them out).

use anyhow::{bail, Context, Result};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const MAGIC: &[u8; 8] = b"SIIMP\0\0\x03";
pub const HEADER: usize = 8 + 8 + 5 * 4;
pub const IMG_NAMES: [&str; 4] = ["albedo+AO", "normal", "depth+cov", "visibility"];

#[derive(Clone, Copy, Debug)]
pub struct Region {
    /// 0 albedo+AO (BC3), 1 normal (BC5), 2 depth+coverage (BC5), 3 visibility (BC3, half res)
    pub img: usize,
    /// level in that image's own chain
    pub level: u32,
    pub size: [u32; 2],
    pub offset: usize,
    pub bytes: usize,
}

/// src/atlas.rs `layout`.
pub fn layout(grid: u32, res: [u32; 2], mips: u32) -> Vec<Region> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    let mut push = |img: usize, src_level: u32, level: u32| {
        let s = [(grid * res[0]) >> src_level, (grid * res[1]) >> src_level];
        let bytes = (s[0] as usize / 4) * (s[1] as usize / 4) * 16;
        out.push(Region { img, level, size: s, offset, bytes });
        offset += bytes;
    };
    for level in 0..mips {
        for img in 0..3 {
            push(img, level, level);
        }
    }
    for level in 1..mips {
        push(3, level, level - 1);
    }
    out
}

pub struct Cache {
    pub name: String,
    pub path: PathBuf,
    pub grid: u32,
    pub res: [u32; 2],
    pub mips: u32,
    pub regions: Vec<Region>,
    /// the BC block stream (empty when only the header was read)
    pub stream: Vec<u8>,
}

impl Cache {
    pub fn open(path: &Path, with_stream: bool) -> Result<Cache> {
        let mut f = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let mut h = [0u8; HEADER];
        f.read_exact(&mut h)?;
        if &h[..8] != MAGIC {
            bail!("{}: not an impostor cache file of this version", path.display());
        }
        let u = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
        let (grid, res, mips, len) = (u(16), [u(20), u(24)], u(28), u(32) as usize);
        let regions = layout(grid, res, mips);
        let want: usize = regions.iter().map(|r| r.bytes).sum();
        if want != len {
            bail!("{}: stream of {len} bytes, layout says {want}", path.display());
        }
        let mut stream = Vec::new();
        if with_stream {
            stream = vec![0u8; len];
            f.read_exact(&mut stream)?;
        }
        let stem = path.file_stem().unwrap().to_string_lossy();
        // "<name>-<16 hex digits of the bake key>"
        let name = stem.rsplit_once('-').map(|(a, _)| a.to_string()).unwrap_or(stem.to_string());
        Ok(Cache { name, path: path.to_path_buf(), grid, res, mips, regions, stream })
    }

    pub fn region(&self, img: usize, level: u32) -> Option<&Region> {
        self.regions.iter().find(|r| r.img == img && r.level == level)
    }
    pub fn bytes_of(&self, r: &Region) -> &[u8] {
        &self.stream[r.offset..r.offset + r.bytes]
    }
    pub fn total_bytes(&self) -> usize {
        self.regions.iter().map(|r| r.bytes).sum()
    }
}

/// Every cache file in `dir`, sorted by name.
pub fn list(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("listing {}", dir.display()))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "bc"))
        .collect();
    v.sort();
    Ok(v)
}

/// The cache file of the variant called `name` (exactly, before the key).
pub fn find(dir: &Path, name: &str) -> Result<PathBuf> {
    for p in list(dir)? {
        let stem = p.file_stem().unwrap().to_string_lossy().to_string();
        if stem.rsplit_once('-').map(|(a, _)| a) == Some(name) {
            return Ok(p);
        }
    }
    bail!("no cache file for {name} in {}", dir.display())
}

/// What the renderer knows about a variant (renderer.rs ImpostorInfo).
#[derive(Clone, Copy, Debug)]
pub struct Meta {
    pub centre: [f32; 3],
    pub radius: f32,
    pub bmin: [f32; 3],
    pub bmax: [f32; 3],
    /// texels across the square frame of the bounding sphere
    pub square: u32,
    pub lod_scale: f32,
    pub height: f32,
}

impl Meta {
    /// metres per level-0 texel
    pub fn texel(&self) -> f32 {
        2.0 * self.radius / self.square as f32
    }
}

struct Rd<R: Read + Seek> {
    f: R,
}
impl<R: Read + Seek> Rd<R> {
    fn u32(&mut self) -> Result<u32> {
        let mut b = [0u8; 4];
        self.f.read_exact(&mut b)?;
        Ok(u32::from_le_bytes(b))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn string(&mut self) -> Result<String> {
        let n = self.u32()? as usize;
        let mut b = vec![0u8; n];
        self.f.read_exact(&mut b)?;
        Ok(String::from_utf8_lossy(&b).into_owned())
    }
    fn skip(&mut self, n: u64) -> Result<()> {
        self.f.seek(SeekFrom::Current(n as i64))?;
        Ok(())
    }
}

/// The trees of an .mtree file: (name, bmin, bmax). The meshes are skipped (src/asset.rs load).
fn mtree_trees(path: &Path) -> Result<Vec<(String, [f32; 3], [f32; 3])>> {
    let f = std::io::BufReader::new(std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?);
    let mut r = Rd { f };
    let mut magic = [0u8; 4];
    r.f.read_exact(&mut magic)?;
    if &magic != b"MTRE" {
        bail!("{}: not an .mtree file", path.display());
    }
    let version = r.u32()?;
    let meshes = r.u32()?;
    for _ in 0..meshes {
        let _ = r.string()?;
        let v = r.u32()? as u64;
        let t = r.u32()? as u64;
        let uv = if version >= 2 { v * 8 } else { 0 };
        r.skip(v * 24 + uv + t * 12 + t.div_ceil(4) * 4)?;
    }
    let trees = r.u32()?;
    let mut out = Vec::new();
    for _ in 0..trees {
        let name = r.string()?;
        let mut b = [0f32; 6];
        for x in &mut b {
            *x = r.f32()?;
        }
        let parts = r.u32()? as u64;
        r.skip(parts * 52)?;
        out.push((name, [b[0], b[1], b[2]], [b[3], b[4], b[5]]));
    }
    Ok(out)
}

/// The variant's numbers, from the species packs under `assets` (species, species_snow,
/// species_palm). Follows catalog.rs (lod_for, texel_scale) and renderer.rs (res_for) with the
/// default impostor settings (texel 0.055 m, max_res 448).
pub fn meta(assets: &Path, name: &str) -> Result<Meta> {
    for sub in ["species", "species_snow", "species_palm"] {
        let Ok(rd) = std::fs::read_dir(assets.join(sub)) else { continue };
        let mut jsons: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
        jsons.sort();
        // the species whose name starts the variant's first (they are few; the rest only if needed)
        jsons.sort_by_key(|p| !name.starts_with(p.file_stem().unwrap().to_string_lossy().as_ref()));
        for json in jsons {
            let text = std::fs::read_to_string(&json)?;
            let kind = text.split("\"kind\"").nth(1).and_then(|s| s.split('"').nth(1)).unwrap_or("tree").to_string();
            for (n, lo, hi) in mtree_trees(&json.with_extension("mtree"))? {
                if n != name {
                    continue;
                }
                let d = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
                let radius = 0.5 * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let height = d[1];
                let lod_for = |h: f32| (h / 16.0).clamp(0.25, 1.2);
                let mut lod_scale = lod_for(height);
                if kind == "rock" {
                    lod_scale = lod_for(d[0].max(d[1]).max(d[2]));
                }
                let texel_scale = if kind == "grass" { 1.6 } else { 1.0 };
                if kind == "grass" {
                    lod_scale = lod_scale.max(0.4);
                }
                let r = (2.0 * (radius / texel_scale) / (0.055 * lod_scale.max(0.35))).round() as u32;
                let square = (r.div_ceil(32) * 32).clamp(32, 448);
                let pad = 0.05;
                return Ok(Meta {
                    centre: [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5],
                    radius,
                    bmin: [lo[0] - pad, lo[1] - pad, lo[2] - pad],
                    bmax: [hi[0] + pad, hi[1] + pad, hi[2] + pad],
                    square,
                    lod_scale,
                    height,
                });
            }
        }
    }
    bail!("{name}: not found in the species packs under {}", assets.display())
}
