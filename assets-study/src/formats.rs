//! Block formats a browser can sample: the BC family (desktop), ETC2 / EAC (every phone), ASTC
//! (most phones). The cache only holds BC blocks, so every other format here is encoded from the
//! decoded BC texels: its error is on top of BC's own, which a pack baked from the uncompressed
//! bake would not pay. "BC again" (the engine's encoder on its own output) shows how much of
//! that there is.

use crate::atlas::{Atlas, Img, Tex};
use crate::bc;
use crate::eval::{self, Judge};
use crate::Env;
use anyhow::{bail, Result};
use rayon::prelude::*;
use std::ffi::c_void;

#[path = "../../desktop/src/bc7.rs"]
#[allow(dead_code)]
mod bc7;

fn rgba8(img: &Img, map: [usize; 4]) -> Vec<u8> {
    let mut out = vec![255u8; img.w * img.h * 4];
    out.par_chunks_mut(4).zip(img.d.par_chunks(img.ch)).for_each(|(o, s)| {
        for k in 0..4 {
            if map[k] < img.ch {
                o[k] = ((s[map[k]] as u32 * 255 + 32767) / 65535) as u8;
            }
        }
    });
    out
}

/// Every 4 x 4 block of `img` through `f` (16 texels of `ch` channels in, the same out).
fn per_block(img: &mut Img, cover: Option<&Img>, f: impl Fn(&[[u16; 4]; 16], &[bool; 16]) -> [[u16; 4]; 16] + Sync) {
    let (w, ch) = (img.w, img.ch);
    img.d.par_chunks_mut(w * 4 * ch).enumerate().for_each(|(by, rows)| {
        for bx in 0..w / 4 {
            let mut px = [[0u16; 4]; 16];
            let mut valid = [true; 16];
            for i in 0..16 {
                let o = ((i / 4) * w + bx * 4 + i % 4) * ch;
                px[i][..ch].copy_from_slice(&rows[o..o + ch]);
                if let Some(c) = cover {
                    valid[i] = c.at(bx * 4 + i % 4, by * 4 + i / 4)[1] > 0;
                }
            }
            let out = f(&px, &valid);
            for i in 0..16 {
                let o = ((i / 4) * w + bx * 4 + i % 4) * ch;
                rows[o..o + ch].copy_from_slice(&out[i][..ch]);
            }
        }
    });
}

fn f(v: u16) -> f32 {
    v as f32 / 65535.0
}

/// BC4 (the engine's encoder) on channel `c` of a block.
fn bc4_chan(px: &[[u16; 4]; 16], valid: &[bool; 16], c: usize, out: &mut [[u16; 4]; 16]) {
    let d = bc::bc4_decode(&bc::bc4_encode(&std::array::from_fn(|i| f(px[i][c])), valid));
    for i in 0..16 {
        out[i][c] = d[i];
    }
}
fn bc1_chans(px: &[[u16; 4]; 16], valid: &[bool; 16], c0: usize, out: &mut [[u16; 4]; 16]) {
    let d = bc::bc1_decode(&bc::bc1_encode(&std::array::from_fn(|i| [f(px[i][c0]), f(px[i][c0 + 1]), f(px[i][c0 + 2])]), valid));
    for i in 0..16 {
        out[i][c0..c0 + 3].copy_from_slice(&d[i]);
    }
}
fn eac_chan(px: &[[u16; 4]; 16], c: usize, out: &mut [[u16; 4]; 16]) {
    let d = bc::eac_decode(&bc::eac_encode(&std::array::from_fn(|i| f(px[i][c]))));
    for i in 0..16 {
        out[i][c] = d[i];
    }
}

fn each_level(a: &Atlas, f: impl Fn(&mut Atlas, usize)) -> Atlas {
    let mut t = a.clone();
    for l in 0..a.mips as usize {
        f(&mut t, l);
    }
    t
}

/// The engine's BC3 / BC5 encoders over their own decoded output.
pub fn bc_again(a: &Atlas) -> Atlas {
    let mut t = a.clone();
    for l in 0..a.mips as usize {
        let cov = &a.dep.levels[l];
        per_block(&mut t.alb.levels[l], Some(cov), |px, v| {
            let mut o = *px;
            bc1_chans(px, v, 0, &mut o);
            bc4_chan(px, v, 3, &mut o);
            o
        });
        per_block(&mut t.nrm.levels[l], Some(cov), |px, v| {
            let mut o = *px;
            bc4_chan(px, v, 0, &mut o);
            bc4_chan(px, v, 1, &mut o);
            o
        });
        per_block(&mut t.dep.levels[l], Some(cov), |px, v| {
            let mut o = *px;
            bc4_chan(px, v, 0, &mut o);
            bc4_chan(px, &[true; 16], 1, &mut o);
            o
        });
    }
    for img in &mut t.vis.levels {
        per_block(img, None, |px, v| {
            let mut o = *px;
            bc4_chan(px, v, 0, &mut o);
            bc1_chans(px, v, 1, &mut o);
            o
        });
    }
    t
}

