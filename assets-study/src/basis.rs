//! KTX2 with Basis Universal. `basis-dump` writes every image of a variant at every level as
//! RGBA8 (two-channel images as r, r, r, g: Basis's convention for two channels, which transcodes
//! to BC5 / EAC RG11 from r and a); `basis.cjs` (Node, the Basis Universal encoder and
//! transcoder) encodes each into a KTX2 file per mode and transcodes it to the formats a GPU
//! samples; `basis-judge` puts the transcoded blocks back together as an atlas and judges it as
//! every other experiment is judged.
//!
//! Desktop: albedo+AO and visibility transcoded to BC3, normal and depth+coverage to BC5 (the
//! harness's own texture formats), decoded here exactly. Phones: normal and depth+coverage
//! transcoded to EAC RG11 and decoded exactly; albedo+AO and visibility as the transcoder's own
//! RGBA decode, which is what ASTC 4x4 shows for UASTC (UASTC transcodes to ASTC without loss)
//! and close to what ETC2 shows for ETC1S.

use crate::atlas::{Atlas, Img, Tex};
use crate::bc;
use crate::eval::{self, Judge};
use crate::Env;
use anyhow::{bail, Context, Result};
use rayon::prelude::*;

const IMGS: [&str; 4] = ["alb", "nrm", "dep", "vis"];

fn chain<'a>(a: &'a Atlas, img: usize) -> &'a Tex {
    match img {
        0 => &a.alb,
        1 => &a.nrm,
        2 => &a.dep,
        _ => &a.vis,
    }
}

fn dir(env: &Env) -> std::path::PathBuf {
    env.out.join("basis")
}

pub fn dump(env: &Env, names: &[&str]) -> Result<()> {
    let d = dir(env).join("in");
    std::fs::create_dir_all(&d)?;
    let mut list = String::new();
    for name in names {
        let (c, _) = crate::load(env, name)?;
        let a = Atlas::decode(&c, 0);
        for img in 0..4 {
            for (l, im) in chain(&a, img).levels.iter().enumerate() {
                let two = im.ch == 2;
                let rgba: Vec<u8> = im
                    .d
                    .chunks_exact(im.ch)
                    .flat_map(|p| {
                        let q = |v: u16| ((v as u32 * 255 + 32767) / 65535) as u8;
                        if two {
                            [q(p[0]), q(p[0]), q(p[0]), q(p[1])]
                        } else {
                            [q(p[0]), q(p[1]), q(p[2]), q(p[3])]
                        }
                    })
                    .collect();
                let file = format!("{name}.{}.{l}", IMGS[img]);
                std::fs::write(d.join(format!("{file}.rgba")), rgba)?;
                list += &format!("{file} {} {} {}\n", im.w, im.h, if two { "rg" } else { "rgba" });
            }
        }
        println!("{name}: dumped");
    }
    std::fs::write(dir(env).join("list.txt"), list)?;
    Ok(())
}

/// The transcoded result of one image of one level in `mode`, as decoded texels.
fn read_level(env: &Env, file: &str, mode: &str, w: usize, h: usize, two: bool, phone: bool) -> Result<Img> {
    let o = dir(env).join("out");
    let ch = if two { 2 } else { 4 };
    let mut out = Img::new(w, h, ch);
    let eac = o.join(format!("{file}.{mode}.eac"));
    if two && phone && !eac.exists() {
        // the transcoder made no EAC from this mode: its own decode (r, a)
        let b = std::fs::read(o.join(format!("{file}.{mode}.rgba")))?;
        for (i, p) in b.chunks_exact(4).enumerate() {
            out.d[i * 2] = p[0] as u16 * 257;
            out.d[i * 2 + 1] = p[3] as u16 * 257;
        }
    } else if two {
        let ext = if phone { "eac" } else { "bc5" };
        let b = std::fs::read(o.join(format!("{file}.{mode}.{ext}"))).with_context(|| format!("{file}.{mode}.{ext}"))?;
        let bw = w / 4;
        if b.len() != bw * (h / 4) * 16 {
            bail!("{file}.{mode}.{ext}: {} bytes", b.len());
        }
        out.d.par_chunks_mut(w * 4 * 2).enumerate().for_each(|(by, rows)| {
            for bx in 0..bw {
                let blk = &b[(by * bw + bx) * 16..][..16];
                let (x, y) = if phone { (bc::eac_decode(&blk[0..8]), bc::eac_decode(&blk[8..16])) } else { (bc::bc4_decode(&blk[0..8]), bc::bc4_decode(&blk[8..16])) };
                for i in 0..16 {
                    let k = ((i / 4) * w + bx * 4 + i % 4) * 2;
                    rows[k] = x[i];
                    rows[k + 1] = y[i];
                }
            }
        });
    } else if phone {
        let b = std::fs::read(o.join(format!("{file}.{mode}.rgba")))?;
        for (i, v) in b.iter().enumerate() {
            out.d[i] = *v as u16 * 257;
        }
    } else {
        let b = std::fs::read(o.join(format!("{file}.{mode}.bc3")))?;
        let bw = w / 4;
        out.d.par_chunks_mut(w * 4 * 4).enumerate().for_each(|(by, rows)| {
            for bx in 0..bw {
                let blk = &b[(by * bw + bx) * 16..][..16];
                let a = bc::bc4_decode(&blk[0..8]);
                let c = bc::bc1_decode(&blk[8..16]);
                for i in 0..16 {
                    let k = ((i / 4) * w + bx * 4 + i % 4) * 4;
                    rows[k..k + 3].copy_from_slice(&c[i]);
                    rows[k + 3] = a[i];
                }
            }
        });
    }
    Ok(out)
}

