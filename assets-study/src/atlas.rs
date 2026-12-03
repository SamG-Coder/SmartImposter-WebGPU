//! A variant's atlases as planes of 16-bit texels (what a GPU's filter sees after decoding the
//! blocks), with the sampler the shader uses, and the error of one atlas against another.

use crate::bc;
use crate::cache::Cache;
use rayon::prelude::*;

#[derive(Clone)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub ch: usize,
    pub d: Vec<u16>,
}

impl Img {
    pub fn new(w: usize, h: usize, ch: usize) -> Img {
        Img { w, h, ch, d: vec![0; w * h * ch] }
    }
    #[inline]
    pub fn at(&self, x: usize, y: usize) -> &[u16] {
        let i = (y * self.w + x) * self.ch;
        &self.d[i..i + self.ch]
    }
    /// Bilinear, clamped at the edge; u, v in 0..1 over the image. Adds `wt` x the sample to `out`.
    #[inline]
    pub fn sample(&self, u: f32, v: f32, wt: f32, out: &mut [f32]) {
        let x = u * self.w as f32 - 0.5;
        let y = v * self.h as f32 - 0.5;
        let (xf, yf) = (x.floor(), y.floor());
        let (fx, fy) = (x - xf, y - yf);
        let cl = |a: f32, n: usize| (a as isize).clamp(0, n as isize - 1) as usize;
        let (x0, x1, y0, y1) = (cl(xf, self.w), cl(xf + 1.0, self.w), cl(yf, self.h), cl(yf + 1.0, self.h));
        let (a, b, c, d) = (self.at(x0, y0), self.at(x1, y0), self.at(x0, y1), self.at(x1, y1));
        let (w00, w10, w01, w11) = ((1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy);
        let k = wt / 65535.0;
        for i in 0..self.ch {
            out[i] += k * (a[i] as f32 * w00 + b[i] as f32 * w10 + c[i] as f32 * w01 + d[i] as f32 * w11);
        }
    }
    /// One channel as 8 bits.
    pub fn plane8(&self, c: usize) -> Vec<u8> {
        self.d.iter().skip(c).step_by(self.ch).map(|v| ((*v as u32 * 255 + 32767) / 65535) as u8).collect()
    }
    pub fn set_plane8(&mut self, c: usize, p: &[u8]) {
        for (i, v) in p.iter().enumerate() {
            self.d[i * self.ch + c] = *v as u16 * 257;
        }
    }
}

/// One image's mip chain. `shift`: its level 0 is the atlas's level `shift` (the visibility
/// atlas is half resolution: 1), so the shader's level L reads this chain's level L - shift.
#[derive(Clone)]
pub struct Tex {
    pub shift: u32,
    pub levels: Vec<Img>,
}

impl Tex {
    /// textureLod: trilinear if `lod` is fractional.
    #[inline]
    pub fn sample(&self, u: f32, v: f32, lod: f32, out: &mut [f32]) {
        let l = (lod - self.shift as f32).clamp(0.0, (self.levels.len() - 1) as f32);
        let l0 = l.floor();
        let f = l - l0;
        out.iter_mut().for_each(|o| *o = 0.0);
        self.levels[l0 as usize].sample(u, v, 1.0 - f, out);
        if f > 0.0 {
            self.levels[l0 as usize + 1].sample(u, v, f, out);
        }
    }
}

/// Channels: alb = sqrt(albedo) r g b, AO. nrm = octahedral normal x, y. dep = depth along the
/// frame (0..1 for -R..R), coverage. vis = a (mean visibility), normal spread, b.y, b.z (unused
/// by the shaders).
#[derive(Clone)]
pub struct Atlas {
    pub grid: u32,
    /// texels per frame at the atlas's level 0
    pub res: [u32; 2],
    pub mips: u32,
    pub alb: Tex,
    pub nrm: Tex,
    pub dep: Tex,
    pub vis: Tex,
}

fn decode_region(cache: &Cache, img: usize, level: u32) -> Img {
    let r = cache.region(img, level).unwrap();
    let data = cache.bytes_of(r);
    let (w, h) = (r.size[0] as usize, r.size[1] as usize);
    let ch = if img == 0 || img == 3 { 4 } else { 2 };
    let mut out = Img::new(w, h, ch);
    let bw = w / 4;
    out.d.par_chunks_mut(w * 4 * ch).enumerate().for_each(|(by, rows)| {
        for bx in 0..bw {
            let b = &data[(by * bw + bx) * 16..][..16];
            match img {
                0 | 3 => {
                    // BC3: alpha block, colour block
                    let a = bc::bc4_decode(&b[0..8]);
                    let c = bc::bc1_decode(&b[8..16]);
                    for i in 0..16 {
                        let o = ((i / 4) * w + bx * 4 + i % 4) * 4;
                        if img == 0 {
                            rows[o..o + 3].copy_from_slice(&c[i]);
                            rows[o + 3] = a[i];
                        } else {
                            rows[o] = a[i];
                            rows[o + 1..o + 4].copy_from_slice(&c[i]);
                        }
                    }
                }
                _ => {
                    let x = bc::bc4_decode(&b[0..8]);
                    let y = bc::bc4_decode(&b[8..16]);
                    for i in 0..16 {
                        let o = ((i / 4) * w + bx * 4 + i % 4) * 2;
                        rows[o] = x[i];
                        rows[o + 1] = y[i];
                    }
                }
            }
        }
    });
    out
}

impl Atlas {
    /// The cache's atlases from level `top` down (`top` = 0: all of it).
    pub fn decode(cache: &Cache, top: u32) -> Atlas {
        let tex = |img: usize, first: u32, n: u32, shift: u32| Tex { shift, levels: (first..first + n).map(|l| decode_region(cache, img, l)).collect() };
        let n = cache.mips - top;
        Atlas {
            grid: cache.grid,
            res: [cache.res[0] >> top, cache.res[1] >> top],
            mips: n,
            alb: tex(0, top, n, 0),
            nrm: tex(1, top, n, 0),
            dep: tex(2, top, n, 0),
            // the visibility chain has mips - 1 levels; with only one atlas level left it keeps
            // its last level, now at the atlas's own resolution
            vis: if top + 1 < cache.mips { tex(3, top, n - 1, 1) } else { tex(3, top - 1, 1, 0) },
        }
    }

