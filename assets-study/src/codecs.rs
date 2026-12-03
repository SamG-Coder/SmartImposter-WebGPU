//! Download as pictures or video, turn into blocks in the browser: image codecs every browser
//! decodes (PNG, WebP, AVIF) and AV1 video over the views in turn (which is prediction between
//! neighbouring views plus a transform), each followed by the engine's BC encoder (in a browser:
//! the bake's bcenc.comp as a WebGPU compute pass) and by rebuilding the mips from level 0.
//! ffmpeg (already on this machine) does the encoding and decoding, on the CPU.

use crate::atlas::{oct_decode, oct_encode, Atlas, Img, Tex};
use crate::eval::{self, Judge};
use crate::formats;
use crate::lossless;
use crate::Env;
use anyhow::{bail, Context, Result};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::process::Command;

fn ffmpeg(args: &[&str]) -> Result<f64> {
    let t = std::time::Instant::now();
    let out = Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).output().context("running ffmpeg")?;
    if !out.status.success() {
        bail!("ffmpeg {:?}: {}", args, String::from_utf8_lossy(&out.stderr));
    }
    Ok(t.elapsed().as_secs_f64())
}

/// shaders/mip.comp: the next level of albedo+AO, normal and depth+coverage, weighted by coverage.
fn next_level(a: &Img, n: &Img, d: &Img) -> (Img, Img, Img) {
    let (w, h) = (a.w / 2, a.h / 2);
    let (mut oa, mut on, mut od) = (Img::new(w, h, 4), Img::new(w, h, 2), Img::new(w, h, 2));
    oa.d.par_chunks_mut(w * 4).zip(on.d.par_chunks_mut(w * 2)).zip(od.d.par_chunks_mut(w * 2)).enumerate().for_each(|(y, ((ra, rn), rd))| {
        for x in 0..w {
            let (mut a_s, mut n_s, mut h_s, mut c_s) = ([0f32; 4], [0f32; 3], 0f32, 0f32);
            for i in 0..4 {
                let (qx, qy) = (x * 2 + (i & 1), y * 2 + (i >> 1));
                let dd = d.at(qx, qy);
                let wt = dd[1] as f32 / 65535.0;
                c_s += wt;
                let aa = a.at(qx, qy);
                for c in 0..4 {
                    a_s[c] += aa[c] as f32 * wt;
                }
                let nn = n.at(qx, qy);
                let v = oct_decode([nn[0] as f32 / 65535.0 * 2.0 - 1.0, nn[1] as f32 / 65535.0 * 2.0 - 1.0]);
                for c in 0..3 {
                    n_s[c] += v[c] * wt;
                }
                h_s += dd[0] as f32 * wt;
            }
            if c_s < 1e-4 {
                ra[x * 4..x * 4 + 4].copy_from_slice(&[0, 0, 0, 65535]);
                rn[x * 2..x * 2 + 2].copy_from_slice(&[32768, 32768]);
                rd[x * 2..x * 2 + 2].copy_from_slice(&[0, 0]);
                continue;
            }
            for c in 0..4 {
                ra[x * 4 + c] = (a_s[c] / c_s) as u16;
            }
            let e = oct_encode(n_s);
            rn[x * 2] = ((e[0] * 0.5 + 0.5) * 65535.0) as u16;
            rn[x * 2 + 1] = ((e[1] * 0.5 + 0.5) * 65535.0) as u16;
            rd[x * 2] = (h_s / c_s) as u16;
            rd[x * 2 + 1] = (c_s * 0.25 * 65535.0) as u16;
        }
    });
    (oa, on, od)
}

/// An atlas from level-0 images: the mips built as the bake builds them, then (if `bc`) every
/// level through the engine's BC encoders. The visibility chain is the reference's.
pub fn from_level0(reference: &Atlas, alb: Img, nrm: Img, dep: Img, bc: bool) -> Atlas {
    let (mut la, mut ln, mut ld) = (vec![alb], vec![nrm], vec![dep]);
    for l in 1..reference.mips as usize {
        let (a, n, d) = next_level(&la[l - 1], &ln[l - 1], &ld[l - 1]);
        la.push(a);
        ln.push(n);
        ld.push(d);
    }
    let t = Atlas { grid: reference.grid, res: reference.res, mips: reference.mips, alb: Tex { shift: 0, levels: la }, nrm: Tex { shift: 0, levels: ln }, dep: Tex { shift: 0, levels: ld }, vis: reference.vis.clone() };
    if bc {
        // (the visibility chain is the cache's own blocks: left as it is)
        let mut out = formats::bc_again(&t);
        out.vis = reference.vis.clone();
        out
    } else {
        t
    }
}

