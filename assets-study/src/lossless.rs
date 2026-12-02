//! General-purpose compression of the BC block stream as it is (the picture does not change):
//! gzip, zstd and brotli as a browser gets them over HTTP, on the blocks as stored and on the
//! blocks with their fields split into planes (endpoints apart from indices), which is undone
//! exactly after decompression.

use crate::cache::{Cache, IMG_NAMES};
use crate::{Env, SET};
use anyhow::Result;
use std::path::Path;
use rayon::prelude::*;
use std::io::Write;

/// Blocks -> planes: per 8-byte half, its endpoint bytes and its index bytes each in a plane of
/// their own (BC4: 2 + 6, BC1: 4 + 4). `delta`: endpoints as the difference from the block before.
pub fn split(img: usize, data: &[u8], delta: bool) -> Vec<u8> {
    let n = data.len() / 16;
    let colour = img == 0 || img == 3;
    let eb = if colour { 4 } else { 2 }; // endpoint bytes of the second half
    let (mut a_end, mut a_idx, mut b_end, mut b_idx) = (Vec::with_capacity(n * 2), Vec::with_capacity(n * 6), Vec::with_capacity(n * eb), Vec::with_capacity(n * (8 - eb)));
    let mut prev = [0u8; 16];
    for b in data.chunks_exact(16) {
        let d = |i: usize| if delta { b[i].wrapping_sub(prev[i]) } else { b[i] };
        a_end.extend([d(0), d(1)]);
        a_idx.extend_from_slice(&b[2..8]);
        for i in 0..eb {
            b_end.push(d(8 + i));
        }
        b_idx.extend_from_slice(&b[8 + eb..16]);
        prev.copy_from_slice(b);
    }
    [a_end, a_idx, b_end, b_idx].concat()
}

pub fn unsplit(img: usize, planes: &[u8], delta: bool) -> Vec<u8> {
    let n = planes.len() / 16;
    let colour = img == 0 || img == 3;
    let eb = if colour { 4 } else { 2 };
    let (a_end, rest) = planes.split_at(n * 2);
    let (a_idx, rest) = rest.split_at(n * 6);
    let (b_end, b_idx) = rest.split_at(n * eb);
    let mut out = vec![0u8; n * 16];
    let mut prev = [0u8; 16];
    for k in 0..n {
        let b = &mut out[k * 16..k * 16 + 16];
        b[0] = a_end[k * 2];
        b[1] = a_end[k * 2 + 1];
        b[2..8].copy_from_slice(&a_idx[k * 6..k * 6 + 6]);
        b[8..8 + eb].copy_from_slice(&b_end[k * eb..(k + 1) * eb]);
        b[8 + eb..16].copy_from_slice(&b_idx[k * (8 - eb)..(k + 1) * (8 - eb)]);
        if delta {
            for i in [0usize, 1].into_iter().chain(8..8 + eb) {
                b[i] = b[i].wrapping_add(prev[i]);
            }
        }
        prev.copy_from_slice(b);
    }
    out
}

pub fn gzip(d: &[u8]) -> usize {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    e.write_all(d).unwrap();
    e.finish().unwrap().len()
}

/// zstd at `level` with a window of 2^`wlog` bytes (browsers accept up to 2^23 as a
/// Content-Encoding).
pub fn zstd_bytes(d: &[u8], level: i32, wlog: u32) -> Vec<u8> {
    let mut c = zstd::bulk::Compressor::new(level).unwrap();
    c.set_parameter(zstd::zstd_safe::CParameter::WindowLog(wlog)).unwrap();
    if wlog > 27 {
        c.set_parameter(zstd::zstd_safe::CParameter::EnableLongDistanceMatching(true)).unwrap();
    }
    c.compress(d).unwrap()
}

pub fn brotli_bytes(d: &[u8], quality: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut w = brotli::CompressorWriter::new(&mut out, 1 << 16, quality, 24);
        w.write_all(d).unwrap();
    }
    out
}

pub const CODECS: [&str; 5] = ["gzip -9", "zstd -19", "zstd -22 (128 MB window)", "brotli -9", "brotli -11"];
pub const FORMS: [&str; 3] = ["blocks as stored", "fields split", "fields split, endpoints as differences"];

fn pack(codec: usize, d: &[u8]) -> usize {
    match codec {
        0 => gzip(d),
        1 => zstd_bytes(d, 19, 23).len(),
        2 => zstd_bytes(d, 22, 27).len(),
        3 => brotli_bytes(d, 9).len(),
        _ => brotli_bytes(d, 11).len(),
    }
}