    /// The same atlas without its `k` finest levels (what a pack that does not ship them loads).
    pub fn drop_top(&self, k: u32) -> Atlas {
        let k = k.min(self.mips - 1);
        let cut = |t: &Tex| {
            let have = t.levels.len() as u32;
            // a chain that is already coarser (shift) loses fewer of its own levels
            let own = k.saturating_sub(t.shift).min(have - 1);
            Tex { shift: t.shift.saturating_sub(k), levels: t.levels[own as usize..].to_vec() }
        };
        Atlas { grid: self.grid, res: [self.res[0] >> k, self.res[1] >> k], mips: self.mips - k, alb: cut(&self.alb), nrm: cut(&self.nrm), dep: cut(&self.dep), vis: cut(&self.vis) }
    }

    /// One image at `extra` levels coarser than now (its own finest levels dropped).
    pub fn coarser(t: &Tex, extra: u32) -> Tex {
        let e = extra.min(t.levels.len() as u32 - 1);
        Tex { shift: t.shift + e, levels: t.levels[e as usize..].to_vec() }
    }
}

/// shared.glsl octDecode.
pub fn oct_decode(e: [f32; 2]) -> [f32; 3] {
    let mut v = [e[0], 1.0 - e[0].abs() - e[1].abs(), e[1]];
    if v[1] < 0.0 {
        let s = |x: f32| if x >= 0.0 { 1.0 } else { -1.0 };
        let p = [(1.0 - v[2].abs()) * s(v[0]), (1.0 - v[0].abs()) * s(v[2])];
        v[0] = p[0];
        v[2] = p[1];
    }
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}

pub fn oct_encode(n: [f32; 3]) -> [f32; 2] {
    let l = n[0].abs() + n[1].abs() + n[2].abs();
    let n = [n[0] / l, n[1] / l, n[2] / l];
    let mut p = [n[0], n[2]];
    if n[1] < 0.0 {
        let s = |x: f32| if x >= 0.0 { 1.0 } else { -1.0 };
        p = [(1.0 - n[2].abs()) * s(n[0]), (1.0 - n[0].abs()) * s(n[2])];
    }
    p
}

/// The error of `test` against `reference`, both read through the sampler at the reference's
/// level-0 texel centres (so an atlas of another resolution is judged as the shader would see it
/// up close). In 8-bit steps (1/255) over the texels the plant covers; coverage over all texels.
#[derive(Clone, Copy, Default, Debug)]
pub struct AtlasErr {
    pub albedo: f64,
    pub ao: f64,
    /// mean angle between the normals, degrees
    pub normal_deg: f64,
    pub depth: f64,
    pub coverage: f64,
    /// a, spread, b.y
    pub vis: f64,
}

pub fn atlas_error(reference: &Atlas, test: &Atlas) -> AtlasErr {
    let r0 = &reference.dep.levels[0];
    let (w, h) = (r0.w, r0.h);
    // rows in parallel: sums of squares per channel group
    let sums: [f64; 8] = (0..h)
        .into_par_iter()
        .map(|y| {
            let mut s = [0f64; 8];
            let (mut ta, mut tn, mut td) = ([0f32; 4], [0f32; 2], [0f32; 2]);
            for x in 0..w {
                let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
                let rd = reference.dep.levels[0].at(x, y);
                test.dep.sample(u, v, 0.0, &mut td);
                s[4] += ((rd[1] as f64 / 257.0) - td[1] as f64 * 255.0).powi(2);
                if rd[1] == 0 {
                    continue;
                }
                s[7] += 1.0;
                s[3] += ((rd[0] as f64 / 257.0) - td[0] as f64 * 255.0).powi(2);
                let ra = reference.alb.levels[0].at(x, y);
                test.alb.sample(u, v, 0.0, &mut ta);
                for c in 0..3 {
                    s[0] += ((ra[c] as f64 / 257.0) - ta[c] as f64 * 255.0).powi(2) / 3.0;
                }
                s[1] += ((ra[3] as f64 / 257.0) - ta[3] as f64 * 255.0).powi(2);
                let rn = reference.nrm.levels[0].at(x, y);
                test.nrm.sample(u, v, 0.0, &mut tn);
                let a = oct_decode([rn[0] as f32 / 65535.0 * 2.0 - 1.0, rn[1] as f32 / 65535.0 * 2.0 - 1.0]);
                let b = oct_decode([tn[0] * 2.0 - 1.0, tn[1] * 2.0 - 1.0]);
                let dot = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0);
                s[2] += dot.acos().to_degrees() as f64;
            }
            s
        })
        .reduce(|| [0f64; 8], |a, b| std::array::from_fn(|i| a[i] + b[i]));
    // visibility at its own resolution, over what its own depth level covers
    let rv = &reference.vis.levels[0];
    let cov_level = &reference.dep.levels[(reference.vis.shift as usize).min(reference.dep.levels.len() - 1)];
    let vs: [f64; 2] = (0..rv.h)
        .into_par_iter()
        .map(|y| {
            let mut s = [0f64; 2];
            let mut tv = [0f32; 4];
            for x in 0..rv.w {
                if cov_level.w == rv.w && cov_level.at(x, y)[1] == 0 {
                    continue;
                }
                let (u, v) = ((x as f32 + 0.5) / rv.w as f32, (y as f32 + 0.5) / rv.h as f32);
                test.vis.sample(u, v, reference.vis.shift as f32, &mut tv);
                let r = rv.at(x, y);
                for c in 0..3 {
                    s[0] += ((r[c] as f64 / 257.0) - tv[c] as f64 * 255.0).powi(2) / 3.0;
                }
                s[1] += 1.0;
            }
            s
        })
        .reduce(|| [0f64; 2], |a, b| [a[0] + b[0], a[1] + b[1]]);
    let n = sums[7].max(1.0);
    AtlasErr {
        albedo: (sums[0] / n).sqrt(),
        ao: (sums[1] / n).sqrt(),
        normal_deg: sums[2] / n,
        depth: (sums[3] / n).sqrt(),
        coverage: (sums[4] / (w * h) as f64).sqrt(),
        vis: (vs[0] / vs[1].max(1.0)).sqrt(),
    }
}
