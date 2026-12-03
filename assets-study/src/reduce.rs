//! Experiments that keep the block formats and ship less: fewer mip levels, images at lower
//! resolution, channels dropped or rebuilt, fewer bits, fewer views, frames cropped tighter.

use crate::atlas::{oct_encode, Atlas, Img, Tex};
use crate::bc;
use crate::cache::Cache;
use crate::eval::{self, Judge, LODS};
use crate::render::{self, compare, frame_basis, frame_dir, render, Camera, Opts};
use crate::{Env, SET};
use anyhow::Result;
use rayon::prelude::*;

fn bytes(c: &Cache, f: impl Fn(usize, u32) -> bool) -> f64 {
    c.regions.iter().filter(|r| f(r.img, r.level)).map(|r| r.bytes).sum::<usize>() as f64
}

/// Normals from the depth of each level: the height field's own slope, in the plant's space.
pub fn normals_from_depth(a: &Atlas, ext_over_r: [f32; 2]) -> Tex {
    let n = a.grid as usize;
    let levels = a
        .dep
        .levels
        .iter()
        .map(|d| {
            let (fw, fh) = (d.w / n, d.h / n);
            let mut out = Img::new(d.w, d.h, 2);
            out.d.par_chunks_mut(d.w * 2).enumerate().for_each(|(y, row)| {
                let (cy, ly) = (y / fh, y % fh);
                for x in 0..d.w {
                    let (cx, lx) = (x / fw, x % fw);
                    row[x * 2] = 32768;
                    row[x * 2 + 1] = 32768;
                    if d.at(x, y)[1] == 0 {
                        continue;
                    }
                    // depth differences to covered neighbours inside the frame (units of R)
                    let z = |dx: isize, dy: isize| -> Option<f32> {
                        let (qx, qy) = (lx as isize + dx, ly as isize + dy);
                        if qx < 0 || qy < 0 || qx >= fw as isize || qy >= fh as isize {
                            return None;
                        }
                        let t = d.at(cx * fw + qx as usize, cy * fh + qy as usize);
                        (t[1] > 0).then(|| t[0] as f32 / 65535.0 * 2.0 - 1.0)
                    };
                    let z0 = z(0, 0).unwrap();
                    let slope = |a: Option<f32>, b: Option<f32>| match (a, b) {
                        (Some(a), Some(b)) => (b - a) * 0.5,
                        (Some(a), None) => z0 - a,
                        (None, Some(b)) => b - z0,
                        _ => 0.0,
                    };
                    // one texel is 2 ext / frame texels across; depth is in units of R
                    let (sx, sy) = (2.0 * ext_over_r[0] / fw as f32, 2.0 * ext_over_r[1] / fh as f32);
                    let (dzdx, dzdy) = (slope(z(-1, 0), z(1, 0)) / sx, slope(z(0, -1), z(0, 1)) / sy);
                    let f = frame_dir([cx as f32, cy as f32], n as f32);
                    let (r, u) = frame_basis(f);
                    let v: [f32; 3] = std::array::from_fn(|k| f[k] - r[k] * dzdx - u[k] * dzdy);
                    let e = oct_encode(v);
                    row[x * 2] = ((e[0] * 0.5 + 0.5) * 65535.0) as u16;
                    row[x * 2 + 1] = ((e[1] * 0.5 + 0.5) * 65535.0) as u16;
                }
            });
            out
        })
        .collect();
    Tex { shift: a.dep.shift, levels }
}

/// A channel of every level to `bits` bits.
fn quantise(t: &Tex, chans: &[usize], bits: u32) -> Tex {
    let q = ((1u32 << bits) - 1) as f32;
    let mut t = t.clone();
    for l in &mut t.levels {
        let ch = l.ch;
        l.d.par_chunks_mut(ch).for_each(|px| {
            for &c in chans {
                px[c] = ((px[c] as f32 / 65535.0 * q).round() / q * 65535.0) as u16;
            }
        });
    }
    t
}