/// Fill the texels the plant does not cover from the covered ones around them (push-pull), so a
/// transform codec does not spend bits on the plant's outline in every channel.
fn fill(plane: &mut [u8], w: usize, h: usize, cover: &[u8]) {
    // pyramid of (sum, weight)
    let mut levels: Vec<(usize, usize, Vec<f32>, Vec<f32>)> = vec![(w, h, plane.iter().zip(cover).map(|(v, c)| if *c > 0 { *v as f32 } else { 0.0 }).collect(), cover.iter().map(|c| (*c > 0) as u8 as f32).collect())];
    while levels.last().unwrap().0 > 1 || levels.last().unwrap().1 > 1 {
        let (pw, ph, ps, pwt) = levels.last().unwrap();
        let (nw, nh) = (pw.div_ceil(2), ph.div_ceil(2));
        let (mut s, mut wt) = (vec![0f32; nw * nh], vec![0f32; nw * nh]);
        for y in 0..*ph {
            for x in 0..*pw {
                s[(y / 2) * nw + x / 2] += ps[y * pw + x];
                wt[(y / 2) * nw + x / 2] += pwt[y * pw + x];
            }
        }
        levels.push((nw, nh, s, wt));
    }
    // pull: a texel with no weight takes its parent's mean
    for l in (0..levels.len() - 1).rev() {
        let (up, down) = levels.split_at_mut(l + 1);
        let (pw, ph, ps, pwt) = &mut up[l];
        let (nw, _, ns, nwt) = &down[0];
        for y in 0..*ph {
            for x in 0..*pw {
                let i = y * *pw + x;
                if pwt[i] == 0.0 {
                    let j = (y / 2) * nw + x / 2;
                    if nwt[j] > 0.0 {
                        ps[i] = ns[j] / nwt[j];
                        pwt[i] = 1.0;
                    }
                }
            }
        }
    }
    let (_, _, s, wt) = &levels[0];
    for i in 0..w * h {
        if cover[i] == 0 && wt[i] > 0.0 {
            plane[i] = s[i].round().clamp(0.0, 255.0) as u8;
        }
    }
}

struct Planes {
    w: usize,
    h: usize,
    /// r, g, b, AO, normal x, normal y, depth, coverage
    p: [Vec<u8>; 8],
}

impl Planes {
    fn of(a: &Atlas) -> Planes {
        let (al, n, d) = (&a.alb.levels[0], &a.nrm.levels[0], &a.dep.levels[0]);
        Planes { w: al.w, h: al.h, p: [al.plane8(0), al.plane8(1), al.plane8(2), al.plane8(3), n.plane8(0), n.plane8(1), d.plane8(0), d.plane8(1)] }
    }
    fn atlas(&self, reference: &Atlas, bc: bool) -> Atlas {
        let (mut al, mut n, mut d) = (Img::new(self.w, self.h, 4), Img::new(self.w, self.h, 2), Img::new(self.w, self.h, 2));
        for c in 0..4 {
            al.set_plane8(c, &self.p[c]);
        }
        for c in 0..2 {
            n.set_plane8(c, &self.p[4 + c]);
            d.set_plane8(c, &self.p[6 + c]);
        }
        from_level0(reference, al, n, d, bc)
    }
}

/// Frames of the grid in a path that only steps to a neighbouring view: rows back and forth.
fn snake(grid: usize) -> Vec<(usize, usize)> {
    (0..grid).flat_map(|y| (0..grid).map(move |x| (if y % 2 == 0 { x } else { grid - 1 - x }, y))).collect()
}

