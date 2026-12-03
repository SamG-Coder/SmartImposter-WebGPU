//! `textures`: the mesh materials of the staged species, for techniques that draw real geometry.
//!
//!   si_web_export textures --stage web\stage --out web\packs\temperate8 [--max 2048]
//!
//! Per species its four source maps (tools/megaplant_to_mtree.py: foliage colour + alpha, foliage
//! normal + translucency, bark colour, bark normal + occlusion + height), shrunk to `--max`
//! texels a side as the desktop does (SI_TEX_MAX, 2048), with a full mip chain (colour averaged
//! in linear light), each level BC7 with the desktop's own encoder (src/bc7.rs). Written as
//! `tex_<species>.bin` (web/README.md, "Pack format") and listed in `textures.json`.

#[path = "../../desktop/src/bc7.rs"]
mod bc7;

use crate::Args;
use anyhow::{bail, Context, Result};
use std::io::Write;
use std::path::Path;

const SLOTS: [(&str, bool); 4] = [("foliage_ca", true), ("foliage_nt", false), ("bark_c", true), ("bark_nah", false)];

fn decode_rgba(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let mut dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf)?;
    let px = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => px.chunks(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        other => bail!("{}: unsupported PNG colour type {other:?}", path.display()),
    };
    Ok((info.width, info.height, rgba))
}

/// Half the size (2x2 box). Colour is averaged in linear light when `srgb`; alpha always linear.
fn half(w: u32, h: u32, px: &[u8], srgb: bool) -> (u32, u32, Vec<u8>) {
    let to_lin: Vec<f32> = (0..256)
        .map(|c| {
            let c = c as f32 / 255.0;
            if !srgb {
                c
            } else if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        })
        .collect();
    let to_8 = |v: f32| -> u8 {
        let v = v.clamp(0.0, 1.0);
        let e = if !srgb {
            v
        } else if v <= 0.0031308 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (e * 255.0 + 0.5) as u8
    };
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut dst = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let xs = [(2 * x).min(w - 1), (2 * x + 1).min(w - 1)];
            let ys = [(2 * y).min(h - 1), (2 * y + 1).min(h - 1)];
            for c in 0..4 {
                let mut sum = 0.0;
                for yy in ys {
                    for xx in xs {
                        let v = px[((yy * w + xx) * 4 + c) as usize];
                        sum += if c == 3 { v as f32 / 255.0 } else { to_lin[v as usize] };
                    }
                }
                let a = sum / 4.0;
                dst[((y * nw + x) * 4 + c) as usize] = if c == 3 { (a * 255.0 + 0.5) as u8 } else { to_8(a) };
            }
        }
    }
    (nw, nh, dst)
}

/// BC7 blocks of an image, encoded in bands of block rows on every core.
fn encode(w: u32, h: u32, px: &[u8]) -> Vec<u8> {
    let rows = h.div_ceil(4) as usize;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(rows.max(1));
    let per = rows.div_ceil(threads);
    let mut bands: Vec<Vec<u8>> = vec![Vec::new(); threads];
    std::thread::scope(|s| {
        for (k, band) in bands.iter_mut().enumerate() {
            s.spawn(move || {
                let (y0, y1) = ((k * per * 4) as u32, (((k + 1) * per * 4) as u32).min(h));
                if y0 < y1 {
                    *band = bc7::encode_image(w, y1 - y0, &px[(y0 * w * 4) as usize..(y1 * w * 4) as usize]);
                }
            });
        }
    });
    bands.concat()
}