pub fn judge(env: &Env, names: &[&str], modes: &[String]) -> Result<()> {
    let sizes: serde_like::Sizes = serde_like::read(&dir(env).join("sizes.tsv"))?;
    let mut md = String::new();
    for name in names {
        let (c, m) = crate::load(env, name)?;
        let a = Atlas::decode(&c, 0);
        let j = Judge::new(&a, m, c.res, 32);
        let all = c.total_bytes() as f64;
        md += &format!("\n### {name}\n\nBC blocks of the cache: {:.2} MB.\n\n{}\n{}\n", all / 1e6, eval::header(), eval::floor_row(&j));
        for mode in modes {
            for phone in [false, true] {
                let mut t = a.clone();
                for img in 0..4 {
                    let levels: Vec<Img> = chain(&a, img)
                        .levels
                        .iter()
                        .enumerate()
                        .map(|(l, im)| read_level(env, &format!("{name}.{}.{l}", IMGS[img]), mode, im.w, im.h, im.ch == 2, phone))
                        .collect::<Result<_>>()?;
                    let shift = chain(&a, img).shift;
                    let tex = Tex { shift, levels };
                    match img {
                        0 => t.alb = tex,
                        1 => t.nrm = tex,
                        2 => t.dep = tex,
                        _ => t.vis = tex,
                    }
                }
                let ktx: f64 = sizes.sum(name, mode, "ktx2");
                let br: f64 = sizes.sum(name, mode, "ktx2_br");
                let label = format!("{mode}, {} (KTX2 {:.2} MB, under brotli {:.2} MB)", if phone { "phone: EAC RG11 + transcoder RGBA" } else { "desktop: BC3 + BC5" }, ktx / 1e6, br / 1e6);
                let v = j.judge(&t);
                md += &eval::row(&label, br.min(ktx), if phone { all } else { all }, &v);
                md += "\n";
                if !phone && eval::pictured(name) {
                    j.save_strip(env, &format!("ktx2_{mode}"), name, &t, 1)?;
                }
                println!("{name}: {label} judged");
            }
        }
    }
    std::fs::write(env.out.join("basis.md"), &md)?;
    println!("{md}");
    Ok(())
}

/// sizes.tsv from basis.cjs: file, mode, ktx2 bytes, ktx2 under brotli, encode s, transcode s.
mod serde_like {
    use anyhow::Result;
    pub struct Sizes(Vec<(String, String, f64, f64)>);
    pub fn read(p: &std::path::Path) -> Result<Sizes> {
        let t = std::fs::read_to_string(p)?;
        Ok(Sizes(
            t.lines()
                .filter_map(|l| {
                    let c: Vec<&str> = l.split('\t').collect();
                    (c.len() >= 4).then(|| (c[0].to_string(), c[1].to_string(), c[2].parse().unwrap_or(0.0), c[3].parse().unwrap_or(0.0)))
                })
                .collect(),
        ))
    }
    impl Sizes {
        pub fn sum(&self, name: &str, mode: &str, what: &str) -> f64 {
            self.0.iter().filter(|r| r.0.starts_with(&format!("{name}.")) && r.1 == mode).map(|r| if what == "ktx2" { r.2 } else { r.3 }).sum()
        }
    }
}
