//! A CPU port of the primary-ray path of shaders/impostor.rint (frame choice, mip choice, the
//! height-field march with its shell and stochastic coverage) and of what impostor.rchit reads
//! from the atlases, shaded with one sun and a sky term. It is not the engine's path tracer: no
//! shadow rays, no bounce, no TAA. It is the same sampling of the same data, which is what the
//! experiments change, with the same random numbers for the reference and the test.

use crate::atlas::{oct_decode, Atlas};
use crate::cache::Meta;
use rayon::prelude::*;

type V3 = [f32; 3];
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: V3) -> V3 {
    mul(a, 1.0 / dot(a, a).sqrt())
}

pub fn hemi_oct_encode(d: V3) -> [f32; 2] {
    let y = d[1].max(0.0);
    let l = d[0].abs() + y + d[2].abs();
    let (x, z) = (d[0] / l, d[2] / l);
    [(x + z) * 0.5 + 0.5, (x - z) * 0.5 + 0.5]
}
pub fn hemi_oct_decode(uv: [f32; 2]) -> V3 {
    let o = [uv[0] * 2.0 - 1.0, uv[1] * 2.0 - 1.0];
    let p = [(o[0] + o[1]) * 0.5, (o[0] - o[1]) * 0.5];
    norm([p[0], 1.0 - p[0].abs() - p[1].abs(), p[1]])
}
pub fn frame_dir(cell: [f32; 2], n: f32) -> V3 {
    hemi_oct_decode([cell[0] / (n - 1.0), cell[1] / (n - 1.0)])
}
pub fn frame_basis(f: V3) -> (V3, V3) {
    let up = if f[1].abs() > 0.999 { [0.0, 0.0, -1.0] } else { [0.0, 1.0, 0.0] };
    let r = norm(cross(up, f));
    (r, cross(f, r))
}

fn pcg(v: u32) -> u32 {
    let s = v.wrapping_mul(747796405).wrapping_add(2891336453);
    let w = ((s >> ((s >> 28) + 4)) ^ s).wrapping_mul(277803737);
    (w >> 22) ^ w
}
struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = pcg(self.0);
        (self.0 >> 8) as f32 / 16777216.0
    }
}

/// What the shader has per variant (ImpostorInfo) for the atlas being drawn.
#[derive(Clone, Copy)]
pub struct Info {
    pub c: V3,
    pub r: f32,
    /// half the frame's width and height, metres
    pub ext: [f32; 2],
    pub bmin: V3,
    pub bmax: V3,
}

impl Info {
    /// `res0`: the cache's level-0 frame (the crop of the square frame).
    pub fn new(m: &Meta, res0: [u32; 2]) -> Info {
        Info { c: m.centre, r: m.radius, ext: [m.radius * res0[0] as f32 / m.square as f32, m.radius * res0[1] as f32 / m.square as f32], bmin: m.bmin, bmax: m.bmax }
    }
}

struct Ctx<'a> {
    a: &'a Atlas,
    i: Info,
    n: f32,
    res: [f32; 2],
    lod: f32,
    march_lod: f32,
    thr: f32,
}

const SHELL: f32 = 0.12;