/// Albedo+AO as BC7 (the engine's texture encoder, modes 5 and 6), the rest as it is.
pub fn bc7_albedo(a: &Atlas) -> Atlas {
    each_level(a, |t, l| {
        per_block(&mut t.alb.levels[l], None, |px, _| {
            let p8: [[u8; 4]; 16] = std::array::from_fn(|i| px[i].map(|v| ((v as u32 * 255 + 32767) / 65535) as u8));
            let d = bc7::decode_block(&bc7::encode_block(&p8));
            std::array::from_fn(|i| d[i].map(|v| v as u16 * 257))
        });
    })
}

/// ETC2 colour (the ETC1 modes, intel_tex_2's encoder) for the rgb of an image.
fn etc1_rgb(img: &mut Img, c0: usize) {
    let data = rgba8(img, [c0, c0 + 1, c0 + 2, 9]);
    let surf = intel_tex_2::RgbaSurface { data: &data, width: img.w as u32, height: img.h as u32, stride: img.w as u32 * 4 };
    let blocks = intel_tex_2::etc1::compress_blocks(&intel_tex_2::etc1::slow_settings(), &surf);
    let (w, ch) = (img.w, img.ch);
    img.d.par_chunks_mut(w * 4 * ch).enumerate().for_each(|(by, rows)| {
        for bx in 0..w / 4 {
            let d = bc::etc1_decode(&blocks[(by * (w / 4) + bx) * 8..][..8]);
            for i in 0..16 {
                let o = ((i / 4) * w + bx * 4 + i % 4) * ch + c0;
                for k in 0..3 {
                    rows[o + k] = d[i][k] as u16 * 257;
                }
            }
        }
    });
}

/// The phone formats every WebGPU phone has: ETC2 RGBA8 (albedo+AO, visibility), EAC RG11
/// (normal, depth+coverage).
pub fn etc2(a: &Atlas) -> Atlas {
    let mut t = each_level(a, |t, l| {
        etc1_rgb(&mut t.alb.levels[l], 0);
        per_block(&mut t.alb.levels[l], None, |px, _| {
            let mut o = *px;
            eac_chan(px, 3, &mut o);
            o
        });
        for tex in [&mut t.nrm, &mut t.dep] {
            per_block(&mut tex.levels[l], None, |px, _| {
                let mut o = *px;
                eac_chan(px, 0, &mut o);
                eac_chan(px, 1, &mut o);
                o
            });
        }
    });
    for img in &mut t.vis.levels {
        etc1_rgb(img, 1);
        per_block(img, None, |px, _| {
            let mut o = *px;
            eac_chan(px, 0, &mut o);
            o
        });
    }
    t
}

// ---- ASTC through the astcenc library the Unity editor installs (C API, loaded at run time) ----

#[repr(C)]
struct AstcImage {
    dim_x: u32,
    dim_y: u32,
    dim_z: u32,
    data_type: u32,
    data: *mut *mut c_void,
}
#[repr(C)]
struct Swizzle {
    r: u32,
    g: u32,
    b: u32,
    a: u32,
}
type ConfigInit = unsafe extern "C" fn(u32, u32, u32, u32, f32, u32, *mut u64) -> u32;
type CtxAlloc = unsafe extern "C" fn(*const u64, u32, *mut *mut c_void) -> u32;
type Compress = unsafe extern "C" fn(*mut c_void, *mut AstcImage, *const Swizzle, *mut u8, usize, u32) -> u32;
type Decompress = unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut AstcImage, *const Swizzle, u32) -> u32;
type CtxFree = unsafe extern "C" fn(*mut c_void);

extern "system" {
    fn LoadLibraryA(name: *const u8) -> *mut c_void;
    fn GetProcAddress(h: *mut c_void, name: *const u8) -> *mut c_void;
}

#[derive(Clone, Copy)]
pub struct Astc {
    config_init: ConfigInit,
    ctx_alloc: CtxAlloc,
    compress: Compress,
    decompress: Decompress,
    ctx_free: CtxFree,
}
unsafe impl Sync for Astc {}
unsafe impl Send for Astc {}