/// One row per (variant, image, level, form, codec): its size. Written to work/lossless.tsv and
/// read by the recipes.
pub fn run(env: &Env, names: &[&str], tag: &str) -> Result<()> {
    let caches: Vec<Cache> = names.iter().map(|n| Cache::open(&crate::cache::find(&env.cache_dir, n)?, true)).collect::<Result<_>>()?;
    // the split is exact
    for c in &caches {
        for r in c.regions.iter().filter(|r| r.level == c.mips.saturating_sub(2)) {
            for delta in [false, true] {
                assert!(unsplit(r.img, &split(r.img, c.bytes_of(r), delta), delta) == c.bytes_of(r), "split is not exact");
            }
        }
    }
    let mut tasks = Vec::new();
    for (ci, c) in caches.iter().enumerate() {
        for (ri, _) in c.regions.iter().enumerate() {
            for form in 0..3 {
                for codec in 0..CODECS.len() {
                    // (the larger set: only the form and codecs the recipes use)
                    if names.len() > SET.len() && (form != 1 || (codec != 1 && codec != 4)) {
                        continue;
                    }
                    tasks.push((ci, ri, form, codec));
                }
            }
        }
    }
    let t = std::time::Instant::now();
    let sizes: Vec<usize> = tasks
        .par_iter()
        .map(|&(ci, ri, form, codec)| {
            let c = &caches[ci];
            let r = &c.regions[ri];
            let d = c.bytes_of(r);
            match form {
                0 => pack(codec, d),
                1 => pack(codec, &split(r.img, d, false)),
                _ => pack(codec, &split(r.img, d, true)),
            }
        })
        .collect();
    println!("compressed {} streams in {:.0}s", tasks.len(), t.elapsed().as_secs_f32());
    let mut tsv = String::from("variant\timg\tlevel\traw\tform\tcodec\tbytes\n");
    for (k, &(ci, ri, form, codec)) in tasks.iter().enumerate() {
        let r = &caches[ci].regions[ri];
        tsv += &format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\n", caches[ci].name, r.img, r.level, r.bytes, form, codec, sizes[k]);
    }
    std::fs::write(env.out.join(format!("lossless{tag}.tsv")), tsv)?;

    // tables: the whole set by form and codec; by image; by level
    let total_raw: usize = caches.iter().map(|c| c.total_bytes()).sum();
    let sum = |f: &dyn Fn(usize, usize, usize, usize) -> bool| -> usize { tasks.iter().zip(&sizes).filter(|(t, _)| f(t.0, t.1, t.2, t.3)).map(|(_, s)| *s).sum() };
    let mut md = format!("Set of {} variants: {:.1} MB of BC blocks.\n\n| form | {} |\n|---|{}\n", caches.len(), total_raw as f64 / 1e6, CODECS.join(" | "), "---|".repeat(CODECS.len()));
    for form in 0..3 {
        md += &format!("| {} |", FORMS[form]);
        for codec in 0..CODECS.len() {
            let s = sum(&|_, _, f, c| f == form && c == codec);
            md += &format!(" {:.1} MB ({:.0}%) |", s as f64 / 1e6, 100.0 * s as f64 / total_raw as f64);
        }
        md += "\n";
    }
    md += "\nBy image (fields split; brotli -11), share of that image's BC bytes:\n\n| variant | ";
    md += &IMG_NAMES.join(" | ");
    md += " | all |\n|---|---|---|---|---|---|\n";
    for (ci, c) in caches.iter().enumerate() {
        md += &format!("| {} |", c.name);
        for img in 0..4 {
            let raw: usize = c.regions.iter().filter(|r| r.img == img).map(|r| r.bytes).sum();
            let s = sum(&|a, ri, f, cd| a == ci && c.regions[ri].img == img && f == 1 && cd == 4);
            md += &format!(" {:.0}% |", 100.0 * s as f64 / raw as f64);
        }
        let s = sum(&|a, _, f, cd| a == ci && f == 1 && cd == 4);
        md += &format!(" {:.1} of {:.1} MB ({:.0}%) |\n", s as f64 / 1e6, c.total_bytes() as f64 / 1e6, 100.0 * s as f64 / c.total_bytes() as f64);
    }
    md += "\nBy level (the set; fields split):\n\n| level | BC MB | zstd -19 MB | brotli -11 MB |\n|---|---|---|---|\n";
    for level in 0..5u32 {
        // an atlas level: the colour images' level and the visibility level that goes with it
        let in_level = |c: &Cache, ri: usize| {
            let r = &c.regions[ri];
            r.level == level
        };
        let raw: usize = caches.iter().flat_map(|c| c.regions.iter().filter(|r| r.level == level)).map(|r| r.bytes).sum();
        let z = sum(&|a, ri, f, cd| in_level(&caches[a], ri) && f == 1 && cd == 1);
        let b = sum(&|a, ri, f, cd| in_level(&caches[a], ri) && f == 1 && cd == 4);
        md += &format!("| {level} | {:.2} | {:.2} | {:.2} |\n", raw as f64 / 1e6, z as f64 / 1e6, b as f64 / 1e6);
    }

    // how fast it comes back (one thread, this machine's CPU)
    let c = &caches[0];
    let r = c.region(0, 0).unwrap();
    let plain = split(0, c.bytes_of(r), false);
    let z = zstd_bytes(&plain, 19, 23);
    let b = brotli_bytes(&plain, 11);
    let t = std::time::Instant::now();
    let dz = zstd::bulk::decompress(&z, plain.len())?;
    let tz = t.elapsed().as_secs_f64();
    let t = std::time::Instant::now();
    let mut db = Vec::with_capacity(plain.len());
    std::io::copy(&mut brotli::Decompressor::new(&b[..], 1 << 16), &mut db)?;
    let tb = t.elapsed().as_secs_f64();
    let t = std::time::Instant::now();
    let back = unsplit(0, &dz, false);
    let tu = t.elapsed().as_secs_f64();
    assert!(db == plain && back == c.bytes_of(r));
    let mb = plain.len() as f64 / 1e6;
    md += &format!(
        "\nDecoding {:.1} MB of blocks on one CPU thread (native code; WebAssembly is slower): zstd {:.0} MB/s, brotli {:.0} MB/s, putting the fields back {:.0} MB/s.\n",
        mb,
        mb / tz,
        mb / tb,
        mb / tu
    );
    println!("{md}");
    std::fs::write(env.out.join(format!("lossless{tag}.md")), md)?;
    Ok(())
}