impl Ctx<'_> {
    fn atlas_uv(&self, cell: [f32; 2], uv: [f32; 2]) -> [f32; 2] {
        let pad = [self.lod.exp2() * 0.5 / self.res[0], self.lod.exp2() * 0.5 / self.res[1]];
        [(cell[0] + uv[0].clamp(pad[0], 1.0 - pad[0])) / self.n, (cell[1] + uv[1].clamp(pad[1], 1.0 - pad[1])) / self.n]
    }
    fn depth_cov(&self, cell: [f32; 2], uv: [f32; 2]) -> [f32; 2] {
        let a = self.atlas_uv(cell, uv);
        let mut o = [0f32; 2];
        self.a.dep.sample(a[0], a[1], self.march_lod, &mut o);
        o
    }
    fn solid(&self, cell: [f32; 2], s: V3, thick: f32) -> bool {
        if !(0.0..=1.0).contains(&s[0]) || !(0.0..=1.0).contains(&s[1]) {
            return false;
        }
        let dz = self.depth_cov(cell, [s[0], s[1]]);
        let z = dz[0] * 2.0 - 1.0;
        dz[1] > 0.02 && s[2] <= z && (thick <= 0.0 || s[2] >= z - thick)
    }
    fn coverage_at(&self, cell: [f32; 2], uv: [f32; 2]) -> f32 {
        if !(0.0..=1.0).contains(&uv[0]) || !(0.0..=1.0).contains(&uv[1]) {
            return 0.0;
        }
        self.depth_cov(cell, uv)[1]
    }
    /// impostor.rint marchFrame for a camera ray (frontOnly, not layered).
    fn march(&self, cell: [f32; 2], o: V3, d: V3, t0: f32, t1: f32, max_steps: i32) -> Option<(f32, [f32; 2])> {
        let f = frame_dir(cell, self.n);
        let (r, u) = frame_basis(f);
        let s = [0.5 / self.i.ext[0], 0.5 / self.i.ext[1]];
        let q0 = sub(o, self.i.c);
        let a = [dot(q0, r) * s[0] + 0.5, dot(q0, u) * s[1] + 0.5, dot(q0, f) / self.i.r];
        let b = [dot(d, r) * s[0], dot(d, u) * s[1], dot(d, f) / self.i.r];
        let depth_span = b[2].abs() * (t1 - t0);
        let steps = ((depth_span / (0.8 * SHELL)).ceil() as i32).clamp(6, max_steps);
        let dt = (t1 - t0) / steps as f32;
        let mut t_prev = t0;
        let mut inside = false;
        let at = |t: f32| add(a, mul(b, t));
        for i in 0..=steps {
            let t = t0 + dt * i as f32;
            let sol = self.solid(cell, at(t), SHELL);
            if inside || i == 0 {
                inside = sol;
                t_prev = t;
                continue;
            }
            if sol {
                let (mut lo, mut hi) = (t_prev, t);
                for _ in 0..6 {
                    let mid = 0.5 * (lo + hi);
                    if self.solid(cell, at(mid), SHELL) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                let sc = at(hi);
                if self.coverage_at(cell, [sc[0], sc[1]]) > self.thr {
                    return Some((hi, [sc[0], sc[1]]));
                }
                inside = true;
            }
            t_prev = t;
        }
        None
    }
}

/// impostor.rint pickFrame, over the frames a pack keeps: every `stride`-th of the grid.
pub fn pick_frame(n: f32, stride: u32, v: V3, xi: f32) -> [f32; 2] {
    let st = stride as f32;
    let nc = ((n - 1.0) / st).floor() + 1.0; // frames kept per side
    let e = hemi_oct_encode(v);
    let gp = [e[0] * (n - 1.0) / st, e[1] * (n - 1.0) / st];
    let base = [gp[0].floor().min(nc - 2.0), gp[1].floor().min(nc - 2.0)];
    let fr = [(gp[0] - base[0]).min(1.0), (gp[1] - base[1]).min(1.0)];
    let (cells, mut w): ([[f32; 2]; 3], V3) = if fr[0] + fr[1] < 1.0 {
        ([base, [base[0] + 1.0, base[1]], [base[0], base[1] + 1.0]], [1.0 - fr[0] - fr[1], fr[0], fr[1]])
    } else {
        ([[base[0] + 1.0, base[1] + 1.0], [base[0] + 1.0, base[1]], [base[0], base[1] + 1.0]], [fr[0] + fr[1] - 1.0, 1.0 - fr[1], 1.0 - fr[0]])
    };
    w = w.map(|x| x * x);
    w = w.map(|x| x * x);
    let sum = w[0] + w[1] + w[2];
    w = w.map(|x| x / sum);
    let c = cells[if xi < w[0] { 0 } else if xi < w[0] + w[1] { 1 } else { 2 }];
    [c[0] * st, c[1] * st]
}

#[derive(Clone, Copy)]
pub enum Camera {
    /// A camera `dist` metres from the plant's centre in direction `dir` (plant to camera), with
    /// `pixel` radians per pixel (the engine's camFwd.w: 2 tan(fov/2) / height).
    Perspective { dir: V3, dist: f32, pixel: f32 },
    /// The orthographic view a frame was baked from, one ray per `ss` x `ss` sub-texel.
    Frame { cell: [u32; 2] },
}