/// One channel of an image through the engine's BC4 encoder again (texels the plant does not
/// cover left out of the fit, as bcenc.comp does).
pub fn bc4_again(img: &mut Img, c: usize, cover: Option<&Img>) {
    let (w, ch) = (img.w, img.ch);
    img.d.par_chunks_mut(w * 4 * ch).enumerate().for_each(|(by, rows)| {
        for bx in 0..w / 4 {
            let mut v = [0f32; 16];
            let mut valid = [true; 16];
            for i in 0..16 {
                v[i] = rows[((i / 4) * w + bx * 4 + i % 4) * ch + c] as f32 / 65535.0;
                if let Some(cv) = cover {
                    valid[i] = cv.at(bx * 4 + i % 4, by * 4 + i / 4)[1] > 0;
                }
            }
            let d = bc::bc4_decode(&bc::bc4_encode(&v, &valid));
            for i in 0..16 {
                rows[((i / 4) * w + bx * 4 + i % 4) * ch + c] = d[i];
            }
        }
    });
}

/// The sky-visibility factor of impostor.rchit (ao x mix(0.7, 1, skyVis)) multiplied into the AO
/// channel, re-encoded as BC4; the visibility atlas then only holds the normal spread.
fn fold_sky_into_ao(a: &Atlas) -> Atlas {
    let mut out = a.clone();
    for (l, img) in out.alb.levels.iter_mut().enumerate() {
        let (w, h) = (img.w, img.h);
        let vis = &a.vis;
        img.d.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
            let mut v = [0f32; 4];
            for x in 0..w {
                vis.sample((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32, l as f32, &mut v);
                let sky = (v[0] + 2.0 * (v[2] - 0.5)).clamp(0.0, 1.0);
                row[x * 4 + 3] = (row[x * 4 + 3] as f32 * (0.7 + 0.3 * sky)) as u16;
            }
        });
        bc4_again(img, 3, Some(&a.dep.levels[l]));
    }
    for img in &mut out.vis.levels {
        img.d.par_chunks_mut(4).for_each(|px| {
            px[0] = 65535;
            px[2] = 32768;
        });
    }
    out
}

fn constant_vis(a: &Atlas) -> Tex {
    // the mean over the coarsest level's covered texels
    let v = a.vis.levels.last().unwrap();
    let mut m = [0f64; 4];
    for px in v.d.chunks_exact(4) {
        for c in 0..4 {
            m[c] += px[c] as f64;
        }
    }
    let n = (v.w * v.h) as f64;
    let mut img = Img::new(4, 4, 4);
    img.d.chunks_exact_mut(4).for_each(|px| (0..4).for_each(|c| px[c] = (m[c] / n) as u16));
    Tex { shift: 0, levels: vec![img] }
}

