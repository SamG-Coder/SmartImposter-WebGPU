//! Experiments on what views and variants have in common: a principal-component basis over the
//! views of a plant, one view predicted from its neighbour through the depth, what variants of a
//! species share, and what is left of a plant that is only ever seen far away.

use crate::atlas::{atlas_error, Atlas, Img};
use crate::cache::Cache;
use crate::eval::{self, Judge};
use crate::lossless;
use crate::render::{self, compare, frame_basis, frame_dir, render, Camera, Opts};
use crate::{Env, PIXEL_1080};
use anyhow::Result;
use rayon::prelude::*;

/// Eigenvalues (descending) and eigenvectors (columns) of a symmetric matrix: cyclic Jacobi.
fn eigen(mut a: Vec<f64>, n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut v = vec![0f64; n * n];
    for i in 0..n {
        v[i * n + i] = 1.0;
    }
    for _ in 0..60 {
        let off: f64 = (0..n).flat_map(|i| (0..i).map(move |j| (i, j))).map(|(i, j)| a[i * n + j] * a[i * n + j]).sum();
        if off < 1e-18 * (0..n).map(|i| a[i * n + i] * a[i * n + i]).sum::<f64>() {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                if a[p * n + q].abs() < 1e-300 {
                    continue;
                }
                let theta = (a[q * n + q] - a[p * n + p]) / (2.0 * a[p * n + q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (akp, akq) = (a[k * n + p], a[k * n + q]);
                    a[k * n + p] = c * akp - s * akq;
                    a[k * n + q] = s * akp + c * akq;
                }
                for k in 0..n {
                    let (apk, aqk) = (a[p * n + k], a[q * n + k]);
                    a[p * n + k] = c * apk - s * aqk;
                    a[q * n + k] = s * apk + c * aqk;
                }
                for k in 0..n {
                    let (vkp, vkq) = (v[k * n + p], v[k * n + q]);
                    v[k * n + p] = c * vkp - s * vkq;
                    v[k * n + q] = s * vkp + c * vkq;
                }
            }
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|x, y| a[y * n + y].total_cmp(&a[x * n + x]));
    let vals = order.iter().map(|&i| a[i * n + i]).collect();
    let mut vecs = vec![0f64; n * n];
    for (k, &i) in order.iter().enumerate() {
        for r in 0..n {
            vecs[r * n + k] = v[r * n + i];
        }
    }
    (vals, vecs)
}

/// The frames of an image as rows of a matrix (f32, 0..255), `ch` channels kept.
fn frame_rows(img: &Img, grid: usize, chans: &[usize]) -> Vec<Vec<f32>> {
    let (fw, fh) = (img.w / grid, img.h / grid);
    (0..grid * grid)
        .into_par_iter()
        .map(|f| {
            let (cx, cy) = (f % grid, f / grid);
            let mut row = Vec::with_capacity(fw * fh * chans.len());
            for y in 0..fh {
                for x in 0..fw {
                    let t = img.at(cx * fw + x, cy * fh + y);
                    for &c in chans {
                        row.push(t[c] as f32 / 257.0);
                    }
                }
            }
            row
        })
        .collect()
}

/// RMS error (8-bit steps, over the texels the plant covers) of the frames rebuilt from the mean
/// and the first k principal components, for each k in `ks`.
fn pca_error(rows: &[Vec<f32>], cover: &[Vec<f32>], per_texel: usize, ks: &[usize]) -> Vec<f64> {
    let n = rows.len();
    let len = rows[0].len();
    let mut mean = vec![0f32; len];
    for r in rows {
        for (m, v) in mean.iter_mut().zip(r) {
            *m += v / n as f32;
        }
    }
    let x: Vec<Vec<f32>> = rows.iter().map(|r| r.iter().zip(&mean).map(|(v, m)| v - m).collect()).collect();
    let gram: Vec<f64> = (0..n * n).into_par_iter().map(|k| if k % n <= k / n { x[k / n].iter().zip(&x[k % n]).map(|(a, b)| *a as f64 * *b as f64).sum() } else { 0.0 }).collect();
    let mut g = gram.clone();
    for i in 0..n {
        for j in i + 1..n {
            g[i * n + j] = gram[j * n + i];
        }
    }
    let (vals, vecs) = eigen(g, n);
    let kmax = *ks.iter().max().unwrap();
    // basis image k = sum_f vecs[f][k] x[f] / sqrt(val k); coefficient of frame f = vecs[f][k] sqrt(val k)
    let basis: Vec<Vec<f32>> = (0..kmax.min(n))
        .into_par_iter()
        .map(|k| {
            let s = 1.0 / vals[k].max(1e-12).sqrt();
            let mut b = vec![0f32; len];
            for f in 0..n {
                let w = (vecs[f * n + k] * s) as f32;
                for (o, v) in b.iter_mut().zip(&x[f]) {
                    *o += w * v;
                }
            }
            b
        })
        .collect();
    let covered: f64 = cover.iter().map(|c| c.iter().filter(|v| **v > 0.0).count() as f64).sum::<f64>() * per_texel as f64;
    ks.iter()
        .map(|&k| {
            let se: f64 = (0..n)
                .into_par_iter()
                .map(|f| {
                    let mut resid = x[f].clone();
                    for (kk, b) in basis.iter().enumerate().take(k) {
                        let c = (vecs[f * n + kk] * vals[kk].max(0.0).sqrt()) as f32;
                        for (r, v) in resid.iter_mut().zip(b) {
                            *r -= c * v;
                        }
                    }
                    resid.chunks_exact(per_texel).zip(&cover[f]).filter(|(_, c)| **c > 0.0).map(|(r, _)| r.iter().map(|v| (*v as f64).powi(2)).sum::<f64>()).sum::<f64>()
                })
                .sum();
            (se / covered).sqrt()
        })
        .collect()
}

pub fn pca(env: &Env, names: &[&str]) -> Result<()> {
    let ks = [1usize, 2, 4, 8, 16, 36, 72, 143];
    let mut md = String::from("RMS error in 8-bit steps over the texels the plant covers, of the views rebuilt from k basis images (level 1 of the atlas, 144 views).\n\n| variant | image |");
    for k in ks {
        md += &format!(" k={k} |");
    }
    md += "\n|---|---|";
    md += &"---|".repeat(ks.len());
    md += "\n";
    for name in names {
        let (c, _) = crate::load(env, name)?;
        let a = Atlas::decode(&c, 1);
        let grid = c.grid as usize;
        let cover = frame_rows(&a.dep.levels[0], grid, &[1]);
        for (label, img, chans) in [("albedo (3 channels)", &a.alb.levels[0], vec![0, 1, 2]), ("AO", &a.alb.levels[0], vec![3]), ("normal x, y", &a.nrm.levels[0], vec![0, 1]), ("depth", &a.dep.levels[0], vec![0]), ("coverage (all texels)", &a.dep.levels[0], vec![1])] {
            let rows = frame_rows(img, grid, &chans);
            let all: Vec<Vec<f32>> = cover.iter().map(|c| vec![1.0; c.len()]).collect();
            let e = pca_error(&rows, if label.starts_with("coverage") { &all } else { &cover }, chans.len(), &ks);
            md += &format!("| {name} | {label} |{}\n", e.iter().map(|v| format!(" {v:.2} |")).collect::<String>());
            println!("{name}: pca {label} done");
        }
    }
    std::fs::write(env.out.join("pca.md"), &md)?;
    println!("{md}");
    Ok(())
}

/// One view predicted from the next one along the horizon by moving its texels through their
/// depth: how much of the view the prediction reaches and how far off it is.
pub fn predict(env: &Env, names: &[&str]) -> Result<()> {
    let mut md = String::from("| variant | texels of the view reached | albedo: spread within the view | albedo: error of the prediction | gain | depth: error of the prediction (8-bit steps) |\n|---|---|---|---|---|---|\n");
    for name in names {
        let (c, m) = crate::load(env, name)?;
        let a = Atlas::decode(&c, 0);
        let (n, fw, fh) = (c.grid as usize, c.res[0] as usize, c.res[1] as usize);
        let ext = [m.radius * c.res[0] as f32 / m.square as f32, m.radius * c.res[1] as f32 / m.square as f32];
        let (dep, alb) = (&a.dep.levels[0], &a.alb.levels[0]);
        let (mut reached, mut total, mut se, mut var, mut dse) = (0f64, 0f64, 0f64, 0f64, 0f64);
        for (src, dst) in [([0usize, 4usize], [0usize, 5usize]), ([0, 6], [0, 5]), ([3, 4], [3, 5]), ([4, 5], [3, 5])] {
            let (fs, fd) = (frame_dir([src[0] as f32, src[1] as f32], n as f32), frame_dir([dst[0] as f32, dst[1] as f32], n as f32));
            let ((rs, us), (rd, ud)) = (frame_basis(fs), frame_basis(fd));
            // z-buffer in the target frame: depth and colour of the nearest point that lands there
            let mut zbuf = vec![f32::MIN; fw * fh];
            let mut col = vec![[0f32; 3]; fw * fh];
            for y in 0..fh {
                for x in 0..fw {
                    let t = dep.at(src[0] * fw + x, src[1] * fh + y);
                    if t[1] == 0 {
                        continue;
                    }
                    let z = (t[0] as f32 / 65535.0 * 2.0 - 1.0) * m.radius;
                    let (px, py) = (((x as f32 + 0.5) / fw as f32 - 0.5) * 2.0 * ext[0], ((y as f32 + 0.5) / fh as f32 - 0.5) * 2.0 * ext[1]);
                    let p: [f32; 3] = std::array::from_fn(|k| rs[k] * px + us[k] * py + fs[k] * z);
                    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
                    let (tx, ty, tz) = ((dot(p, rd) / (2.0 * ext[0]) + 0.5) * fw as f32, (dot(p, ud) / (2.0 * ext[1]) + 0.5) * fh as f32, dot(p, fd));
                    if tx < 0.0 || ty < 0.0 || tx >= fw as f32 || ty >= fh as f32 {
                        continue;
                    }
                    let i = ty as usize * fw + tx as usize;
                    if tz > zbuf[i] {
                        zbuf[i] = tz;
                        let c = alb.at(src[0] * fw + x, src[1] * fh + y);
                        col[i] = [c[0] as f32 / 257.0, c[1] as f32 / 257.0, c[2] as f32 / 257.0];
                    }
                }
            }
            // against the target view
            let mut mean = [0f64; 3];
            let mut cnt = 0f64;
            for y in 0..fh {
                for x in 0..fw {
                    if dep.at(dst[0] * fw + x, dst[1] * fh + y)[1] > 0 {
                        let c = alb.at(dst[0] * fw + x, dst[1] * fh + y);
                        (0..3).for_each(|k| mean[k] += c[k] as f64 / 257.0);
                        cnt += 1.0;
                    }
                }
            }
            mean = mean.map(|v| v / cnt.max(1.0));
            for y in 0..fh {
                for x in 0..fw {
                    let t = dep.at(dst[0] * fw + x, dst[1] * fh + y);
                    if t[1] == 0 {
                        continue;
                    }
                    total += 1.0;
                    let c = alb.at(dst[0] * fw + x, dst[1] * fh + y);
                    (0..3).for_each(|k| var += (c[k] as f64 / 257.0 - mean[k]).powi(2) / 3.0);
                    let i = y * fw + x;
                    if zbuf[i] > f32::MIN {
                        reached += 1.0;
                        (0..3).for_each(|k| se += (c[k] as f64 / 257.0 - col[i][k] as f64).powi(2) / 3.0);
                        let z = (t[0] as f32 / 65535.0 * 2.0 - 1.0) * m.radius;
                        dse += (((z - zbuf[i]) / m.radius * 127.5) as f64).powi(2);
                    }
                }
            }
        }
        let (spread, err) = ((var / total).sqrt(), (se / reached.max(1.0)).sqrt());
        md += &format!("| {name} | {:.0}% | {:.1} | {:.1} | {:.1} dB | {:.1} |\n", 100.0 * reached / total, spread, err, 20.0 * (spread / err).log10(), (dse / reached.max(1.0)).sqrt());
    }
    std::fs::write(env.out.join("predict.md"), &md)?;
    println!("{md}");
    Ok(())
}

/// What variants share: a snow-laden fork against the tree it was made from, variants of one
/// species compressed together, and identical blocks within and between atlases.
pub fn variants(env: &Env) -> Result<()> {
    let mut md = String::new();
    md += "Snow forks against the plain tree (same mesh, snow added): the error of using the plain tree's image in place of the fork's, and the share of the fork's blocks that are byte-identical to the plain tree's.\n\n| pair | albedo | AO | normal ° | depth | coverage | vis | identical blocks: albedo+AO | normal | depth+cov | visibility |\n|---|---|---|---|---|---|---|---|---|---|---|\n";
    for (plain, snow) in [("Tree_Norway_Spruce_01_A", "Tree_Norway_Spruce_01_A_Snow"), ("Tree_Baltic_Pine_01_C", "Tree_Baltic_Pine_01_C_Snow")] {
        let (cp, _) = crate::load(env, plain)?;
        let (cs, _) = crate::load(env, snow)?;
        if (cp.grid, cp.res, cp.mips) != (cs.grid, cs.res, cs.mips) {
            md += &format!("| {snow} | (another frame size than {plain}) |\n");
            continue;
        }
        let e = atlas_error(&Atlas::decode(&cs, 0), &Atlas::decode(&cp, 0));
        let same = |img: usize| {
            let (rp, rs) = (cp.region(img, 0).unwrap(), cs.region(img, 0).unwrap());
            let (a, b) = (cp.bytes_of(rp), cs.bytes_of(rs));
            100.0 * a.chunks_exact(16).zip(b.chunks_exact(16)).filter(|(x, y)| x == y).count() as f64 / (a.len() / 16) as f64
        };
        md += &format!("| {snow} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.0}% | {:.0}% | {:.0}% | {:.0}% |\n", e.albedo, e.ao, e.normal_deg, e.depth, e.coverage, e.vis, same(0), same(1), same(2), same(3));
    }

    md += "\nVariants of a species compressed together (zstd -22, 128 MB window, blocks with fields split) against each on its own:\n\n| species | variants | each on its own | together | saved |\n|---|---|---|---|---|\n";
    for species in ["Tree_English_Oak_Forest_01", "Tree_Silver_Birch_01", "Shrub_Heather_01", "Tall_Grass_Patch"] {
        let files: Vec<Cache> = crate::cache::list(&env.cache_dir)?.into_iter().filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(species)).map(|p| Cache::open(&p, true)).collect::<Result<_>>()?;
        let planes: Vec<Vec<u8>> = files.par_iter().map(|c| c.regions.iter().flat_map(|r| lossless::split(r.img, c.bytes_of(r), false)).collect()).collect();
        let alone: usize = planes.par_iter().map(|p| lossless::zstd_bytes(p, 22, 27).len()).sum();
        let together = lossless::zstd_bytes(&planes.concat(), 22, 27).len();
        md += &format!("| {species} | {} | {:.2} MB | {:.2} MB | {:.1}% |\n", files.len(), alone as f64 / 1e6, together as f64 / 1e6, 100.0 * (1.0 - together as f64 / alone as f64));
    }

    md += "\nBlocks that occur more than once (level 0, blocks with plant in them only): the share a table of unique blocks would save.\n\n| variant | albedo+AO | normal | depth+cov |\n|---|---|---|---|\n";
    for name in ["Tree_English_Oak_Forest_01_A", "Tree_Norway_Spruce_01_A", "Shrub_Heather_01_A"] {
        let (c, _) = crate::load(env, name)?;
        let dep = c.bytes_of(c.region(2, 0).unwrap());
        md += &format!("| {name} |");
        for img in 0..3 {
            let d = c.bytes_of(c.region(img, 0).unwrap());
            let mut seen = std::collections::HashSet::new();
            let (mut n, mut dup) = (0usize, 0usize);
            for (b, db) in d.chunks_exact(16).zip(dep.chunks_exact(16)) {
                // coverage block (second half of depth+cov): both endpoints 0/1 and flat = empty
                if db[8] <= 1 && db[9] == 0 {
                    continue;
                }
                n += 1;
                dup += !seen.insert(b) as usize;
            }
            md += &format!(" {:.1}% |", 100.0 * dup as f64 / n.max(1) as f64);
        }
        md += "\n";
    }
    std::fs::write(env.out.join("variants.md"), &md)?;
    println!("{md}");
    Ok(())
}