#[derive(Clone, Copy)]
pub struct Opts {
    pub spp: u32,
    pub seed: u32,
    /// frames kept: every `stride`-th
    pub stride: u32,
    /// march only this frame (the frame's own view: the bake itself)
    pub force: Option<[u32; 2]>,
    /// what is shown: 0 lit, 1 albedo, 2 normal, 3 depth
    pub show: u32,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { spp: 16, seed: 1, stride: 1, force: None, show: 0 }
    }
}

pub struct Picture {
    pub w: usize,
    pub h: usize,
    /// sRGB, 8 bits, top row first
    pub rgb: Vec<u8>,
    /// share of each pixel's rays that hit the plant
    pub alpha: Vec<f32>,
}

const SUN: V3 = [0.55, 0.62, 0.56];
const SKY: V3 = [0.50, 0.68, 0.95];

fn shade(a: [f32; 4], nxy: [f32; 2], vs: [f32; 4], show: u32, depth01: f32) -> V3 {
    let alb = [a[0] * a[0], a[1] * a[1], a[2] * a[2]];
    let n = oct_decode([nxy[0] * 2.0 - 1.0, nxy[1] * 2.0 - 1.0]);
    match show {
        1 => return alb,
        2 => return [n[0] * 0.5 + 0.5, n[1] * 0.5 + 0.5, n[2] * 0.5 + 0.5].map(|x: f32| x * x),
        3 => return [depth01 * depth01; 3],
        _ => {}
    }
    let spread = vs[1].clamp(0.2, 1.0);
    let sky_vis = (vs[0] + 2.0 * (vs[2] - 0.5)).clamp(0.0, 1.0);
    let ao = a[3] * (0.7 + 0.3 * sky_vis);
    let l = norm(SUN);
    let lambert = (dot(n, l) * spread).max(0.0);
    // leaves let light through: the engine's transmission, with the species' mean (0.33 x 0.5)
    let leaf = ((alb[1] / alb[0].max(1e-4) - 0.85) / 0.15).clamp(0.0, 1.0);
    let back = (-dot(n, l)).max(0.0) * 0.165 * leaf;
    let sun = [2.4, 2.25, 2.0];
    let amb = [0.40, 0.52, 0.72].map(|s: f32| s * ao * (0.6 + 0.4 * n[1]));
    std::array::from_fn(|c| alb[c] * (sun[c] * (lambert + back) + amb[c]))
}

fn tonemap(c: f32) -> u8 {
    let x = c / (1.0 + c);
    (x.max(0.0).powf(1.0 / 2.2) * 255.0 + 0.5).min(255.0) as u8
}