/// Fewer levels, lower-resolution images, dropped channels, fewer bits: per variant, against the
/// cache's atlas.
pub fn run(env: &Env, names: &[&str]) -> Result<()> {
    let mut md = String::new();
    for name in names {
        let (c, m) = crate::load(env, name)?;
        let a = Atlas::decode(&c, 0);
        let j = Judge::new(&a, m, c.res, 32);
        let all = c.total_bytes() as f64;
        md += &format!("\n### {name}\n\nPictures at 1080 rows, 60 degrees: L-1 = {:.0} m, L0 = {:.0} m, L1 = {:.0} m, L2 = {:.0} m, L3 = {:.0} m.\n\n", eval::dist_for(&m, -1.0), eval::dist_for(&m, 0.0), eval::dist_for(&m, 1.0), eval::dist_for(&m, 2.0), eval::dist_for(&m, 3.0));
        md += &eval::header();
        md += "\n";
        md += &eval::floor_row(&j);
        md += "\n";
        let mut add = |label: &str, b: f64, t: &Atlas| {
            let v = j.judge(t);
            md += &eval::row(label, b, b, &v);
            md += "\n";
            for (key, tag) in [("levels 1 and up", "levels1"), ("levels 2 and up", "levels2"), ("albedo+AO and normal at 1/2", "shade_half"), ("depth+coverage at 1/2", "depth_half"), ("no normal atlas", "normal_from_depth"), ("no visibility atlas", "no_vis"), ("depth to 5 bits", "depth_5bit")] {
                if label.starts_with(key) {
                    j.save_strip(env, tag, name, t, 1).unwrap();
                }
            }
            println!("{name}: {label} done");
        };
        add("the cache as it is", all, &a);
        for top in 1..c.mips.min(4) {
            add(&format!("levels {top} and up (1/{} resolution)", 1 << top), bytes(&c, |_, l| l >= top), &Atlas::decode(&c, top));
        }
        let with = |f: &dyn Fn(&mut Atlas)| {
            let mut t = a.clone();
            f(&mut t);
            t
        };
        add("normal at 1/2 resolution", all - bytes(&c, |i, l| i == 1 && l == 0), &with(&|t| t.nrm = Atlas::coarser(&a.nrm, 1)));
        add("normal at 1/4 resolution", all - bytes(&c, |i, l| i == 1 && l <= 1), &with(&|t| t.nrm = Atlas::coarser(&a.nrm, 2)));
        add("albedo+AO at 1/2 resolution", all - bytes(&c, |i, l| i == 0 && l == 0), &with(&|t| t.alb = Atlas::coarser(&a.alb, 1)));
        add("depth+coverage at 1/2 resolution", all - bytes(&c, |i, l| i == 2 && l == 0), &with(&|t| t.dep = Atlas::coarser(&a.dep, 1)));
        add("albedo+AO and normal at 1/2, depth full", all - bytes(&c, |i, l| i <= 1 && l == 0), &with(&|t| {
            t.alb = Atlas::coarser(&a.alb, 1);
            t.nrm = Atlas::coarser(&a.nrm, 1);
        }));
        add("albedo+AO at 1/2, normal at 1/4, depth full", all - bytes(&c, |i, l| (i == 0 && l == 0) || (i == 1 && l <= 1)), &with(&|t| {
            t.alb = Atlas::coarser(&a.alb, 1);
            t.nrm = Atlas::coarser(&a.nrm, 2);
        }));
        add("albedo+AO, normal at 1/2, visibility at 1/4, depth full", all - bytes(&c, |i, l| (i <= 1 || i == 3) && l == 0), &with(&|t| {
            t.alb = Atlas::coarser(&a.alb, 1);
            t.nrm = Atlas::coarser(&a.nrm, 1);
            t.vis = Atlas::coarser(&a.vis, 1);
        }));
        add("visibility at 1/4 resolution (now 1/2)", all - bytes(&c, |i, l| i == 3 && l == 0), &with(&|t| t.vis = Atlas::coarser(&a.vis, 1)));
        add("visibility at 1/8 resolution", all - bytes(&c, |i, l| i == 3 && l <= 1), &with(&|t| t.vis = Atlas::coarser(&a.vis, 2)));
        add("no visibility atlas (its mean everywhere)", all - bytes(&c, |i, _| i == 3), &with(&|t| t.vis = constant_vis(&a)));
        add("sky visibility folded into AO, spread alone as BC4", all - 0.5 * bytes(&c, |i, _| i == 3), &fold_sky_into_ao(&a));
        let ext_over_r = [c.res[0] as f32 / m.square as f32, c.res[1] as f32 / m.square as f32];
        add("no normal atlas (normals from the depth)", all - bytes(&c, |i, _| i == 1), &with(&|t| t.nrm = normals_from_depth(&a, ext_over_r)));
        // bits: what a format with fewer of them per texel would lose (sizes as the cache's: the
        // BC formats have no fewer-bit mode; this says which channels have precision to spare)
        for bits in [6, 5, 4] {
            add(&format!("depth to {bits} bits"), all, &with(&|t| t.dep = quantise(&a.dep, &[0], bits)));
        }
        for bits in [4, 2, 1] {
            add(&format!("coverage to {bits} bits"), all, &with(&|t| t.dep = quantise(&a.dep, &[1], bits)));
        }
        for bits in [6, 5, 4] {
            add(&format!("normal x, y to {bits} bits each"), all, &with(&|t| t.nrm = quantise(&a.nrm, &[0, 1], bits)));
        }
        for bits in [5, 4] {
            add(&format!("albedo to {bits} bits a channel"), all, &with(&|t| t.alb = quantise(&a.alb, &[0, 1, 2], bits)));
        }
        for bits in [4, 3] {
            add(&format!("AO to {bits} bits"), all, &with(&|t| t.alb = quantise(&a.alb, &[3], bits)));
        }
        add("visibility to 4 bits a channel", all, &with(&|t| t.vis = quantise(&a.vis, &[0, 1, 2], 4)));
    }
    std::fs::write(env.out.join("reduce.md"), &md)?;
    println!("{md}");
    Ok(())
}

