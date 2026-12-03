//! Judging a changed atlas against the cache's: the error per channel and the difference between
//! pictures of the plant drawn from each, at the distances where each mip level is in use.

use crate::atlas::{atlas_error, Atlas, AtlasErr};
use crate::cache::Meta;
use crate::render::{compare, frame_dir, render, Camera, Info, Opts, PicErr, Picture};
use crate::PIXEL_1080;

/// The shader's level (after its -0.75 bias) the test pictures are taken at. -1: about where the
/// mesh takes over from the impostor at 1080p (one pixel is 0.84 texels). 0.4 and 0.6: either
/// side of 0.5, where the march goes from level 0 to level 1 (the shading blends levels).
pub const LODS: [f32; 7] = [-1.0, 0.0, 0.4, 0.6, 1.0, 2.0, 3.0];

/// The distance at which the shader, on a 1080-row 60-degree picture, picks level `lod`.
pub fn dist_for(m: &Meta, lod: f32) -> f32 {
    m.texel() * (lod + 0.75).exp2() / PIXEL_1080 + m.radius * 0.5
}

/// Two directions between baked frames: near the horizon and about 30 degrees up.
pub fn view_dirs(grid: u32) -> [[f32; 3]; 2] {
    [frame_dir([0.4, 4.45], grid as f32), frame_dir([2.55, 6.6], grid as f32)]
}

pub struct Judge<'a> {
    pub reference: &'a Atlas,
    pub info: Info,
    pub meta: Meta,
    pub res0: [u32; 2],
    pub spp: u32,
    ref_pics: Vec<Picture>,
    /// the reference against itself with other random numbers: what TAA noise alone gives
    pub floor: Vec<PicErr>,
}

#[derive(Clone)]
pub struct Verdict {
    pub atlas: AtlasErr,
    /// per LODS entry, the mean over the views
    pub pics: Vec<PicErr>,
}

fn mean(v: &[PicErr]) -> PicErr {
    let n = v.len() as f64;
    PicErr {
        psnr: v.iter().map(|e| e.psnr).sum::<f64>() / n,
        mean: v.iter().map(|e| e.mean).sum::<f64>() / n,
        over8: v.iter().map(|e| e.over8).sum::<f64>() / n,
        alpha: v.iter().map(|e| e.alpha).sum::<f64>() / n,
        ssim: v.iter().map(|e| e.ssim).sum::<f64>() / n,
    }
}

impl<'a> Judge<'a> {
    pub fn new(reference: &'a Atlas, meta: Meta, res0: [u32; 2], spp: u32) -> Judge<'a> {
        let info = Info::new(&meta, res0);
        let mut j = Judge { reference, info, meta, res0, spp, ref_pics: Vec::new(), floor: Vec::new() };
        j.ref_pics = j.pictures(reference, 1, 1);
        let other = j.pictures(reference, 2, 1);
        j.floor = j.fold(&other);
        j
    }

    pub fn pictures(&self, a: &Atlas, seed: u32, stride: u32) -> Vec<Picture> {
        let mut out = Vec::new();
        for lod in LODS {
            for dir in view_dirs(a.grid) {
                let cam = Camera::Perspective { dir, dist: dist_for(&self.meta, lod), pixel: PIXEL_1080 };
                out.push(render(a, &self.info, self.res0, cam, Opts { spp: self.spp, seed, stride, ..Opts::default() }));
            }
        }
        out
    }

    fn fold(&self, pics: &[Picture]) -> Vec<PicErr> {
        let per = pics.len() / LODS.len();
        (0..LODS.len()).map(|l| mean(&(0..per).map(|k| compare(&self.ref_pics[l * per + k], &pics[l * per + k])).collect::<Vec<_>>())).collect()
    }

    pub fn judge(&self, test: &Atlas) -> Verdict {
        Verdict { atlas: atlas_error(self.reference, test), pics: self.fold(&self.pictures(test, 1, 1)) }
    }

    /// Pictures only, with the frames thinned to every `stride`-th.
    pub fn judge_stride(&self, test: &Atlas, stride: u32) -> Vec<PicErr> {
        self.fold(&self.pictures(test, 1, stride))
    }
}

pub fn header() -> String {
    let mut s = String::from("| option | disk MB | GPU MB | albedo | AO | normal ° | depth | coverage | vis |");
    let mut sep = String::from("|---|---|---|---|---|---|---|---|---|");
    for l in LODS {
        s += &format!(" L{l} dB |");
        sep += "---|";
    }
    s + "\n" + &sep
}

pub fn row(name: &str, disk: f64, gpu: f64, v: &Verdict) -> String {
    let a = &v.atlas;
    let mut s = format!("| {name} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} |", disk / 1e6, gpu / 1e6, a.albedo, a.ao, a.normal_deg, a.depth, a.coverage, a.vis);
    for p in &v.pics {
        s += &format!(" {:.1} |", p.psnr);
    }
    s
}

pub fn floor_row(j: &Judge) -> String {
    let mut s = String::from("| (noise floor: the cache's own atlas, other random numbers) | | | | | | | | |");
    for p in &j.floor {
        s += &format!(" {:.1} |", p.psnr);
    }
    s
}

/// A short name for file names.
pub fn short(name: &str) -> String {
    let s = name.trim_start_matches("Tree_").trim_start_matches("Shrub_");
    s.split('_').take(2).collect::<Vec<_>>().join("_").to_lowercase()
}

/// The variants whose comparison pictures go into the report.
pub fn pictured(name: &str) -> bool {
    ["Tree_English_Oak_Forest_01_A", "Tree_Norway_Spruce_01_A", "Tree_Silver_Birch_01_A"].contains(&name)
}

impl Judge<'_> {
    /// images/<tag>_<plant>.png: the cache's atlas, `test`, and their difference x 4, at L-1 and
    /// at L0 (the horizon view), left to right.
    pub fn save_strip(&self, env: &crate::Env, tag: &str, name: &str, test: &Atlas, stride: u32) -> anyhow::Result<()> {
        if !pictured(name) {
            return Ok(());
        }
        let mut panels = Vec::new();
        for l in 0..2 {
            let cam = Camera::Perspective { dir: view_dirs(test.grid)[0], dist: dist_for(&self.meta, LODS[l]), pixel: PIXEL_1080 };
            let p = render(test, &self.info, self.res0, cam, Opts { spp: self.spp, seed: 1, stride, ..Opts::default() });
            let r = &self.ref_pics[l * 2];
            let d = crate::render::difference(r, &p, 4.0);
            panels.push(crate::render::Picture { w: r.w, h: r.h, rgb: r.rgb.clone(), alpha: Vec::new() });
            panels.push(p);
            panels.push(d);
        }
        let refs: Vec<&Picture> = panels.iter().collect();
        let (w, h, rgb) = crate::render::side_by_side(&refs, 1);
        crate::render::save_png(&env.images.join(format!("{tag}_{}.png", short(name))), w, h, &rgb)
    }
}