/// Draw the plant. `ref_res`: the level-0 frame of the cache (sets the picture's size, so every
/// pack of a plant gives the same picture size).
pub fn render(atlas: &Atlas, info: &Info, ref_res: [u32; 2], cam: Camera, o: Opts) -> Picture {
    let n = atlas.grid as f32;
    let res = [atlas.res[0] as f32, atlas.res[1] as f32];
    let texel = 2.0 * info.ext[0] / res[0];
    // picture: the frame's rectangle, seen at the camera's scale
    let (w, h, px_m) = match cam {
        Camera::Perspective { dist, pixel, .. } => {
            let m = dist * pixel; // metres per pixel at the plant
            let half_w = (info.ext[0] / m).ceil().max(2.0) as usize + 1;
            let half_h = (info.ext[1] / m).ceil().max(2.0) as usize + 1;
            (2 * half_w, 2 * half_h, m)
        }
        Camera::Frame { .. } => (ref_res[0] as usize, ref_res[1] as usize, 2.0 * info.ext[0] / ref_res[0] as f32),
    };
    let rows: Vec<(Vec<u8>, Vec<f32>)> = (0..h)
        .into_par_iter()
        .map(|py| {
            let mut rgb = vec![0u8; w * 3];
            let mut alpha = vec![0f32; w];
            for px in 0..w {
                let mut rng = Rng(pcg(px as u32 ^ pcg(py as u32 ^ pcg(o.seed))));
                let mut sum = [0f32; 3];
                let mut hits = 0u32;
                for s in 0..o.spp {
                    // stratified sub-pixel, coverage threshold and frame choice
                    let g = (o.spp as f32).sqrt().ceil() as u32;
                    let jx = ((s % g) as f32 + rng.next()) / g as f32 - 0.5;
                    let jy = ((s / g) as f32 + rng.next()) / g as f32 - 0.5;
                    let thr = 0.03 + 0.94 * ((s.wrapping_mul(7) % o.spp) as f32 + rng.next()) / o.spp as f32;
                    let xi = ((s.wrapping_mul(11) % o.spp) as f32 + rng.next()) / o.spp as f32;
                    let (x, y) = (px as f32 + 0.5 + jx - w as f32 * 0.5, h as f32 * 0.5 - (py as f32 + 0.5 + jy));
                    let (ro, rd, lod_exact, view) = match cam {
                        Camera::Perspective { dir, dist, pixel } => {
                            let f = norm(dir);
                            let (r, u) = frame_basis(f);
                            let ro = add(info.c, mul(f, dist));
                            let rd = norm(add(mul(f, -1.0), add(mul(r, x * pixel), mul(u, y * pixel))));
                            // footprint at the box entry: the distance to the plant, near enough
                            (ro, rd, ((dist - info.r * 0.5).max(1e-3) * pixel / texel).max(1e-6).log2(), mul(rd, -1.0))
                        }
                        Camera::Frame { cell } => {
                            let f = frame_dir([cell[0] as f32, cell[1] as f32], n);
                            let (r, u) = frame_basis(f);
                            let ro = add(info.c, add(mul(f, 1.05 * info.r), add(mul(r, x * px_m), mul(u, y * px_m))));
                            (ro, mul(f, -1.0), 0.0, f)
                        }
                    };
                    // the plant's box
                    let (mut t0, mut t1) = (0.0f32, f32::MAX);
                    for k in 0..3 {
                        let inv = 1.0 / rd[k];
                        let (ta, tb) = ((info.bmin[k] - ro[k]) * inv, (info.bmax[k] - ro[k]) * inv);
                        t0 = t0.max(ta.min(tb));
                        t1 = t1.min(ta.max(tb));
                    }
                    if t0 >= t1 {
                        continue;
                    }
                    let lod = (lod_exact - 0.75).clamp(0.0, (atlas.mips - 1) as f32);
                    let ctx = Ctx { a: atlas, i: *info, n, res, lod, march_lod: (lod + 0.5).floor(), thr };
                    let cell = match o.force {
                        Some(c) => [c[0] as f32, c[1] as f32],
                        None => pick_frame(n, o.stride, view, xi),
                    };
                    let Some((_t, uv)) = ctx.march(cell, ro, rd, t0, t1, 40) else { continue };
                    let auv = ctx.atlas_uv(cell, uv);
                    let (mut a, mut nn, mut vs, mut dz) = ([0f32; 4], [0f32; 2], [0f32; 4], [0f32; 2]);
                    atlas.alb.sample(auv[0], auv[1], lod, &mut a);
                    atlas.nrm.sample(auv[0], auv[1], lod, &mut nn);
                    atlas.vis.sample(auv[0], auv[1], lod, &mut vs);
                    if o.show == 3 {
                        atlas.dep.sample(auv[0], auv[1], lod, &mut dz);
                    }
                    sum = add(sum, shade(a, nn, vs, o.show, dz[0]));
                    hits += 1;
                }
                let cov = hits as f32 / o.spp as f32;
                alpha[px] = cov;
                for c in 0..3 {
                    let lin = sum[c] / o.spp as f32 + SKY[c] * (1.0 - cov) * if o.show == 0 { 1.3 } else { 0.0 };
                    rgb[px * 3 + c] = if o.show == 0 { tonemap(lin) } else { (lin.max(0.0).sqrt() * 255.0 + 0.5).min(255.0) as u8 };
                }
            }
            (rgb, alpha)
        })
        .collect();
    let mut pic = Picture { w, h, rgb: Vec::with_capacity(w * h * 3), alpha: Vec::with_capacity(w * h) };
    for (r, a) in rows {
        pic.rgb.extend(r);
        pic.alpha.extend(a);
    }
    pic
}

/// How far two pictures of the same size are apart.
#[derive(Clone, Copy, Debug, Default)]
pub struct PicErr {
    /// over the pixels the plant is in (in either picture), sRGB 8-bit
    pub psnr: f64,
    /// mean absolute difference, 8-bit steps
    pub mean: f64,
    /// share of pixels with a channel more than 8 steps (3%) off
    pub over8: f64,
    /// RMS difference of the silhouette (share of rays that hit), 0..1
    pub alpha: f64,
    pub ssim: f64,
}