/// Fewer views. A frame the pack leaves out is the bake's own picture of the plant from that
/// direction: draw that direction from the frames that are kept and compare with it. With every
/// `stride`-th frame kept, a left-out frame midway between kept ones is the worst direction of a
/// grid `stride` times coarser.
pub fn views(env: &Env, names: &[&str]) -> Result<()> {
    let mut md = String::from("| variant | frames kept | share of bytes | horizon views: dB | silhouette RMS | SSIM | views 20-40° up: dB | silhouette RMS | SSIM |");
    for l in LODS {
        md += &format!(" vs all frames, L{l} dB |");
    }
    md += "\n|---|---|---|---|---|---|---|---|---|";
    md += &"---|".repeat(LODS.len());
    md += "\n";
    for name in names {
        let (c, m) = crate::load(env, name)?;
        let a = Atlas::decode(&c, 0);
        let j = Judge::new(&a, m, c.res, 32);
        let n = c.grid;
        // the bake's own noise: the frame's view from its own frame, other random numbers
        let mut floor = [Vec::new(), Vec::new()];
        for (g, cells) in [[[0u32, 3], [0, 5], [0, 7]], [[3, 3], [3, 5], [5, 7]]].iter().enumerate() {
            for cell in cells {
                let p1 = render(&a, &j.info, c.res, Camera::Frame { cell: *cell }, Opts { spp: 16, force: Some(*cell), ..Opts::default() });
                let p2 = render(&a, &j.info, c.res, Camera::Frame { cell: *cell }, Opts { spp: 16, seed: 2, force: Some(*cell), ..Opts::default() });
                floor[g].push(compare(&p1, &p2));
            }
        }
        let mean = |v: &[render::PicErr]| (v.iter().map(|e| e.psnr).sum::<f64>() / v.len() as f64, v.iter().map(|e| e.alpha).sum::<f64>() / v.len() as f64, v.iter().map(|e| e.ssim).sum::<f64>() / v.len() as f64);
        let (h, e) = (mean(&floor[0]), mean(&floor[1]));
        md += &format!("| {name} | (noise floor) | | {:.1} | {:.3} | {:.3} | {:.1} | {:.3} | {:.3} |{}\n", h.0, h.1, h.2, e.0, e.1, e.2, j.floor.iter().map(|p| format!(" {:.1} |", p.psnr)).collect::<String>());
        for stride in [2u32, 3, 4, 5] {
            let kept = ((n - 1) / stride + 1).pow(2);
            let left_out = |i: u32| i % stride != 0;
            // horizon frames (row 0) midway between kept ones; frames further up likewise
            let horizon: Vec<[u32; 2]> = (1..n - 1).filter(|j| j % stride == stride / 2 && left_out(*j)).map(|j| [0, j]).collect();
            let up: Vec<[u32; 2]> = (1..6).flat_map(|i| (1..n - 1).map(move |j| [i, j])).filter(|c| c[0] % stride == stride / 2 && c[1] % stride == stride / 2 && left_out(c[0])).collect();
            let test = |cells: &[[u32; 2]]| {
                let errs: Vec<render::PicErr> = cells
                    .iter()
                    .map(|cell| {
                        let truth = render(&a, &j.info, c.res, Camera::Frame { cell: *cell }, Opts { spp: 16, force: Some(*cell), ..Opts::default() });
                        let got = render(&a, &j.info, c.res, Camera::Frame { cell: *cell }, Opts { spp: 16, stride, ..Opts::default() });
                        compare(&truth, &got)
                    })
                    .collect();
                mean(&errs)
            };
            let (h, e) = (test(&horizon), test(&up));
            let vs_all = j.judge_stride(&a, stride);
            if eval::pictured(name) && stride <= 3 {
                // the bake's own view of a left-out frame, the same view from the kept frames, difference x 4
                let cell = horizon[horizon.len() / 2];
                let truth = render(&a, &j.info, c.res, Camera::Frame { cell }, Opts { spp: 16, force: Some(cell), ..Opts::default() });
                let got = render(&a, &j.info, c.res, Camera::Frame { cell }, Opts { spp: 16, stride, ..Opts::default() });
                let d = render::difference(&truth, &got, 4.0);
                let (w, hh, rgb) = render::side_by_side(&[&truth, &got, &d], 1);
                render::save_png(&env.images.join(format!("views_every{stride}_{}.png", eval::short(name))), w, hh, &rgb)?;
                j.save_strip(env, &format!("views_every{stride}_vs_all"), name, &a, stride)?;
            }
            md += &format!(
                "| {name} | every {stride}: {kept} of {} | {:.0}% | {:.1} | {:.3} | {:.3} | {:.1} | {:.3} | {:.3} |{}\n",
                n * n,
                100.0 * kept as f64 / (n * n) as f64,
                h.0,
                h.1,
                h.2,
                e.0,
                e.1,
                e.2,
                vs_all.iter().map(|p| format!(" {:.1} |", p.psnr)).collect::<String>()
            );
            println!("{name}: stride {stride} done ({} horizon, {} raised test frames)", horizon.len(), up.len());
        }
    }
    std::fs::write(env.out.join("views.md"), &md)?;
    println!("{md}");
    Ok(())
}

