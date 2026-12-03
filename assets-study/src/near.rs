//! How small the near technique's reduced meshes (`near_NN.bin`, web/tools/near_lods.py on the
//! near session's branch) can be made: lossless (general-purpose compression, the arrays split
//! into streams, floats with their bytes shuffled, indices narrowed and delta coded) and with a
//! stated error (positions and texture coordinates quantised). The mesh textures
//! (`tex_<species>.bin`, BC7) are measured losslessly.
//!
//! Format (near_lods.py): "SINR", u32 version, meshes, parts, levels, vertices, indices, f32, f32,
//! u32 0 (40 bytes); meshes x 24 bytes; levels x 16 (u32 first index, u32 count, u32 base vertex,
//! f32 cell); parts x 56; vertices x 24 (f32 x 3 position, u8 oct x y, u8 flags, u8 cover, f32 x 2
//! uv); indices u32 (relative to the level's base vertex).

use crate::lossless::{brotli_bytes, zstd_bytes};
use crate::Env;
use anyhow::{bail, Result};
use rayon::prelude::*;
use std::path::Path;

struct Near {
    head: Vec<u8>,
    /// (first index, count, base vertex, cell)
    levels: Vec<(u32, u32, u32, f32)>,
    /// per vertex
    pos: Vec<[f32; 3]>,
    oct: Vec<[u8; 4]>,
    uv: Vec<[f32; 2]>,
    idx: Vec<u32>,
    bytes: usize,
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn f32_at(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

fn read(p: &Path) -> Result<Near> {
    let b = std::fs::read(p)?;
    if &b[..4] != b"SINR" || u32_at(&b, 4) != 1 {
        bail!("{}: not a version 1 SINR file", p.display());
    }
    let (meshes, parts, levels, nv, ni) = (u32_at(&b, 8) as usize, u32_at(&b, 12) as usize, u32_at(&b, 16) as usize, u32_at(&b, 20) as usize, u32_at(&b, 24) as usize);
    let lv0 = 40 + meshes * 24;
    let v0 = lv0 + levels * 16 + parts * 56;
    let i0 = v0 + nv * 24;
    if b.len() != i0 + ni * 4 {
        bail!("{}: {} bytes, layout says {}", p.display(), b.len(), i0 + ni * 4);
    }
    let lv = (0..levels).map(|k| (u32_at(&b, lv0 + k * 16), u32_at(&b, lv0 + k * 16 + 4), u32_at(&b, lv0 + k * 16 + 8), f32_at(&b, lv0 + k * 16 + 12))).collect();
    let mut n = Near { head: b[..v0].to_vec(), levels: lv, pos: Vec::with_capacity(nv), oct: Vec::with_capacity(nv), uv: Vec::with_capacity(nv), idx: Vec::with_capacity(ni), bytes: b.len() };
    for k in 0..nv {
        let o = v0 + k * 24;
        n.pos.push([f32_at(&b, o), f32_at(&b, o + 4), f32_at(&b, o + 8)]);
        n.oct.push(b[o + 12..o + 16].try_into().unwrap());
        n.uv.push([f32_at(&b, o + 16), f32_at(&b, o + 20)]);
    }
    for k in 0..ni {
        n.idx.push(u32_at(&b, i0 + k * 4));
    }
    Ok(n)
}

/// The vertex chunks: (base vertex, vertex count, first index, index count, cell) for each
/// distinct chunk (levels that repeat the one before share it).
fn chunks(n: &Near) -> Vec<(usize, usize, usize, usize, f32)> {
    let mut bases: Vec<(u32, u32, u32, f32)> = n.levels.clone();
    bases.sort_by_key(|l| (l.2, l.0));
    bases.dedup_by_key(|l| (l.2, l.0));
    let nv = n.pos.len() as u32;
    let mut out = Vec::new();
    for (k, l) in bases.iter().enumerate() {
        let next = bases[k + 1..].iter().map(|x| x.2).find(|&b| b > l.2).unwrap_or(nv);
        out.push((l.2 as usize, (next - l.2) as usize, l.0 as usize, l.1 as usize, l.3));
    }
    out
}

fn shuffle(words: &[u8], size: usize) -> Vec<u8> {
    let n = words.len() / size;
    let mut out = vec![0u8; words.len()];
    for i in 0..n {
        for k in 0..size {
            out[k * n + i] = words[i * size + k];
        }
    }
    out
}

/// Streams of a file, laid out for compression. `pos_q`: position step in metres (0 = f32 as
/// stored); `uv_q`: texture coordinates in steps of 1/`uv_q` (0 = f32); `narrow`: indices as u16
/// where a level's vertices fit; `delta`: indices as differences from the one before (zig-zag).
fn streams(n: &Near, pos_q: f32, uv_q: f32, narrow: bool, delta: bool) -> (Vec<Vec<u8>>, f32, f32) {
    let mut head = n.head.clone();
    let mut pos = Vec::new();
    let uv;
    let oct: Vec<u8> = shuffle(&n.oct.iter().flatten().copied().collect::<Vec<u8>>(), 4);
    let (mut pos_err, mut uv_err) = (0f32, 0f32);
    if pos_q > 0.0 {
        // per chunk: its own box, integer steps of pos_q from its corner (u16 when it fits, else u32)
        let mut out16 = Vec::new();
        for (base, cnt, ..) in chunks(n) {
            let p = &n.pos[base..base + cnt];
            let lo: [f32; 3] = std::array::from_fn(|k| p.iter().map(|v| v[k]).fold(f32::MAX, f32::min));
            head.extend(lo.iter().flat_map(|v| v.to_le_bytes()));
            for v in p {
                for k in 0..3 {
                    let q = ((v[k] - lo[k]) / pos_q).round();
                    pos_err = pos_err.max((lo[k] + q * pos_q - v[k]).abs());
                    let q = q as u32;
                    if q > 65535 {
                        pos.extend(q.to_le_bytes());
                    } else {
                        out16.extend((q as u16).to_le_bytes());
                    }
                }
            }
        }
        pos = [shuffle(&out16, 2), shuffle(&pos, 4)].concat();
    } else {
        pos = shuffle(&n.pos.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>(), 4);
    }
    if uv_q > 0.0 {
        let mut q16 = Vec::new();
        let mut big = Vec::new();
        for t in &n.uv {
            for &v in t {
                let q = (v * uv_q).round();
                uv_err = uv_err.max((q / uv_q - v).abs());
                let qi = q as i64;
                if (0..=65535).contains(&qi) {
                    q16.extend((qi as u16).to_le_bytes());
                } else {
                    big.extend((qi as i32).to_le_bytes());
                }
            }
        }
        uv = [shuffle(&q16, 2), big].concat();
    } else {
        uv = shuffle(&n.uv.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>(), 4);
    }
    let mut idx16 = Vec::new();
    let mut idx32 = Vec::new();
    for (_, cnt, first, count, _) in chunks(n) {
        let s = &n.idx[first..first + count];
        let wide = cnt > 65536 || !narrow;
        let mut prev = 0i64;
        for &i in s {
            let v = if delta {
                let d = i as i64 - prev;
                prev = i as i64;
                ((d << 1) ^ (d >> 63)) as u64
            } else {
                i as u64
            };
            if !wide && v < 65536 {
                idx16.extend((v as u16).to_le_bytes());
            } else if !wide {
                // (an escape: 0xFFFF then the 32-bit value; rare with deltas)
                idx16.extend(0xFFFFu16.to_le_bytes());
                idx32.extend((v as u32).to_le_bytes());
            } else {
                idx32.extend((v as u32).to_le_bytes());
            }
        }
    }
    let idx = [shuffle(&idx16, 2), shuffle(&idx32, 4)].concat();
    (vec![head, pos, oct, uv, idx], pos_err, uv_err)
}

fn packed(streams: &[Vec<u8>], codec: u8) -> usize {
    streams.par_iter().map(|s| if codec == 0 { brotli_bytes(s, 11).len() } else { zstd_bytes(s, 19, 23).len() }).sum()
}

pub fn run(env: &Env, pack: &Path) -> Result<()> {
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(pack)?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("near_") && p.extension().is_some_and(|x| x == "bin")).collect();
    files.sort();
    let mut md = String::from("| file | as stored MB | brotli -11 | zstd -19 | split streams, shuffled, brotli | + indices u16 where they fit | + indices delta coded | positions to 0.1 mm, uv to 1/65536 | positions to 0.5 mm, uv to 1/16384 | worst position error (0.1 / 0.5 mm) |\n|---|---|---|---|---|---|---|---|---|---|\n");
    let mut tot = [0f64; 9];
    let mut by_cell: std::collections::BTreeMap<u32, (usize, usize)> = Default::default();
    for f in &files {
        let n = read(f)?;
        let raw = std::fs::read(f)?;
        let t = std::time::Instant::now();
        let (whole_b, whole_z) = rayon::join(|| brotli_bytes(&raw, 11).len(), || zstd_bytes(&raw, 19, 23).len());
        let a = packed(&streams(&n, 0.0, 0.0, false, false).0, 0);
        let b = packed(&streams(&n, 0.0, 0.0, true, false).0, 0);
        let c = packed(&streams(&n, 0.0, 0.0, true, true).0, 0);
        let (s1, e1, u1) = streams(&n, 0.0001, 65536.0, true, true);
        let d = packed(&s1, 0);
        let (s2, e2, u2) = streams(&n, 0.0005, 16384.0, true, true);
        let e = packed(&s2, 0);
        let row = [n.bytes as f64, whole_b as f64, whole_z as f64, a as f64, b as f64, c as f64, d as f64, e as f64];
        for (k, v) in row.iter().enumerate() {
            tot[k] += v;
        }
        md += &format!(
            "| {} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.3} / {:.3} mm (uv {:.1e} / {:.1e}) |\n",
            f.file_name().unwrap().to_string_lossy(),
            row[0] / 1e6,
            row[1] / 1e6,
            row[2] / 1e6,
            row[3] / 1e6,
            row[4] / 1e6,
            row[5] / 1e6,
            row[6] / 1e6,
            row[7] / 1e6,
            e1 * 1000.0,
            e2 * 1000.0,
            u1,
            u2
        );
        for (_, cnt, _, count, cell) in chunks(&n) {
            let e = by_cell.entry((cell * 1e4).round() as u32).or_default();
            e.0 += cnt * 24;
            e.1 += count * 4;
        }
        println!("{}: done in {:.0}s", f.display(), t.elapsed().as_secs_f32());
    }
    md += &format!("| all | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | |\n", tot[0] / 1e6, tot[1] / 1e6, tot[2] / 1e6, tot[3] / 1e6, tot[4] / 1e6, tot[5] / 1e6, tot[6] / 1e6, tot[7] / 1e6);
    md += "\nBytes as stored by level (vertices + indices of the distinct chunks; a level that repeats the one before is stored once):\n\n| merge cell | vertices MB | indices MB | share |\n|---|---|---|---|\n";
    let all: usize = by_cell.values().map(|v| v.0 + v.1).sum();
    for (cell, (v, i)) in &by_cell {
        md += &format!("| {} | {:.1} | {:.1} | {:.0}% |\n", if *cell == 0 { "as modelled".into() } else { format!("{:.0} mm", *cell as f32 / 10.0) }, *v as f64 / 1e6, *i as f64 / 1e6, 100.0 * (v + i) as f64 / all as f64);
    }
    // the mesh textures
    let mut tex: Vec<std::path::PathBuf> = std::fs::read_dir(pack)?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("tex_")).collect();
    tex.sort();
    let t: Vec<(usize, usize, usize)> = tex.par_iter().map(|p| {
        let d = std::fs::read(p).unwrap();
        (d.len(), brotli_bytes(&d, 11).len(), zstd_bytes(&d, 19, 23).len())
    }).collect();
    let (r, b, z) = t.iter().fold((0, 0, 0), |a, x| (a.0 + x.0, a.1 + x.1, a.2 + x.2));
    md += &format!("\nMesh textures (`tex_*.bin`, BC7, {} files): {:.1} MB as stored, brotli -11 {:.1} MB, zstd -19 {:.1} MB.\n", t.len(), r as f64 / 1e6, b as f64 / 1e6, z as f64 / 1e6);
    std::fs::write(env.out.join("near.md"), &md)?;
    println!("{md}");
    Ok(())
}