impl Astc {
    pub fn load() -> Result<Astc> {
        let path = std::env::var("ASTCENC_DLL").unwrap_or("C:/Program Files/Unity/Hub/Editor/6000.6.7f1/Editor/Data/Tools/astcenc-avx2.dll".into());
        let cpath = format!("{path}\0");
        unsafe {
            let h = LoadLibraryA(cpath.as_ptr());
            if h.is_null() {
                bail!("could not load {path} (set ASTCENC_DLL to an astcenc shared library)");
            }
            let get = |n: &str| -> Result<*mut c_void> {
                let p = GetProcAddress(h, format!("{n}\0").as_ptr());
                if p.is_null() {
                    bail!("{path} has no {n}");
                }
                Ok(p)
            };
            Ok(Astc {
                config_init: std::mem::transmute::<*mut c_void, ConfigInit>(get("astcenc_config_init")?),
                ctx_alloc: std::mem::transmute::<*mut c_void, CtxAlloc>(get("astcenc_context_alloc")?),
                compress: std::mem::transmute::<*mut c_void, Compress>(get("astcenc_compress_image")?),
                decompress: std::mem::transmute::<*mut c_void, Decompress>(get("astcenc_decompress_image")?),
                ctx_free: std::mem::transmute::<*mut c_void, CtxFree>(get("astcenc_context_free")?),
            })
        }
    }

    /// RGBA8 in, RGBA8 out after ASTC `block` x `block` at `quality` (astcenc's 0..100).
    /// `two`: the image is two channels (r, g), stored as luminance + alpha as astcenc's normal
    /// maps are. Strips of block rows in parallel, a context each.
    pub fn round_trip(&self, w: usize, h: usize, rgba: &[u8], block: u32, quality: f32, two: bool) -> Result<Vec<u8>> {
        let b = block as usize;
        let strip = b * 48; // rows per strip: a multiple of the block
        let mut out = vec![0u8; w * h * 4];
        let fails: Vec<u32> = out
            .par_chunks_mut(strip * w * 4)
            .zip(rgba.par_chunks(strip * w * 4))
            .map(|(o, src)| unsafe {
                let rows = src.len() / (w * 4);
                let mut cfg = vec![0u64; 512];
                let e = (self.config_init)(1, block, block, 1, quality, 0, cfg.as_mut_ptr());
                if e != 0 {
                    return e;
                }
                let mut ctx: *mut c_void = std::ptr::null_mut();
                let e = (self.ctx_alloc)(cfg.as_ptr(), 1, &mut ctx);
                if e != 0 {
                    return e;
                }
                let mut input = src.to_vec();
                let mut slice = input.as_mut_ptr() as *mut c_void;
                let mut img = AstcImage { dim_x: w as u32, dim_y: rows as u32, dim_z: 1, data_type: 0, data: &mut slice };
                let mut blocks = vec![0u8; w.div_ceil(b) * rows.div_ceil(b) * 16];
                // two channels: (r, r, r, g) in; r and a out
                let swz_in = if two { Swizzle { r: 0, g: 0, b: 0, a: 1 } } else { Swizzle { r: 0, g: 1, b: 2, a: 3 } };
                let e = (self.compress)(ctx, &mut img, &swz_in, blocks.as_mut_ptr(), blocks.len(), 0);
                if e != 0 {
                    (self.ctx_free)(ctx);
                    return e;
                }
                let mut oslice = o.as_mut_ptr() as *mut c_void;
                let mut oimg = AstcImage { dim_x: w as u32, dim_y: rows as u32, dim_z: 1, data_type: 0, data: &mut oslice };
                let swz_out = if two { Swizzle { r: 0, g: 3, b: 4, a: 5 } } else { Swizzle { r: 0, g: 1, b: 2, a: 3 } };
                let e = (self.decompress)(ctx, blocks.as_ptr(), blocks.len(), &mut oimg, &swz_out, 0);
                (self.ctx_free)(ctx);
                e
            })
            .collect();
        if let Some(e) = fails.iter().find(|e| **e != 0) {
            bail!("astcenc error {e}");
        }
        Ok(out)
    }

    fn tex(&self, t: &Tex, block: u32, quality: f32, two: bool, map: [usize; 4]) -> Result<Tex> {
        let mut out = t.clone();
        for img in &mut out.levels {
            let back = self.round_trip(img.w, img.h, &rgba8(img, map), block, quality, two)?;
            let ch = img.ch;
            img.d.par_chunks_mut(ch).zip(back.par_chunks(4)).for_each(|(o, s)| {
                for k in 0..ch {
                    o[k] = s[k] as u16 * 257;
                }
            });
        }
        Ok(out)
    }

