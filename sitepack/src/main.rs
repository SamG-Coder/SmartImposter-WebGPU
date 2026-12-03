//! The demo site's pack (README "Building the site"): the pack's own baked files, losslessly
//! compressed, cut so that no file is over 100 MB, with a manifest the pages read.
//!
//!     si_sitepack <pack folder> <out folder>
//!
//! Every binary file the `forest` technique loads (plants, atlases, terrain, scenes, the near
//! technique's reduced meshes `near_NN.bin`, the BC7 mesh materials `tex_*.bin`) is cut into
//! pieces of 32 MiB and each piece compressed on its own with brotli (quality 11, 16 MB window):
//! the assets study's lossless recipe (assets-study/REPORT.md, F1 and F4). Each piece is decoded
//! again here and compared byte for byte before it is written. `pack.json` and `textures.json`
//! are copied as they are. The full-detail source meshes (`mesh_NN.mtree`) are left out: nothing
//! in the demo reads them.
//!
//! `files.json` lists, per file, its size and its parts (file name, compressed bytes, raw bytes).
//! The parts are named `<file>.<k>.bro`, an extension no web server maps to a content encoding,
//! so every static server sends them as they are and the page decodes them (`unbrotli` in the
//! harness).

use rayon::prelude::*;
use std::io::Write;
use std::path::Path;

const PIECE: usize = 32 << 20;

fn compress(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut w = brotli::CompressorWriter::new(&mut out, 1 << 16, 11, 24);
        w.write_all(raw).unwrap();
    }
    out
}

fn wanted(name: &str) -> bool {
    let bin = name.ends_with(".bin");
    bin && (name == "plants.bin" || name == "terrain.bin" || name.starts_with("atlas_") || name.starts_with("scene_") || name.starts_with("near_") || name.starts_with("tex_"))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: si_sitepack <pack folder> <out folder>");
        std::process::exit(2);
    }
    let (src, dst) = (Path::new(&args[1]), Path::new(&args[2]));
    std::fs::create_dir_all(dst).unwrap();
    for f in ["pack.json", "textures.json"] {
        if src.join(f).exists() {
            std::fs::copy(src.join(f), dst.join(f)).unwrap();
        }
    }
    let mut names: Vec<String> = std::fs::read_dir(src).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| wanted(n)).collect();
    names.sort();
    // (name, piece index, offset, length): all pieces of all files compressed in parallel
    let mut jobs: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut sizes = Vec::new();
    for (fi, n) in names.iter().enumerate() {
        let len = std::fs::metadata(src.join(n)).unwrap().len() as usize;
        sizes.push(len);
        let mut o = 0;
        let mut k = 0;
        while o < len || (len == 0 && k == 0) {
            let l = PIECE.min(len - o);
            jobs.push((fi, k, o, l));
            o += l;
            k += 1;
            if len == 0 {
                break;
            }
        }
    }
    let t = std::time::Instant::now();
    let done = std::sync::atomic::AtomicUsize::new(0);
    let total = jobs.len();
    let results: Vec<(usize, usize, String, usize, usize)> = jobs
        .par_iter()
        .map(|&(fi, k, o, l)| {
            let name = &names[fi];
            let raw = {
                use std::io::{Read, Seek};
                let mut f = std::fs::File::open(src.join(name)).unwrap();
                f.seek(std::io::SeekFrom::Start(o as u64)).unwrap();
                let mut b = vec![0u8; l];
                f.read_exact(&mut b).unwrap();
                b
            };
            let c = compress(&raw);
            let mut back = Vec::with_capacity(l);
            std::io::copy(&mut brotli::Decompressor::new(&c[..], 1 << 16), &mut back).unwrap();
            assert!(back == raw, "{name} part {k}: the brotli round trip differs");
            let part = format!("{name}.{k}.bro");
            std::fs::write(dst.join(&part), &c).unwrap();
            let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            eprintln!("[{n}/{total}] {part}: {l} -> {} bytes ({:.0} s)", c.len(), t.elapsed().as_secs_f64());
            (fi, k, part, c.len(), l)
        })
        .collect();
    let mut json = String::from("{\n \"encoding\": \"brotli, independent parts of 32 MiB, quality 11, window 2^24\",\n \"files\": {\n");
    let (mut raw_total, mut packed_total) = (0usize, 0usize);
    for (fi, n) in names.iter().enumerate() {
        let mut parts: Vec<&(usize, usize, String, usize, usize)> = results.iter().filter(|r| r.0 == fi).collect();
        parts.sort_by_key(|r| r.1);
        let packed: usize = parts.iter().map(|r| r.3).sum();
        raw_total += sizes[fi];
        packed_total += packed;
        let list: Vec<String> = parts.iter().map(|r| format!("{{\"file\": \"{}\", \"bytes\": {}, \"raw\": {}}}", r.2, r.3, r.4)).collect();
        json += &format!("  \"{n}\": {{\"size\": {}, \"bytes\": {packed}, \"parts\": [{}]}}{}\n", sizes[fi], list.join(", "), if fi + 1 < names.len() { "," } else { "" });
        println!("{n:<32} {:>8.1} MB -> {:>7.1} MB", sizes[fi] as f64 / 1e6, packed as f64 / 1e6);
    }
    json += " }\n}\n";
    std::fs::write(dst.join("files.json"), json).unwrap();
    println!("{:<32} {:>8.1} MB -> {:>7.1} MB in {:.0} s", "total", raw_total as f64 / 1e6, packed_total as f64 / 1e6, t.elapsed().as_secs_f64());
}