/// A harness pack (web/README.md) as a server would send it compressed: every file of `src`
/// hard-linked into `dst` as it is, and beside each atlas, terrain, scene and plants file its
/// brotli (`.br`, quality 11, 16 MB window) and zstd (`.zst`, level 19, 8 MB window: the most a
/// browser accepts) encodings, for the study's server (`serve_enc.py`) to send with
/// `Content-Encoding`. Writes `dst/encodings.json` (sizes) as well.
pub fn encode_pack(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(src)?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    for f in &files {
        let to = dst.join(f.file_name().unwrap());
        if !to.exists() {
            std::fs::hard_link(f, &to).or_else(|_| std::fs::copy(f, &to).map(|_| ()))?;
        }
    }
    let todo: Vec<&std::path::PathBuf> = files
        .iter()
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            (n.starts_with("atlas_") || n.starts_with("scene_") || n == "terrain.bin" || n == "plants.bin") && n.ends_with(".bin")
        })
        .collect();
    let t = std::time::Instant::now();
    let rows: Vec<(String, usize, usize, usize, f64, f64)> = todo
        .par_iter()
        .map(|p| {
            let d = std::fs::read(p).unwrap();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            let br = brotli_bytes(&d, 11);
            let z = zstd_bytes(&d, 19, 23);
            std::fs::write(dst.join(format!("{name}.br")), &br).unwrap();
            std::fs::write(dst.join(format!("{name}.zst")), &z).unwrap();
            // decode time on one thread
            let t0 = std::time::Instant::now();
            let mut back = Vec::with_capacity(d.len());
            std::io::copy(&mut brotli::Decompressor::new(&br[..], 1 << 16), &mut back).unwrap();
            let tb = t0.elapsed().as_secs_f64();
            assert!(back == d, "{name}: brotli round trip");
            let t0 = std::time::Instant::now();
            let back = zstd::stream::decode_all(&z[..]).unwrap();
            let tz = t0.elapsed().as_secs_f64();
            assert!(back == d, "{name}: zstd round trip");
            println!("{name}: {} -> brotli {} zstd {}", d.len(), br.len(), z.len());
            (name, d.len(), br.len(), z.len(), tb, tz)
        })
        .collect();
    let mut json = String::from("{\n");
    for (i, (n, raw, br, z, tb, tz)) in rows.iter().enumerate() {
        json += &format!("  \"{n}\": {{\"bytes\": {raw}, \"br\": {br}, \"zst\": {z}, \"br_decode_s\": {tb:.4}, \"zst_decode_s\": {tz:.4}}}{}\n", if i + 1 < rows.len() { "," } else { "" });
    }
    json += "}\n";
    std::fs::write(dst.join("encodings.json"), json)?;
    println!("encoded {} files in {:.0}s", rows.len(), t.elapsed().as_secs_f32());
    Ok(())
}