/// An atlas plane (or 3 interleaved) as a sequence of frames, and back.
fn to_frames(src: &[u8], w: usize, h: usize, ch: usize, grid: usize) -> Vec<u8> {
    let (fw, fh) = (w / grid, h / grid);
    let mut out = Vec::with_capacity(src.len());
    for (cx, cy) in snake(grid) {
        for y in 0..fh {
            let o = ((cy * fh + y) * w + cx * fw) * ch;
            out.extend_from_slice(&src[o..o + fw * ch]);
        }
    }
    out
}
fn from_frames(frames: &[u8], w: usize, h: usize, ch: usize, grid: usize) -> Vec<u8> {
    let (fw, fh) = (w / grid, h / grid);
    let mut out = vec![0u8; w * h * ch];
    for (k, (cx, cy)) in snake(grid).into_iter().enumerate() {
        for y in 0..fh {
            let o = ((cy * fh + y) * w + cx * fw) * ch;
            let s = (k * fh + y) * fw * ch;
            out[o..o + fw * ch].copy_from_slice(&frames[s..s + fw * ch]);
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Codec {
    Png,
    WebpLossless,
    /// quality 0..100
    Webp(u32),
    /// still picture, crf
    Avif(u32),
    /// video over the views, crf; `intra`: every view a key frame (no prediction between views)
    Av1 { crf: u32, intra: bool },
}

struct Coded {
    bytes: usize,
    data: Vec<u8>,
    decode_s: f64,
}

/// One picture (ch = 1 grey or 3 rgb, 8 bits) through a codec and back.
fn code(dir: &Path, tag: &str, src: &[u8], w: usize, h: usize, ch: usize, grid: usize, codec: Codec) -> Result<Coded> {
    let raw = dir.join(format!("{tag}.raw"));
    let size = format!("{w}x{h}");
    let back = dir.join(format!("{tag}.out.raw"));
    let fmt = if ch == 3 { "rgb24" } else { "gray" };
    let (file, decode_fmt): (PathBuf, &str) = match codec {
        Codec::Png => {
            std::fs::write(&raw, src)?;
            let f = dir.join(format!("{tag}.png"));
            ffmpeg(&["-f", "rawvideo", "-pix_fmt", fmt, "-s", &size, "-i", raw.to_str().unwrap(), "-c:v", "png", "-compression_level", "9", "-pred", "mixed", f.to_str().unwrap()])?;
            (f, fmt)
        }
        Codec::WebpLossless => {
            // (WebP has no grey: three equal channels, of which lossless stores one)
            let rgb: Vec<u8> = if ch == 3 { src.to_vec() } else { src.iter().flat_map(|v| [*v, *v, *v]).collect() };
            std::fs::write(&raw, rgb)?;
            let f = dir.join(format!("{tag}.ll.webp"));
            ffmpeg(&["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &size, "-i", raw.to_str().unwrap(), "-c:v", "libwebp", "-lossless", "1", "-compression_level", "6", "-q:v", "100", f.to_str().unwrap()])?;
            (f, "rgb24")
        }
        Codec::Webp(q) => {
            let f = dir.join(format!("{tag}.q{q}.webp"));
            let qs = q.to_string();
            if ch == 3 {
                std::fs::write(&raw, src)?;
                ffmpeg(&["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &size, "-i", raw.to_str().unwrap(), "-c:v", "libwebp", "-q:v", &qs, "-compression_level", "6", f.to_str().unwrap()])?;
                (f, "rgb24")
            } else {
                // grey as the luma of 4:2:0 with flat chroma: no colour conversion either way
                let mut yuv = src.to_vec();
                yuv.resize(w * h + 2 * (w.div_ceil(2) * h.div_ceil(2)), 128);
                std::fs::write(&raw, yuv)?;
                ffmpeg(&["-f", "rawvideo", "-pix_fmt", "yuv420p", "-s", &size, "-i", raw.to_str().unwrap(), "-c:v", "libwebp", "-q:v", &qs, "-compression_level", "6", f.to_str().unwrap()])?;
                (f, "yuv420p")
            }
        }
        Codec::Avif(crf) => {
            std::fs::write(&raw, src)?;
            let f = dir.join(format!("{tag}.crf{crf}.avif"));
            let c = crf.to_string();
            let pf = if ch == 3 { "gbrp" } else { "gray" };
            ffmpeg(&["-f", "rawvideo", "-pix_fmt", fmt, "-s", &size, "-i", raw.to_str().unwrap(), "-c:v", "libaom-av1", "-still-picture", "1", "-crf", &c, "-b:v", "0", "-cpu-used", "5", "-row-mt", "1", "-tiles", "4x4", "-pix_fmt", pf, f.to_str().unwrap()])?;
            (f, fmt)
        }
        Codec::Av1 { crf, intra } => {
            let (fw, fh) = (w / grid, h / grid);
            std::fs::write(&raw, to_frames(src, w, h, ch, grid))?;
            let f = dir.join(format!("{tag}.crf{crf}{}.mkv", if intra { "i" } else { "" }));
            let c = crf.to_string();
            let fsize = format!("{fw}x{fh}");
            let pf = if ch == 3 { "gbrp" } else { "gray" };
            let (g, lag) = if intra { ("1", "0") } else { ("999", "32") };
            ffmpeg(&["-f", "rawvideo", "-pix_fmt", fmt, "-s", &fsize, "-r", "30", "-i", raw.to_str().unwrap(), "-c:v", "libaom-av1", "-crf", &c, "-b:v", "0", "-cpu-used", "4", "-row-mt", "1", "-g", g, "-lag-in-frames", lag, "-pix_fmt", pf, f.to_str().unwrap()])?;
            (f, fmt)
        }
    };
    let decode_s = ffmpeg(&["-i", file.to_str().unwrap(), "-f", "rawvideo", "-pix_fmt", decode_fmt, back.to_str().unwrap()])?;
    let bytes = std::fs::metadata(&file)?.len() as usize;
    let mut data = std::fs::read(&back)?;
    match codec {
        Codec::WebpLossless if ch == 1 => data = data.chunks_exact(3).map(|p| p[1]).collect(),
        Codec::Webp(_) if ch == 1 => data.truncate(w * h),
        Codec::Av1 { .. } => data = from_frames(&data, w, h, ch, grid),
        _ => {}
    }
    if data.len() != w * h * ch {
        bail!("{tag}: decoded {} bytes, expected {}", data.len(), w * h * ch);
    }
    let _ = std::fs::remove_file(&raw);
    let _ = std::fs::remove_file(&back);
    let _ = std::fs::remove_file(&file);
    Ok(Coded { bytes, data, decode_s })
}

pub fn run(env: &Env, names: &[&str]) -> Result<()> {
    let dir = env.out.join("codec");
    std::fs::create_dir_all(&dir)?;
    let mut md = String::new();
    for name in names {
        let (c, m) = crate::load(env, name)?;
        let a = Atlas::decode(&c, 0);
        let j = Judge::new(&a, m, c.res, 32);
        let grid = c.grid as usize;
        let src = Planes::of(&a);
        let (w, h) = (src.w, src.h);
        // what every option still ships as blocks: the visibility chain
        let vis_bytes: usize = c.regions.iter().filter(|r| r.img == 3).map(|r| lossless::brotli_bytes(&lossless::split(3, c.bytes_of(r), false), 11).len()).sum();
        let l0_bc: usize = c.regions.iter().filter(|r| r.img < 3 && r.level == 0).map(|r| lossless::brotli_bytes(&lossless::split(r.img, c.bytes_of(r), false), 11).len()).sum();
        let gpu = c.total_bytes() as f64;
        md += &format!("\n### {name}\n\nLevel 0 of albedo+AO, normal and depth+coverage is {:.2} MB as BC blocks under brotli; the visibility chain ({:.2} MB under brotli) is in every row's disk size.\n\n{}\n{}\n", l0_bc as f64 / 1e6, vis_bytes as f64 / 1e6, eval::header(), eval::floor_row(&j));
        let mut add = |label: String, disk: f64, gpu: f64, t: &Atlas| {
            md += &eval::row(&label, disk, gpu, &j.judge(t));
            md += "\n";
            for (key, tag) in [("level 0 as the cache, mips rebuilt", "mips_rebuilt"), ("WebP q85", "webp85"), ("AVIF crf 20, coverage lossless, then", "avif20"), ("AVIF crf 30", "avif30"), ("AVIF crf 40", "avif40")] {
                if label.starts_with(key) {
                    j.save_strip(env, tag, name, t, 1).unwrap();
                }
            }
            println!("{name}: {label} done");
        };
        add("level 0 as the cache, mips rebuilt from it in the browser, BC".into(), (l0_bc + vis_bytes) as f64, gpu, &src.atlas(&a, true));
        // texels outside the plant filled from inside it (not the coverage plane itself)
        let mut filled = Planes { w, h, p: src.p.clone() };
        let cover = src.p[7].clone();
        filled.p.par_iter_mut().take(7).for_each(|p| fill(p, w, h, &cover));
        let rgb: Vec<u8> = (0..w * h).flat_map(|i| [filled.p[0][i], filled.p[1][i], filled.p[2][i]]).collect();
        // (label, codec for the colour, codec for the grey planes, codec for the coverage)
        let mut options: Vec<(String, Codec, Codec, Codec)> = vec![("PNG".into(), Codec::Png, Codec::Png, Codec::Png), ("WebP lossless".into(), Codec::WebpLossless, Codec::WebpLossless, Codec::WebpLossless)];
        for q in [95, 85, 70] {
            options.push((format!("WebP q{q}, coverage lossless"), Codec::Webp(q), Codec::Webp(q), Codec::WebpLossless));
        }
        for crf in [10, 20, 30, 40] {
            options.push((format!("AVIF crf {crf}, coverage lossless"), Codec::Avif(crf), Codec::Avif(crf), Codec::WebpLossless));
        }
        for crf in [10, 20, 30, 40] {
            options.push((format!("AV1 video over the views crf {crf}, coverage lossless"), Codec::Av1 { crf, intra: false }, Codec::Av1 { crf, intra: false }, Codec::WebpLossless));
        }
        options.push(("AV1, every view a key frame, crf 20 (no prediction between views)".into(), Codec::Av1 { crf: 20, intra: true }, Codec::Av1 { crf: 20, intra: true }, Codec::WebpLossless));
        for (label, colour, grey, cov) in options {
            let tag = name.to_string();
            let coded = (|| -> Result<(Coded, Vec<Coded>, Coded)> {
                let col = code(&dir, &format!("{tag}_rgb"), &rgb, w, h, 3, grid, colour)?;
                let greys: Vec<Coded> = (3..7).map(|k| code(&dir, &format!("{tag}_p{k}"), &filled.p[k], w, h, 1, grid, grey)).collect::<Result<_>>()?;
                let cv = code(&dir, &format!("{tag}_cov"), &src.p[7], w, h, 1, grid, cov)?;
                Ok((col, greys, cv))
            })();
            let (col, greys, cv) = match coded {
                Ok(x) => x,
                Err(e) => {
                    println!("  {label}: not measured ({})", e.to_string().lines().last().unwrap_or(""));
                    continue;
                }
            };
            let mut out = Planes { w, h, p: Default::default() };
            for k in 0..3 {
                out.p[k] = col.data.iter().skip(k).step_by(3).copied().collect();
            }
            for k in 3..7 {
                out.p[k] = greys[k - 3].data.clone();
            }
            out.p[7] = cv.data.clone();
            let bytes = col.bytes + greys.iter().map(|g| g.bytes).sum::<usize>() + cv.bytes;
            let secs = col.decode_s + greys.iter().map(|g| g.decode_s).sum::<f64>() + cv.decode_s;
            let parts = format!("colour {:.2}, AO {:.2}, normal {:.2}, depth {:.2}, coverage {:.2} MB; decoded in {:.1} s", col.bytes as f64 / 1e6, greys[0].bytes as f64 / 1e6, (greys[1].bytes + greys[2].bytes) as f64 / 1e6, greys[3].bytes as f64 / 1e6, cv.bytes as f64 / 1e6, secs);
            println!("  {label}: {parts}");
            add(format!("{label}, then BC ({parts})"), (bytes + vis_bytes) as f64, gpu, &out.atlas(&a, true));
            if matches!(colour, Codec::Avif(20) | Codec::Png) {
                // without the BC step: what the codec alone did (RGBA8 + RG8 + RG8 on the GPU: 4x)
                add(format!("{label}, kept uncompressed on the GPU"), (bytes + vis_bytes) as f64, gpu * 4.0, &out.atlas(&a, false));
            }
        }
        std::fs::write(env.out.join(format!("codecs_{name}.md")), &md)?;
    }
    std::fs::write(env.out.join("codecs.md"), &md)?;
    println!("{md}");
    Ok(())
}

/// Level 0 of a variant as raw 8-bit planes for neural.py: <name>.rgba (albedo, AO), .nrm (x, y),
/// .dep (depth, coverage), and a line of numbers (width, height, grid).
pub fn dump(env: &Env, name: &str) -> Result<()> {
    let dir = env.out.join("neural");
    std::fs::create_dir_all(&dir)?;
    let (c, _) = crate::load(env, name)?;
    let a = Atlas::decode(&c, 0);
    let p = Planes::of(&a);
    let n = p.w * p.h;
    let inter = |ks: &[usize]| -> Vec<u8> { (0..n).flat_map(|i| ks.iter().map(move |k| (*k, i))).map(|(k, i)| p.p[k][i]).collect() };
    std::fs::write(dir.join(format!("{name}.rgba")), inter(&[0, 1, 2, 3]))?;
    std::fs::write(dir.join(format!("{name}.nrm")), inter(&[4, 5]))?;
    std::fs::write(dir.join(format!("{name}.dep")), inter(&[6, 7]))?;
    std::fs::write(dir.join(format!("{name}.txt")), format!("{} {} {}", p.w, p.h, c.grid))?;
    println!("wrote {}x{} planes of {name} to {}", p.w, p.h, dir.display());
    Ok(())
}

/// The planes neural.py decoded (<name>.<tag>.rgba, .nrm), judged as an atlas: depth+coverage and
/// visibility are the cache's, the mips rebuilt.
pub fn judge_planes(env: &Env, name: &str, tags: &[String]) -> Result<()> {
    let dir = env.out.join("neural");
    let (c, m) = crate::load(env, name)?;
    let a = Atlas::decode(&c, 0);
    let j = Judge::new(&a, m, c.res, 32);
    let src = Planes::of(&a);
    let mut md = format!("### {name}\n\n{}\n{}\n", eval::header(), eval::floor_row(&j));
    md += &eval::row("level 0 as the cache, mips rebuilt (not BC)", 0.0, 0.0, &j.judge(&src.atlas(&a, false)));
    md += "\n";
    for tag in tags {
        let rgba = std::fs::read(dir.join(format!("{name}.{tag}.rgba")))?;
        let nrm = std::fs::read(dir.join(format!("{name}.{tag}.nrm")))?;
        let mut p = Planes { w: src.w, h: src.h, p: src.p.clone() };
        for k in 0..4 {
            p.p[k] = rgba.iter().skip(k).step_by(4).copied().collect();
        }
        for k in 0..2 {
            p.p[4 + k] = nrm.iter().skip(k).step_by(2).copied().collect();
        }
        md += &eval::row(&format!("decoder network: {tag}"), 0.0, 0.0, &j.judge(&p.atlas(&a, false)));
        md += "\n";
    }
    std::fs::write(env.out.join(format!("neural_{name}.md")), &md)?;
    println!("{md}");
    Ok(())
}

/// How far the mips rebuilt from the cache's (BC-decoded) level 0 are from the cache's own mips
/// (which the bake built from the uncompressed level 0): per level, the error per channel.
pub fn mipcheck(env: &Env, names: &[&str]) -> Result<()> {
    let mut md = String::from("| variant | level | albedo | AO | normal ° | depth | coverage |\n|---|---|---|---|---|---|---|\n");
    for name in names {
        let (c, _) = crate::load(env, name)?;
        let a = Atlas::decode(&c, 0);
        for bc in [false, true] {
            let t = Planes::of(&a).atlas(&a, bc);
            for k in 1..a.mips.min(4) {
                let e = crate::atlas::atlas_error(&a.drop_top(k), &t.drop_top(k));
                md += &format!("| {name}{} | {k} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} |\n", if bc { ", BC" } else { ", before BC" }, e.albedo, e.ao, e.normal_deg, e.depth, e.coverage);
            }
        }
    }
    std::fs::write(env.out.join("mipcheck.md"), &md)?;
    println!("{md}");
    Ok(())
}