    /// Every image as ASTC with the given block sizes (albedo+AO, normal, depth+coverage, visibility).
    pub fn atlas(&self, a: &Atlas, blocks: [u32; 4], quality: f32) -> Result<Atlas> {
        let mut t = a.clone();
        t.alb = self.tex(&a.alb, blocks[0], quality, false, [0, 1, 2, 3])?;
        t.nrm = self.tex(&a.nrm, blocks[1], quality, true, [0, 1, 9, 9])?;
        t.dep = self.tex(&a.dep, blocks[2], quality, true, [0, 1, 9, 9])?;
        t.vis = self.tex(&a.vis, blocks[3], quality, false, [0, 1, 2, 3])?;
        Ok(t)
    }
}

/// Bytes of an atlas whose images use `bpp` bits per texel (all levels).
fn bytes_at(a: &Atlas, blocks: [u32; 4]) -> f64 {
    let tex = |t: &Tex, b: u32| t.levels.iter().map(|i| (i.w.div_ceil(b as usize) * i.h.div_ceil(b as usize) * 16) as f64).sum::<f64>();
    tex(&a.alb, blocks[0]) + tex(&a.nrm, blocks[1]) + tex(&a.dep, blocks[2]) + tex(&a.vis, blocks[3])
}

pub fn run(env: &Env, names: &[&str]) -> Result<()> {
    let astc = Astc::load();
    if let Err(e) = &astc {
        println!("ASTC not measured: {e}");
    }
    let mut md = String::new();
    for name in names {
        let (c, m) = crate::load(env, name)?;
        let a = Atlas::decode(&c, 0);
        let j = Judge::new(&a, m, c.res, 32);
        let all = c.total_bytes() as f64;
        md += &format!("\n### {name}\n\n{}\n{}\n", eval::header(), eval::floor_row(&j));
        let mut add = |label: &str, b: f64, t: &Atlas| {
            md += &eval::row(label, b, b, &j.judge(t));
            md += "\n";
            for (key, tag) in [("ETC2", "etc2"), ("ASTC 4x4 all images", "astc4"), ("ASTC 6x6 all", "astc6"), ("ASTC albedo 6x6", "astc_mix"), ("EAC RG11 depth", "eac_astc"), ("BC3 + BC5 encoded again", "bc_again")] {
                if label.starts_with(key) {
                    j.save_strip(env, tag, name, t, 1).unwrap();
                }
            }
            println!("{name}: {label} done");
        };
        add("BC3 + BC5 (the cache)", all, &a);
        add("BC3 + BC5 encoded again from the cache", all, &bc_again(&a));
        add("BC7 albedo+AO, rest as the cache", all, &bc7_albedo(&a));
        let t = std::time::Instant::now();
        add("ETC2 RGBA8 + EAC RG11 (phones)", all, &etc2(&a));
        println!("  etc2 in {:.1}s", t.elapsed().as_secs_f32());
        if let Ok(astc) = &astc {
            for (label, blocks) in [
                ("ASTC 4x4 all images", [4u32, 4, 4, 4]),
                ("ASTC 5x5 all images", [5, 5, 5, 5]),
                ("ASTC 6x6 all images", [6, 6, 6, 6]),
                ("ASTC 8x8 all images", [8, 8, 8, 8]),
                ("ASTC albedo 6x6, normal 6x6, depth 4x4, vis 8x8", [6, 6, 4, 8]),
                ("ASTC albedo 5x5, normal 6x6, depth 4x4, vis 8x8", [5, 6, 4, 8]),
            ] {
                let t = std::time::Instant::now();
                let test = astc.atlas(&a, blocks, 60.0)?;
                println!("  astc {blocks:?} in {:.1}s", t.elapsed().as_secs_f32());
                add(label, bytes_at(&a, blocks), &test);
                if blocks == [6, 6, 4, 8] {
                    // every phone with ASTC has EAC too: the depth, which needs the precision, as EAC
                    let mut mixed = test.clone();
                    mixed.dep = etc2(&a).dep;
                    add("EAC RG11 depth+coverage; ASTC albedo 6x6, normal 6x6, vis 8x8", bytes_at(&a, blocks), &mixed);
                }
            }
            if name.contains("Oak") || name.contains("Heather") {
                add("astcenc -thorough: ASTC 4x4 all images", bytes_at(&a, [4; 4]), &astc.atlas(&a, [4; 4], 98.0)?);
            }
        }
    }
    std::fs::write(env.out.join("formats.md"), &md)?;
    println!("{md}");
    Ok(())
}