pub fn compare(a: &Picture, b: &Picture) -> PicErr {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let (mut se, mut ae, mut over, mut al, mut n) = (0f64, 0f64, 0f64, 0f64, 0f64);
    for i in 0..a.w * a.h {
        al += ((a.alpha[i] - b.alpha[i]) as f64).powi(2);
        // only the pixels the plant is in, in either picture (the sky around it is the same)
        if a.alpha[i] == 0.0 && b.alpha[i] == 0.0 {
            continue;
        }
        n += 1.0;
        let mut worst = 0i32;
        for c in 0..3 {
            let d = a.rgb[i * 3 + c] as i32 - b.rgb[i * 3 + c] as i32;
            se += (d * d) as f64;
            ae += d.abs() as f64;
            worst = worst.max(d.abs());
        }
        if worst > 8 {
            over += 1.0;
        }
    }
    let n = n.max(1.0);
    let mse = se / (3.0 * n);
    PicErr { psnr: if mse < 1e-9 { 99.0 } else { 10.0 * (255.0 * 255.0 / mse).log10() }, mean: ae / (3.0 * n), over8: over / n, alpha: (al / (a.w * a.h) as f64).sqrt(), ssim: ssim(a, b) }
}

/// Mean SSIM of the luma over 8 x 8 windows (step 4).
fn ssim(a: &Picture, b: &Picture) -> f64 {
    let luma = |p: &Picture| -> Vec<f64> { p.rgb.chunks_exact(3).map(|c| 0.299 * c[0] as f64 + 0.587 * c[1] as f64 + 0.114 * c[2] as f64).collect() };
    let (la, lb) = (luma(a), luma(b));
    if a.w < 8 || a.h < 8 {
        return f64::NAN;
    }
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    let (mut sum, mut cnt) = (0f64, 0f64);
    for y in (0..=a.h - 8).step_by(4) {
        for x in (0..=a.w - 8).step_by(4) {
            let (mut ma, mut mb, mut saa, mut sbb, mut sab) = (0f64, 0f64, 0f64, 0f64, 0f64);
            for j in 0..8 {
                for i in 0..8 {
                    let (p, q) = (la[(y + j) * a.w + x + i], lb[(y + j) * a.w + x + i]);
                    ma += p;
                    mb += q;
                    saa += p * p;
                    sbb += q * q;
                    sab += p * q;
                }
            }
            let (ma, mb) = (ma / 64.0, mb / 64.0);
            let (va, vb, cov) = (saa / 64.0 - ma * ma, sbb / 64.0 - mb * mb, sab / 64.0 - ma * mb);
            sum += (2.0 * ma * mb + c1) * (2.0 * cov + c2) / ((ma * ma + mb * mb + c1) * (va + vb + c2));
            cnt += 1.0;
        }
    }
    sum / cnt
}

pub fn save_png(path: &std::path::Path, w: usize, h: usize, rgb: &[u8]) -> anyhow::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut e = png::Encoder::new(f, w as u32, h as u32);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::Best);
    e.write_header()?.write_image_data(rgb)?;
    Ok(())
}

/// Pictures side by side (the same height), with a gap, and an optional difference panel.
pub fn side_by_side(pics: &[&Picture], scale: usize) -> (usize, usize, Vec<u8>) {
    let h = pics.iter().map(|p| p.h).max().unwrap() * scale;
    let gap = 4;
    let w: usize = pics.iter().map(|p| p.w * scale).sum::<usize>() + gap * (pics.len() - 1);
    let mut out = vec![255u8; w * h * 3];
    let mut x0 = 0;
    for p in pics {
        for y in 0..p.h * scale {
            for x in 0..p.w * scale {
                let s = ((y / scale) * p.w + x / scale) * 3;
                let d = (y * w + x0 + x) * 3;
                out[d..d + 3].copy_from_slice(&p.rgb[s..s + 3]);
            }
        }
        x0 += p.w * scale + gap;
    }
    (w, h, out)
}

/// |a - b| x `gain`, as a picture.
pub fn difference(a: &Picture, b: &Picture, gain: f32) -> Picture {
    let rgb = a.rgb.iter().zip(&b.rgb).map(|(x, y)| ((*x as f32 - *y as f32).abs() * gain).min(255.0) as u8).collect();
    Picture { w: a.w, h: a.h, rgb, alpha: a.alpha.clone() }
}