/// The far-only pack: the coarse levels alone, with fewer views, drawn at the distances where
/// the engine uses those levels and beyond.
pub fn far(env: &Env, names: &[&str]) -> Result<()> {
    let lods = [2.0f32, 3.0, 4.0, 5.0, 6.0];
    let mut md = String::from("| variant | pack | brotli KB | GPU KB |");
    for l in lods {
        md += &format!(" L{l}: dB (plant height px) |");
    }
    md += "\n|---|---|---|---|";
    md += &"---|".repeat(lods.len());
    md += "\n";
    for name in names {
        let (c, m) = crate::load(env, name)?;
        let a = Atlas::decode(&c, 0);
        let j = Judge::new(&a, m, c.res, 32);
        let pics = |t: &Atlas, stride: u32, seed: u32| -> Vec<render::Picture> {
            lods.iter().map(|l| render(t, &j.info, c.res, Camera::Perspective { dir: eval::view_dirs(c.grid)[0], dist: eval::dist_for(&m, *l), pixel: PIXEL_1080 }, Opts { spp: 64, seed, stride, ..Opts::default() })).collect()
        };
        let reference = pics(&a, 1, 1);
        let floor = pics(&a, 1, 2);
        md += &format!("| {name} | (noise floor) | | |{}\n", reference.iter().zip(&floor).map(|(r, t)| format!(" {:.1} ({}) |", compare(r, t).psnr, r.h)).collect::<String>());
        // pictures at L3 and L4, 4x: the cache; levels 2+; levels 3+ with 36, 16 and 4 views
        let mut shown: Vec<render::Picture> = Vec::new();
        for top in 2..c.mips {
            let t = Atlas::decode(&c, top);
            let bc: usize = c.regions.iter().filter(|r| r.level >= top).map(|r| r.bytes).sum();
            let br: usize = c.regions.iter().filter(|r| r.level >= top).map(|r| lossless::brotli_bytes(&lossless::split(r.img, c.bytes_of(r), false), 11).len()).sum();
            for stride in [1u32, 2, 3, 5, 11] {
                let kept = ((c.grid - 1) / stride + 1).pow(2) as f64 / (c.grid * c.grid) as f64;
                let mut p = pics(&t, stride, 1);
                if eval::pictured(name) && ((top == 2 && stride == 1) || (top == 3 && [2, 3, 11].contains(&stride))) {
                    shown.push(p.remove(2));
                    shown.push(p.remove(1));
                    p = pics(&t, stride, 1);
                }
                md += &format!(
                    "| {name} | levels {top}+ (1/{} res), {} views | {:.0} | {:.0} |{}\n",
                    1 << top,
                    ((c.grid - 1) / stride + 1).pow(2),
                    br as f64 * kept / 1e3,
                    bc as f64 * kept / 1e3,
                    reference.iter().zip(&p).map(|(r, t)| format!(" {:.1} |", compare(r, t).psnr)).collect::<String>()
                );
            }
            println!("{name}: far levels {top}+ done");
        }
        if !shown.is_empty() {
            for (k, file) in [(1usize, "far_L3"), (2, "far_L4")] {
                let mut row: Vec<&render::Picture> = vec![&reference[k]];
                // shown holds (L4, L3) pairs in the order pushed
                row.extend(shown.chunks(2).map(|pair| &pair[2 - k]));
                let (w, h, rgb) = render::side_by_side(&row, 4);
                render::save_png(&env.images.join(format!("{file}_{}.png", eval::short(name))), w, h, &rgb)?;
            }
        }
    }
    std::fs::write(env.out.join("far.md"), &md)?;
    println!("{md}");
    Ok(())
}