/// How much of the atlas the plant covers, and what cropping each frame to its own plant (instead
/// of one rectangle for all frames) would leave on the GPU.
pub fn crop(env: &Env) -> Result<()> {
    let mut md = String::from("| variant | square frames | the engine's crop (one rectangle) | each frame its own rectangle | only blocks with plant in or next to them | texels covered |\n|---|---|---|---|---|---|\n");
    let (mut tot_uniform, mut tot_rect, mut tot_blocks) = (0f64, 0f64, 0f64);
    for name in SET {
        let (c, m) = crate::load(env, name)?;
        let d = Atlas::decode(&c, 0).dep.levels.remove(0);
        let n = c.grid as usize;
        let (fw, fh) = (c.res[0] as usize, c.res[1] as usize);
        let (mut rect, mut blocks, mut covered) = (0usize, 0usize, 0usize);
        for cy in 0..n {
            for cx in 0..n {
                let (mut x0, mut x1, mut y0, mut y1) = (fw, 0, fh, 0);
                for y in 0..fh {
                    for x in 0..fw {
                        if d.at(cx * fw + x, cy * fh + y)[1] > 0 {
                            covered += 1;
                            x0 = x0.min(x);
                            x1 = x1.max(x + 1);
                            y0 = y0.min(y);
                            y1 = y1.max(y + 1);
                        }
                    }
                }
                if x1 > x0 {
                    // a margin of 2 texels, then out to whole 16-texel steps (so that levels 1
                    // and 2 of the crop are whole blocks too)
                    let lo = |v: usize| v.saturating_sub(2) / 16 * 16;
                    let hi = |v: usize, max: usize| ((v + 2).div_ceil(16) * 16).min(max);
                    rect += (hi(x1, fw) - lo(x0)) * (hi(y1, fh) - lo(y0));
                }
                // blocks with a covered texel in them or within one texel of them
                for by in 0..fh / 4 {
                    for bx in 0..fw / 4 {
                        let any = (by * 4).saturating_sub(1)..(by * 4 + 5).min(fh);
                        let hit = any.clone().any(|y| ((bx * 4).saturating_sub(1)..(bx * 4 + 5).min(fw)).any(|x| d.at(cx * fw + x, cy * fh + y)[1] > 0));
                        blocks += hit as usize * 16;
                    }
                }
            }
        }
        let uniform = n * n * fw * fh;
        let square = n * n * (m.square as usize).pow(2);
        tot_uniform += uniform as f64;
        tot_rect += rect as f64;
        tot_blocks += blocks as f64;
        md += &format!(
            "| {name} | {:.0}% | 100% ({:.1} MB) | {:.0}% | {:.0}% | {:.0}% |\n",
            100.0 * square as f64 / uniform as f64,
            c.total_bytes() as f64 / 1e6,
            100.0 * rect as f64 / uniform as f64,
            100.0 * blocks as f64 / uniform as f64,
            100.0 * covered as f64 / uniform as f64
        );
    }
    md += &format!("| the set | | 100% | {:.0}% | {:.0}% | |\n", 100.0 * tot_rect / tot_uniform, 100.0 * tot_blocks / tot_uniform);
    std::fs::write(env.out.join("crop.md"), &md)?;
    println!("{md}");
    Ok(())
}