pub fn run(args: &Args) -> Result<()> {
    let stage = args.path("--stage")?;
    let out = args.path("--out")?;
    let max: u32 = args.get("--max").and_then(|v| v.parse().ok()).unwrap_or(2048);
    std::fs::create_dir_all(&out)?;
    let dir = stage.join("assets").join("species");
    let mut jsons: Vec<_> = std::fs::read_dir(&dir)?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    jsons.sort();
    let mut list = Vec::new();
    for json in &jsons {
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(json)?)?;
        let species = j["species"].as_str().unwrap_or("?").to_string();
        let file = format!("tex_{species}.bin");
        let t0 = std::time::Instant::now();
        // slot, width, height, levels (largest first)
        let mut texs: Vec<(u32, u32, u32, bool, Vec<Vec<u8>>)> = Vec::new();
        let mut lum = 0.0f64;
        for (slot, (key, srgb)) in SLOTS.iter().enumerate() {
            let Some(p) = j["textures"][key].as_str() else { continue };
            let p = if Path::new(p).is_absolute() { Path::new(p).to_path_buf() } else { dir.join(p) };
            if !p.exists() {
                println!("  {species}: {key} not found at {}", p.display());
                continue;
            }
            let (mut w, mut h, mut px) = decode_rgba(&p)?;
            while w.max(h) > max && w >= 2 && h >= 2 {
                (w, h, px) = half(w, h, &px, *srgb);
            }
            if slot == 0 {
                // mean linear luminance of the opaque leaf texels (all texels when the alpha
                // channel is empty): the desktop scales every species' foliage to one brightness
                // with it (textures.rs stats, FOLIAGE_LUMINANCE)
                let has_alpha = px.chunks_exact(4).any(|c| c[3] > 128);
                let (mut s, mut n) = (0.0f64, 0u64);
                for c in px.chunks_exact(4).filter(|c| !has_alpha || c[3] > 128) {
                    let l = |v: u8| {
                        let v = v as f64 / 255.0;
                        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
                    };
                    s += 0.2126 * l(c[0]) + 0.7152 * l(c[1]) + 0.0722 * l(c[2]);
                    n += 1;
                }
                lum = if n > 0 { s / n as f64 } else { 0.0 };
            }
            let mut levels = Vec::new();
            let (mut lw, mut lh, mut lpx) = (w, h, px);
            loop {
                levels.push(encode(lw, lh, &lpx));
                if lw == 1 && lh == 1 {
                    break;
                }
                (lw, lh, lpx) = half(lw, lh, &lpx, *srgb);
            }
            texs.push((slot as u32, w, h, *srgb, levels));
        }
        let mut f = std::io::BufWriter::new(std::fs::File::create(out.join(&file))?);
        f.write_all(b"SITX")?;
        for v in [1u32, texs.len() as u32, 0] {
            f.write_all(&v.to_le_bytes())?;
        }
        let mut offset = 16 + texs.len() as u64 * 40;
        for (slot, w, h, srgb, levels) in &texs {
            let bytes: u64 = levels.iter().map(|l| l.len() as u64).sum();
            for v in [*slot, *w, *h, levels.len() as u32, *srgb as u32, 0] {
                f.write_all(&v.to_le_bytes())?;
            }
            f.write_all(&offset.to_le_bytes())?;
            f.write_all(&bytes.to_le_bytes())?;
            offset += bytes;
        }
        for (_, _, _, _, levels) in &texs {
            for l in levels {
                f.write_all(l)?;
            }
        }
        f.flush()?;
        println!("  {species:<24} {} maps, {:.1} MB, foliage luminance {lum:.3} ({:.1}s)", texs.len(), offset as f64 / 1e6, t0.elapsed().as_secs_f32());
        list.push(serde_json::json!({
            "species": species, "file": file, "bytes": offset, "foliage_luminance": lum,
            "maps": texs.iter().map(|t| serde_json::json!({ "slot": SLOTS[t.0 as usize].0, "width": t.1, "height": t.2, "levels": t.4.len(), "srgb": t.3 })).collect::<Vec<_>>(),
        }));
    }
    std::fs::write(out.join("textures.json"), serde_json::to_string_pretty(&serde_json::json!({ "format": 1, "encoding": "BC7 RGBA", "species": list }))?)?;
    Ok(())
}