/// What a lookup costs: one trilinear fetch of the four atlases on one CPU thread, against k
/// basis images per lookup and a small decoder network. A stand-in for the GPU cost (not timed
/// on the GPU): the ratios are what matters.
pub fn cost(env: &Env) -> Result<()> {
    let (c, _) = crate::load(env, "Tree_English_Oak_Forest_01_A")?;
    let a = Atlas::decode(&c, 0);
    let n = 4_000_000usize;
    let uv = |i: usize| ((i as f32 * 0.618_034).fract(), (i as f32 * 0.754_877_7).fract());
    let t = std::time::Instant::now();
    let mut acc = 0f32;
    let (mut o4, mut o2) = ([0f32; 4], [0f32; 2]);
    for i in 0..n {
        let (u, v) = uv(i);
        a.alb.sample(u, v, 0.4, &mut o4);
        acc += o4[0];
        a.nrm.sample(u, v, 0.4, &mut o2);
        acc += o2[0];
        a.vis.sample(u, v, 0.4, &mut o4);
        acc += o4[0];
    }
    let fetch = t.elapsed().as_secs_f64() / n as f64 * 1e9;
    // decoder network: 8 latent channels (one trilinear fetch of two 4-channel images) -> 32 -> 32 -> 6
    let w1: Vec<f32> = (0..8 * 32).map(|i| ((i * 37 % 101) as f32 / 101.0) - 0.5).collect();
    let w2: Vec<f32> = (0..32 * 32).map(|i| ((i * 53 % 103) as f32 / 103.0) - 0.5).collect();
    let w3: Vec<f32> = (0..32 * 6).map(|i| ((i * 29 % 107) as f32 / 107.0) - 0.5).collect();
    let t = std::time::Instant::now();
    for i in 0..n {
        let (u, v) = uv(i);
        let mut lat = [0f32; 8];
        a.alb.sample(u, v, 0.4, &mut o4);
        lat[..4].copy_from_slice(&o4);
        a.vis.sample(u, v, 0.4, &mut o4);
        lat[4..].copy_from_slice(&o4);
        let mut h1 = [0f32; 32];
        for (k, h) in h1.iter_mut().enumerate() {
            *h = (0..8).map(|q| lat[q] * w1[k * 8 + q]).sum::<f32>().max(0.0);
        }
        let mut h2 = [0f32; 32];
        for (k, h) in h2.iter_mut().enumerate() {
            *h = (0..32).map(|q| h1[q] * w2[k * 32 + q]).sum::<f32>().max(0.0);
        }
        for k in 0..6 {
            acc += (0..32).map(|q| h2[q] * w3[k * 32 + q]).sum::<f32>();
        }
    }
    let net = t.elapsed().as_secs_f64() / n as f64 * 1e9;
    let md = format!(
        "One shading lookup on one CPU thread (albedo+AO, normal, visibility, trilinear): {fetch:.0} ns. With k basis images in place of each image: k times that ({:.0} ns at k = 8, {:.0} ns at k = 16). A decoder network (8 latent channels from two fetches, two hidden layers of 32, 6 outputs: 1,472 multiply-adds): {net:.0} ns, {:.1}x the plain lookup. (checksum {acc:.1})\n",
        fetch * 8.0,
        fetch * 16.0,
        net / fetch
    );
    std::fs::write(env.out.join("cost.md"), &md)?;
    println!("{md}");
    Ok(())
}
