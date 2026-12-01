//! Technique "march": the desktop's parallax octahedral march, run in a fragment shader on a
//! rasterised proxy of each plant's box (tm_march.wgsl has the port and what it reproduces).
//!
//! This file is the rest: the plants sorted into a quadtree of ground cells so that a frame draws
//! only what is in view, nearest first, and can hand plants under a given size on screen to a
//! cheaper representation; the proxies; the per-frame bounds that let the march skip samples
//! that cannot hit; the groups of draws that reject what is already hidden; the counters; and
//! the mean over the frames a still camera draws, which is what a desktop reference picture is.
//!
//! An experiment is chosen in the page's address, `&mo=key:value,key:value` (`Config::parse`):
//! `run_bench.py --technique "march&mo=proxy:box,skip:1"`. web/RESULTS-march.md has the table.

use super::{Entry, Technique, World};
use crate::gpu::{Ctx, FrameInfo, DEPTH_FORMAT, HDR_FORMAT};
use crate::pack::{parse_atlas, variant_of};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::cell::RefCell;
use std::rc::Rc;

pub const ENTRY: Entry = Entry {
    name: "march",
    about: "boxes rasterised, the desktop's parallax octahedral march in the fragment shader, depth written",
    atlas_skip_levels: 0,
    keep_atlas_files: true,
    create: |ctx, world| Box::new(March::new(ctx, world)),
};

// ------------------------------------------------------------------------------------ switches

#[derive(Clone, Debug)]
struct Config {
    /// 0: a rectangle facing the camera (4 vertices); 1: the box (36 vertices); 2: the box for
    /// the ground cells within `BOX_NEAR` of the camera and the rectangle beyond
    proxy: u32,
    /// draw only this variant (-1: all)
    only: i32,
    /// crown size in pixels under which a plant is not marched (0: every plant is marched)
    px: f32,
    /// the hand-over band, as a fraction of `px` either side of it (0: a hard switch)
    band: f32,
    /// what draws the plants that are not marched: 0 nothing, 1 a flat picture of one frame,
    /// 2 the same with one step of parallax
    far: u32,
    /// the mean of the frames since the camera stopped (as the desktop's still camera)
    acc: bool,
    /// a sub-pixel offset per frame
    jitter: bool,
    /// frame and coverage by chance as on the desktop (false: heaviest frame, coverage over a half)
    stochastic: bool,
    /// do not read march samples outside the frame's own bounds
    skip: bool,
    /// groups of draws, nearest first, each rejecting what the earlier ones already hide (0: off)
    slabs: u32,
    /// count fragments, marches and reads (not for timing)
    count: bool,
    /// atlas level bias (the desktop's is -0.75)
    bias: f32,
    /// 1 nearest first, 0 the quadtree's order, -1 farthest first
    order: i32,
    /// diagnostics: clear the harness's sky and ground to black before the plants
    black: bool,
}

impl Config {
    fn parse(text: &str) -> Self {
        let mut c = Config { proxy: 2, only: -1, px: 0.0, band: 0.0, far: 0, acc: true, jitter: true, stochastic: true, skip: false, slabs: 0, count: false, bias: -0.75, order: 1, black: false };
        for item in text.split(',').filter(|s| !s.is_empty()) {
            let (k, v) = item.split_once(':').unwrap_or((item, "1"));
            let f = v.parse::<f32>().unwrap_or(0.0);
            match k {
                "proxy" => c.proxy = match v { "box" => 1, "quad" => 0, _ => 2 },
                "only" => c.only = f as i32,
                "px" => c.px = f,
                "band" => c.band = f,
                "far" => c.far = f as u32,
                "acc" => c.acc = f != 0.0,
                "jit" => c.jitter = f != 0.0,
                "sto" => c.stochastic = f != 0.0,
                "skip" => c.skip = f != 0.0,
                "slabs" => c.slabs = f as u32,
                "count" => c.count = f != 0.0,
                "bias" => c.bias = f,
                "order" => c.order = f as i32,
                "black" => c.black = f != 0.0,
                _ => web_sys::console::warn_1(&format!("march: unknown option {k}").into()),
            }
        }
        c
    }

    /// The experiment's options from the page's address (`&mo=...`).
    fn from_page() -> Self {
        let text = js_sys::eval("new URLSearchParams(location.search).get('mo') || ''").ok().and_then(|v| v.as_string()).unwrap_or_default();
        Self::parse(&text)
    }
}

/// tm_march.wgsl with this experiment's constants in front and the blocks between `//#if NAME`
/// and `//#endif` (with an optional `//#else`) kept or dropped.
fn shader_source(src: &str, cfg: &Config) -> String {
    let on = |name: &str| match name {
        "SKIP" => cfg.skip,
        "SLABS" => cfg.slabs > 0,
        "COUNT" => cfg.count,
        _ => false,
    };
    let mut out = format!("const PROXY: u32 = {}u;\nconst STOCHASTIC: bool = {};\nconst LOD_BIAS: f32 = {:?};\nconst FAR: u32 = {}u;\n", cfg.proxy, cfg.stochastic, cfg.bias, cfg.far);
    let mut keep = vec![true];
    for line in src.lines() {
        let t = line.trim();
        if let Some(name) = t.strip_prefix("//#if ") {
            keep.push(*keep.last().unwrap() && on(name.trim()));
        } else if t == "//#else" {
            let k = keep.pop().unwrap();
            keep.push(*keep.last().unwrap() && !k);
        } else if t == "//#endif" {
            keep.pop();
        } else if *keep.last().unwrap() {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

// ------------------------------------------------------------------------------------- plants

/// One plant on the GPU, 24 bytes (the baseline's record).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    pos: [f32; 3],
    /// yaw in the low 16 bits (a full turn = 65536), scale in the high 16 (4.0 = 65535)
    yaw_scale: u32,
    data: u32,
    /// the up axis of a plant lying on a slope: x and z, snorm16 (0, 0 = upright)
    tilt: [i16; 2],
}

fn pack_yaw_scale(yaw: f32, scale: f32) -> u32 {
    let turn = (yaw / std::f32::consts::TAU).rem_euclid(1.0);
    let y = ((turn * 65536.0).round() as u32) & 0xFFFF;
    let s = ((scale / 4.0).clamp(0.0, 1.0) * 65535.0).round() as u32;
    y | s << 16
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct VariantInfo {
    center_radius: [f32; 4],
    frame: [f32; 4],
    atlas: [f32; 4],
    res: [f32; 4],
    trans: [f32; 4],
    bmin: [f32; 4],
    bmax: [f32; 4],
}

const MAX_VARIANTS: usize = 16;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MarchParams {
    jitter: [f32; 4],
    counts: [u32; 4],
}

/// A square of ground and the plants on it: a node of the quadtree. Its plants are one run of
/// the instance buffer (the buffer is in Morton order of the finest cells).
#[derive(Clone, Copy)]
struct Node {
    first: u32,
    count: u32,
    lo: Vec3,
    hi: Vec3,
    /// the narrowest and the widest crown among its plants (m)
    wmin: f32,
    wmax: f32,
}

const EMPTY: Node = Node { first: 0, count: 0, lo: Vec3::splat(f32::MAX), hi: Vec3::splat(f32::MIN), wmin: f32::MAX, wmax: 0.0 };

/// Side of the finest cell (m).
const CELL: f32 = 128.0;
/// Proxy 2: cells nearer than this are drawn as boxes (m).
const BOX_NEAR: f32 = 192.0;

fn morton(x: u32, z: u32) -> u32 {
    let spread = |v: u32| {
        let mut v = v & 0xFFFF;
        v = (v | v << 8) & 0x00FF00FF;
        v = (v | v << 4) & 0x0F0F0F0F;
        v = (v | v << 2) & 0x33333333;
        (v | v << 1) & 0x55555555
    };
    spread(x) | spread(z) << 1
}

struct Forest {
    /// levels[0] the finest cells, each next level four times fewer; a node's children are the
    /// four at `code * 4 ..` one level down
    levels: Vec<Vec<Node>>,
    count: u32,
}

#[derive(Clone, Copy)]
struct Draw {
    first: u32,
    count: u32,
    near: f32,
}

impl Forest {
    /// Sort the scene's plants into cells; returns the instance records in that order.
    fn build(world: &World, cfg: &Config) -> (Forest, Vec<Instance>) {
        let (upright, tilted) = (world.scene.upright(), world.scene.tilted());
        let half = world.scene.forest_radius + 64.0;
        let grid = ((2.0 * half / CELL).ceil() as u32).next_power_of_two().max(2);
        let origin = -(grid as f32) * CELL * 0.5;
        let cell_of = |p: &[f32; 3]| {
            let c = |v: f32| (((v - origin) / CELL) as i32).clamp(0, grid as i32 - 1) as u32;
            morton(c(p[0]), c(p[2]))
        };
        let wanted = |data: u32| cfg.only < 0 || variant_of(data) == cfg.only as usize;
        let cells = (grid * grid) as usize;
        let mut start = vec![0u32; cells + 1];
        for p in upright.iter().filter(|p| wanted(p.data)) {
            start[cell_of(&p.pos) as usize + 1] += 1;
        }
        for p in tilted.iter().filter(|p| wanted(p.data)) {
            start[cell_of(&p.pos) as usize + 1] += 1;
        }
        for k in 0..cells {
            start[k + 1] += start[k];
        }
        let total = start[cells] as usize;
        let mut leaves: Vec<Node> = (0..cells).map(|k| Node { first: start[k], ..EMPTY }).collect();
        let mut inst = vec![Instance::zeroed(); total];
        let q = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        let mut put = |pos: [f32; 3], scale: f32, yaw: f32, data: u32, tilt: [i16; 2]| {
            let v = &world.variants[variant_of(data)];
            let node = &mut leaves[cell_of(&pos) as usize];
            inst[(node.first + node.count) as usize] = Instance { pos, yaw_scale: pack_yaw_scale(yaw, scale), data, tilt };
            node.count += 1;
            // (the plant's sphere: whatever its yaw and tilt, it is inside)
            let p = Vec3::from(pos);
            let r = (v.radius + v.center.length()) * scale;
            node.lo = node.lo.min(p - r);
            node.hi = node.hi.max(p + r);
            let w = crown_width(v) * scale;
            node.wmin = node.wmin.min(w);
            node.wmax = node.wmax.max(w);
        };
        for p in upright.iter().filter(|p| wanted(p.data)) {
            put(p.pos, p.scale, p.yaw, p.data, [0, 0]);
        }
        for p in tilted.iter().filter(|p| wanted(p.data)) {
            put(p.pos, p.scale, p.yaw, p.data, [q(p.up_x), q(p.up_z)]);
        }
        let mut levels = vec![leaves];
        while levels.last().unwrap().len() > 1 {
            let below = levels.last().unwrap();
            let up: Vec<Node> = below
                .chunks_exact(4)
                .map(|c| {
                    let mut n = Node { first: c[0].first, ..EMPTY };
                    for k in c.iter().filter(|k| k.count > 0) {
                        n.count += k.count;
                        n.lo = n.lo.min(k.lo);
                        n.hi = n.hi.max(k.hi);
                        n.wmin = n.wmin.min(k.wmin);
                        n.wmax = n.wmax.max(k.wmax);
                    }
                    n
                })
                .collect();
            levels.push(up);
        }
        (Forest { levels, count: total as u32 }, inst)
    }

    /// The runs of plants to draw this frame: those the march may draw and those the far
    /// representation may (a run in the hand-over band is in both; the shaders tell the plants
    /// apart one by one).
    fn select(&self, frame: &FrameInfo, cfg: &Config, march: &mut Vec<Draw>, far: &mut Vec<Draw>) {
        march.clear();
        far.clear();
        let top = self.levels.len() - 1;
        self.visit(top, 0, frame, cfg, march, far);
        match cfg.order {
            1 => march.sort_by(|a, b| a.near.total_cmp(&b.near)),
            -1 => march.sort_by(|a, b| b.near.total_cmp(&a.near)),
            _ => {}
        }
    }

    fn visit(&self, level: usize, code: usize, frame: &FrameInfo, cfg: &Config, march: &mut Vec<Draw>, far: &mut Vec<Draw>) {
        let n = &self.levels[level][code];
        if n.count == 0 || !frame.box_visible(n.lo, n.hi) {
            return;
        }
        let cam = frame.cam.pos;
        let near = (n.lo - cam).max(cam - n.hi).max(Vec3::ZERO).length();
        let far_d = (cam - n.lo).abs().max((cam - n.hi).abs()).length();
        // a plant w wide is marched while it is at least `px` pixels: out to w / (px x pixel angle)
        let (to_march, to_far) = if cfg.px > 0.0 {
            let reach = |w: f32, px: f32| w / (px.max(1e-3) * frame.pixel_angle);
            (near <= reach(n.wmax, cfg.px * (1.0 - cfg.band)), far_d >= reach(n.wmin, cfg.px * (1.0 + cfg.band)))
        } else {
            (true, false)
        };
        // one draw for the node when all of it is one band and it is small for its distance (so
        // that the order of the draws is the order of distance); otherwise its four quarters
        let size = CELL * (1u32 << level) as f32;
        if level == 0 || (!(to_march && to_far) && size <= 0.5 * near) {
            let d = Draw { first: n.first, count: n.count, near };
            if to_march {
                march.push(d);
            }
            if to_far {
                far.push(d);
            }
            return;
        }
        for k in 0..4 {
            self.visit(level - 1, code * 4 + k, frame, cfg, march, far);
        }
    }
}

/// A plant's crown width: the wider of its box's two horizontal sides (m, at scale 1).
fn crown_width(v: &crate::pack::Variant) -> f32 {
    (v.bmax.x - v.bmin.x).max(v.bmax.z - v.bmin.z)
}

// ------------------------------------------------------------------------------- frame bounds

/// One BC4 block's sixteen values (0..255), row by row.
fn bc4_block(b: &[u8]) -> [u8; 16] {
    let (a0, a1) = (b[0] as u32, b[1] as u32);
    let mut pal = [a0, a1, 0, 0, 0, 0, 0, 0];
    if a0 > a1 {
        for k in 1..7 {
            pal[k as usize + 1] = ((7 - k) * a0 + k * a1 + 3) / 7;
        }
    } else {
        for k in 1..5 {
            pal[k as usize + 1] = ((5 - k) * a0 + k * a1 + 2) / 5;
        }
        pal[6] = 0;
        pal[7] = 255;
    }
    let bits = u64::from_le_bytes([b[2], b[3], b[4], b[5], b[6], b[7], 0, 0]);
    let mut out = [0u8; 16];
    for (k, o) in out.iter_mut().enumerate() {
        *o = pal[((bits >> (3 * k)) & 7) as usize] as u8;
    }
    out
}

/// Per variant, level and frame: the rectangle of the frame that has any coverage and the range
/// of its heights there, each with the margin that makes it safe for the march's filtered reads
/// (a read blends four texels, and at a frame's edge the next frame's edge texels). Six numbers
/// per frame: u min, v min, u max, v max (0..1 of the frame), height min, height max (-1..1).
/// Returns the table's rows (one per variant and level, 144 frames x 2 texels x 4 floats each)
/// and each variant's first row.
pub(crate) fn frame_bounds(world: &World) -> (Vec<f32>, Vec<u32>, u32) {
    let mut rows: Vec<f32> = Vec::new();
    let mut first = Vec::new();
    let mut row_count = 0u32;
    let width = 288usize;
    for (vi, v) in world.variants.iter().enumerate() {
        first.push(row_count);
        let file = world.atlas_files.get(vi).map(|f| f.as_slice()).unwrap_or(&[]);
        let atlas = parse_atlas(file).ok();
        for level in 0..v.mips {
            let mut row = vec![0f32; width * 4];
            // (no data: the whole frame, every height)
            for f in 0..144 {
                row[f * 8..f * 8 + 8].copy_from_slice(&[0.0, 0.0, 1.0, 1.0, -1.0, 1.0, 0.0, 0.0]);
            }
            let region = atlas.as_ref().and_then(|a| a.regions.iter().find(|r| r.image == 2 && r.level == level));
            if let Some(r) = region {
                let (w, h) = (r.size[0] as usize, r.size[1] as usize);
                let mut height = vec![0u8; w * h];
                let mut cover = vec![0u8; w * h];
                let blocks = &file[r.offset..r.offset + r.bytes];
                for by in 0..h / 4 {
                    for bx in 0..w / 4 {
                        let b = &blocks[(by * (w / 4) + bx) * 16..][..16];
                        let (hh, cc) = (bc4_block(&b[..8]), bc4_block(&b[8..]));
                        for k in 0..16 {
                            let at = (by * 4 + k / 4) * w + bx * 4 + k % 4;
                            height[at] = hh[k];
                            cover[at] = cc[k];
                        }
                    }
                }
                // a texel counts when a read could find coverage over 0.02 there: its own value,
                // a little under the test's to allow for the decoder's rounding
                let covered = |x: usize, y: usize| cover[y * w + x] >= 3;
                // (near: the texel or one of its eight neighbours counts)
                let mut near = vec![0u8; w * h];
                for y in 0..h {
                    for x in 0..w {
                        if covered(x, y) {
                            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                                    near[yy * w + xx] = 1;
                                }
                            }
                        }
                    }
                }
                let (rx, ry) = ((v.res[0] >> level) as usize, (v.res[1] >> level) as usize);
                for fj in 0..v.grid as usize {
                    for fi in 0..v.grid as usize {
                        // the frame and the ring of texels round it that its edge reads touch
                        let (x0, y0) = (fi * rx, fj * ry);
                        let (xa, xb) = (x0.saturating_sub(1), (x0 + rx + 1).min(w));
                        let (ya, yb) = (y0.saturating_sub(1), (y0 + ry + 1).min(h));
                        let (mut lo, mut hi) = ([i32::MAX; 2], [i32::MIN; 2]);
                        let (mut zlo, mut zhi) = (255u8, 0u8);
                        let mut any = false;
                        for y in ya..yb {
                            for x in xa..xb {
                                if covered(x, y) {
                                    let (tx, ty) = (x as i32 - x0 as i32, y as i32 - y0 as i32);
                                    lo = [lo[0].min(tx), lo[1].min(ty)];
                                    hi = [hi[0].max(tx), hi[1].max(ty)];
                                    any = true;
                                }
                                if near[y * w + x] != 0 {
                                    zlo = zlo.min(height[y * w + x]);
                                    zhi = zhi.max(height[y * w + x]);
                                }
                            }
                        }
                        let f = fj * v.grid as usize + fi;
                        let out = &mut row[f * 8..f * 8 + 8];
                        if !any {
                            // nothing in this frame: a box no ray is inside
                            out.copy_from_slice(&[2.0, 2.0, -1.0, -1.0, 2.0, -2.0, 0.0, 0.0]);
                            continue;
                        }
                        // a texel i is read by samples within a texel of its centre; a sample
                        // within a texel of the frame's edge is moved to the edge's reads
                        let span = |a: i32, b: i32, n: usize| {
                            let (mut s, mut e) = (a as f32 - 0.5, b as f32 + 1.5);
                            if s < 1.0 {
                                s = 0.0;
                            }
                            if e > n as f32 - 1.0 {
                                e = n as f32;
                            }
                            (s / n as f32, e / n as f32)
                        };
                        let (u0, u1) = span(lo[0], hi[0], rx);
                        let (v0, v1) = span(lo[1], hi[1], ry);
                        // (heights with two levels of margin for the decoder's rounding)
                        let z = |b: u8, m: f32| (b as f32 + m) / 255.0 * 2.0 - 1.0;
                        out.copy_from_slice(&[u0, v0, u1, v1, z(zlo, -2.0), z(zhi, 2.0), 0.0, 0.0]);
                    }
                }
            }
            rows.extend_from_slice(&row);
            row_count += 1;
        }
    }
    (rows, first, row_count)
}

// ------------------------------------------------------------------------------ the technique

pub struct March {
    cfg: Config,
    forest: Forest,
    pipeline: wgpu::RenderPipeline,
    far_pipeline: Option<wgpu::RenderPipeline>,
    /// proxy 2: the boxes of the near cells (`pipeline` is then the rectangles')
    box_pipeline: Option<wgpu::RenderPipeline>,
    bind: wgpu::BindGroup,
    instances: wgpu::Buffer,
    params: wgpu::Buffer,
    march_draws: Vec<Draw>,
    far_draws: Vec<Draw>,
    vertices: u32,
    /// the frame's depth before a group of draws, for the shader to test against
    depth_copy: wgpu::Texture,
    // accumulation
    acc: [wgpu::Texture; 2],
    acc_views: [wgpu::TextureView; 2],
    acc_layout: wgpu::BindGroupLayout,
    acc_pipeline: wgpu::RenderPipeline,
    copy_pipeline: wgpu::RenderPipeline,
    acc_params: wgpu::Buffer,
    acc_at: usize,
    // counters
    counters: wgpu::Buffer,
    counted: Rc<RefCell<[u32; 16]>>,
    count_pending: Option<wgpu::Buffer>,
    drawn: u32,
    far_drawn: u32,
    passes: u32,
    bounds_ms: f64,
}

impl March {
    fn new(ctx: &Ctx, world: &World) -> Self {
        let d = &ctx.device;
        let cfg = Config::from_page();
        web_sys::console::log_1(&format!("march: {cfg:?}").into());
        assert!(world.variants.len() <= MAX_VARIANTS, "the march's variant table holds {MAX_VARIANTS}");

        let (forest, inst) = Forest::build(world, &cfg);
        let instances = ctx.buffer_with("march instances", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&inst));
        drop(inst);

        // ---- per frame bounds
        let t0 = web_sys::window().and_then(|w| w.performance()).map_or(0.0, |p| p.now());
        let (rows, first_row, row_count) = if cfg.skip { frame_bounds(world) } else { (vec![0f32; 288 * 4], vec![0; world.variants.len()], 1) };
        let bounds_ms = web_sys::window().and_then(|w| w.performance()).map_or(0.0, |p| p.now()) - t0;
        let bounds_tex = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("march frame bounds"),
            size: wgpu::Extent3d { width: 288, height: row_count, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &bounds_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(&rows),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(288 * 16), rows_per_image: Some(row_count) },
            wgpu::Extent3d { width: 288, height: row_count, depth_or_array_layers: 1 },
        );
        let bounds_view = bounds_tex.create_view(&Default::default());

        // ---- per variant
        let mut infos = [VariantInfo::zeroed(); MAX_VARIANTS];
        for (i, (v, a)) in world.variants.iter().zip(&world.atlases.places).enumerate() {
            infos[i] = VariantInfo {
                center_radius: [v.center.x, v.center.y, v.center.z, v.radius],
                frame: [v.frame_half[0], v.frame_half[1], v.cull, v.class()],
                atlas: [a.uv_scale[0], a.uv_scale[1], v.grid as f32, a.mips as f32],
                res: [a.res[0], a.res[1], a.layer as f32, first_row[i] as f32],
                trans: [v.impostor_trans[0], v.impostor_trans[1], v.impostor_trans[2], 0.0],
                bmin: [v.bmin.x, v.bmin.y, v.bmin.z, crown_width(v)],
                bmax: [v.bmax.x, v.bmax.y, v.bmax.z, v.lod_scale],
            };
        }
        let info_buf = ctx.buffer_with("march variants", wgpu::BufferUsages::UNIFORM, bytemuck::cast_slice(&infos));
        let params = d.create_buffer(&wgpu::BufferDescriptor { label: Some("march params"), size: std::mem::size_of::<MarchParams>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let counters = d.create_buffer(&wgpu::BufferDescriptor { label: Some("march counters"), size: 64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
        let (w, h) = (ctx.targets.width, ctx.targets.height);
        let depth_copy = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("march depth before"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let depth_copy_view = depth_copy.create_view(&Default::default());

        // ---- the march's pipeline
        let tex = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false },
            count: None,
        };
        let uniform = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let mut entries = vec![
            uniform(0),
            uniform(1),
            uniform(2),
            tex(3),
            tex(4),
            tex(5),
            tex(6),
            wgpu::BindGroupLayoutEntry { binding: 7, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
        ];
        let a = world.atlases;
        fn view(binding: u32, v: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) }
        }
        let mut bound = vec![
            wgpu::BindGroupEntry { binding: 0, resource: ctx.frame_buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: info_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: params.as_entire_binding() },
            view(3, &a.albedo),
            view(4, &a.normal),
            view(5, &a.depth),
            view(6, &a.vis),
            wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::Sampler(&a.sampler) },
        ];
        if cfg.skip {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: 8,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            });
            bound.push(view(8, &bounds_view));
        }
        if cfg.slabs > 0 {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: 9,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            });
            bound.push(view(9, &depth_copy_view));
        }
        if cfg.count {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: 10,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            });
            bound.push(wgpu::BindGroupEntry { binding: 10, resource: counters.as_entire_binding() });
        }
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("march"), entries: &entries });
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("march"), layout: &layout, entries: &bound });
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("march"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let module = ctx.shader("march", &shader_source(include_str!("tm_march.wgsl"), &cfg));
        let boxes = cfg.proxy == 1;
        let make = |label: &str, vs: &str, fs: &str, boxes: bool| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Instance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint32, 2 => Uint32, 3 => Snorm16x2],
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: if boxes { wgpu::PrimitiveTopology::TriangleList } else { wgpu::PrimitiveTopology::TriangleStrip },
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: if boxes { Some(wgpu::Face::Front) } else { None },
                    ..Default::default()
                },
                depth_stencil: Some(ctx.depth_state()),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make("march", if boxes { "vs_box" } else { "vs" }, "fs", boxes);
        let box_pipeline = (cfg.proxy == 2).then(|| make("march boxes", "vs_box", "fs", true));
        let far_pipeline = (cfg.far > 0).then(|| make("march far", "vs_far", "fs_far", false));

        // ---- accumulation
        let acc_tex = |label: &str| {
            d.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let acc = [acc_tex("march mean a"), acc_tex("march mean b")];
        let acc_views = [acc[0].create_view(&Default::default()), acc[1].create_view(&Default::default())];
        let plain = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let acc_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("march mean"),
            entries: &[plain(0), plain(1), wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None }],
        });
        let acc_pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("march mean"), bind_group_layouts: &[Some(&acc_layout)], immediate_size: 0 });
        let acc_module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("march mean"), source: wgpu::ShaderSource::Wgsl(include_str!("tm_march_acc.wgsl").into()) });
        let screen = |label: &str, entry: &str, format: wgpu::TextureFormat| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&acc_pl),
                vertex: wgpu::VertexState { module: &acc_module, entry_point: Some("vs_screen"), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &acc_module, entry_point: Some(entry), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let acc_pipeline = screen("march mean", "fs_accumulate", wgpu::TextureFormat::Rgba32Float);
        let copy_pipeline = screen("march mean out", "fs_copy", HDR_FORMAT);
        let acc_params = d.create_buffer(&wgpu::BufferDescriptor { label: Some("march mean"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });

        March {
            vertices: if boxes { 36 } else { 4 },
            cfg,
            forest,
            pipeline,
            far_pipeline,
            box_pipeline,
            bind,
            instances,
            params,
            march_draws: Vec::new(),
            far_draws: Vec::new(),
            depth_copy,
            acc,
            acc_views,
            acc_layout,
            acc_pipeline,
            copy_pipeline,
            acc_params,
            acc_at: 0,
            counters,
            counted: Rc::new(RefCell::new([0; 16])),
            count_pending: None,
            drawn: 0,
            far_drawn: 0,
            passes: 0,
            bounds_ms,
        }
    }
}

/// Element `i` (from 1) of the Halton sequence in base `b`.
fn halton(mut i: u32, b: u32) -> f32 {
    let (mut f, mut r) = (1.0f32, 0.0f32);
    while i > 0 {
        f /= b as f32;
        r += f * (i % b) as f32;
        i /= b;
    }
    r
}

impl Technique for March {
    fn render(&mut self, ctx: &Ctx, _world: &World, frame: &FrameInfo, enc: &mut wgpu::CommandEncoder) {
        let cfg = &self.cfg;
        self.forest.select(frame, cfg, &mut self.march_draws, &mut self.far_draws);
        // the camera's stillness numbers the frames: the same pictures in every run
        let still = frame.still;
        let jitter = if cfg.jitter && still > 0 { [halton(still, 2) - 0.5, halton(still, 3) - 0.5] } else { [0.0, 0.0] };
        ctx.queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&MarchParams { jitter: [jitter[0], jitter[1], cfg.px, cfg.band], counts: [still, still, 0, 0] }));
        if cfg.count {
            ctx.queue.write_buffer(&self.counters, 0, &[0u8; 64]);
        }

        if cfg.black {
            let _ = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("march black"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &ctx.targets.hdr_view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &ctx.targets.depth_view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }

        // ---- the marched plants, in groups: each sees the depth the earlier ones left
        let groups = cfg.slabs.max(1) as usize;
        let n = self.march_draws.len();
        // (group edges at equal ratios of distance: the near groups hide the most)
        let edges: Vec<usize> = if groups > 1 && n > 1 && cfg.order != 1 {
            // (not nearest first: groups of equal counts)
            (0..=groups).map(|g| g * n / groups).collect()
        } else if groups > 1 && n > 1 {
            let (d0, d1) = (self.march_draws[0].near.max(CELL * 0.5), self.march_draws[n - 1].near.max(CELL));
            (0..=groups)
                .map(|g| {
                    if g == 0 {
                        0
                    } else if g == groups {
                        n
                    } else {
                        let edge = d0 * (d1 / d0).powf(g as f32 / groups as f32);
                        self.march_draws.partition_point(|x| x.near < edge)
                    }
                })
                .collect()
        } else {
            vec![0, n]
        };
        self.drawn = 0;
        self.passes = 0;
        let size = wgpu::Extent3d { width: ctx.targets.width, height: ctx.targets.height, depth_or_array_layers: 1 };
        for g in 0..edges.len() - 1 {
            let run = &self.march_draws[edges[g]..edges[g + 1]];
            if run.is_empty() && g > 0 {
                continue;
            }
            if cfg.slabs > 0 {
                enc.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo { texture: &ctx.targets.depth, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    wgpu::TexelCopyTextureInfo { texture: &self.depth_copy, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    size,
                );
            }
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("march"),
                color_attachments: &[Some(ctx.hdr_attachment())],
                depth_stencil_attachment: Some(ctx.depth_attachment()),
                timestamp_writes: ctx.timer.render("march"),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.instances.slice(..));
            // (nearest first: the near cells' boxes, then the rest as rectangles)
            let mut boxes_now = None;
            for dr in run {
                let as_box = self.box_pipeline.is_some() && dr.near < BOX_NEAR;
                if boxes_now != Some(as_box) {
                    pass.set_pipeline(if as_box { self.box_pipeline.as_ref().unwrap() } else { &self.pipeline });
                    boxes_now = Some(as_box);
                }
                pass.draw(0..if as_box { 36 } else { self.vertices }, dr.first..dr.first + dr.count);
                self.drawn += dr.count;
            }
            self.passes += 1;
        }

        // ---- the plants the march leaves to the far representation
        self.far_drawn = 0;
        if let Some(far) = &self.far_pipeline {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("march far"),
                color_attachments: &[Some(ctx.hdr_attachment())],
                depth_stencil_attachment: Some(ctx.depth_attachment()),
                timestamp_writes: ctx.timer.render("far"),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(far);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.instances.slice(..));
            for dr in &self.far_draws {
                pass.draw(0..4, dr.first..dr.first + dr.count);
                self.far_drawn += dr.count;
            }
        }

        // ---- the mean of the still frames, and that back into the frame's picture
        if cfg.acc {
            let (new, old) = (self.acc_at, 1 - self.acc_at);
            ctx.queue.write_buffer(&self.acc_params, 0, bytemuck::cast_slice(&[1.0 / (still as f32 + 1.0), 0.0, 0.0, 0.0]));
            let group = |a: &wgpu::TextureView, b: &wgpu::TextureView| {
                ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("march mean"),
                    layout: &self.acc_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(a) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(b) },
                        wgpu::BindGroupEntry { binding: 2, resource: self.acc_params.as_entire_binding() },
                    ],
                })
            };
            fn full(view: &wgpu::TextureView) -> wgpu::RenderPassColorAttachment<'_> {
                wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } }
            }
            {
                let bg = group(&ctx.targets.hdr_view, &self.acc_views[old]);
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("march mean"),
                    color_attachments: &[Some(full(&self.acc_views[new]))],
                    depth_stencil_attachment: None,
                    timestamp_writes: ctx.timer.render("mean"),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.acc_pipeline);
                pass.set_bind_group(0, &bg, &[]);
                pass.draw(0..4, 0..1);
            }
            {
                let bg = group(&self.acc_views[new], &self.acc_views[old]);
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("march mean out"),
                    color_attachments: &[Some(full(&ctx.targets.hdr_view))],
                    depth_stencil_attachment: None,
                    timestamp_writes: ctx.timer.render("mean"),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.copy_pipeline);
                pass.set_bind_group(0, &bg, &[]);
                pass.draw(0..4, 0..1);
            }
            self.acc_at = old;
        }

        // ---- the counters back (they arrive a frame or two later)
        if cfg.count {
            // (last frame's copy can be mapped now that its commands were submitted)
            if let Some(b) = self.count_pending.take() {
                let (b2, counted) = (b.clone(), self.counted.clone());
                b.slice(..).map_async(wgpu::MapMode::Read, move |res| {
                    if res.is_ok() {
                        if let Ok(data) = b2.slice(..).get_mapped_range() {
                            counted.borrow_mut().copy_from_slice(bytemuck::cast_slice(&data));
                        }
                        b2.unmap();
                    }
                });
            }
            let buf = ctx.device.create_buffer(&wgpu::BufferDescriptor { label: Some("march counters back"), size: 64, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            enc.copy_buffer_to_buffer(&self.counters, 0, &buf, 0, 64);
            self.count_pending = Some(buf);
        }
    }

    fn stats(&self) -> Vec<(String, f64)> {
        let mut s = vec![
            ("instances drawn".into(), self.drawn as f64 + self.far_drawn as f64),
            ("instances marched".into(), self.drawn as f64),
            ("instances far".into(), self.far_drawn as f64),
            ("march draws".into(), self.march_draws.len() as f64),
            ("plants in the scene".into(), self.forest.count as f64),
            ("draw calls".into(), self.march_draws.len() as f64 + self.far_draws.len() as f64),
            ("march passes".into(), self.passes as f64),
            ("frame bounds ms".into(), self.bounds_ms),
        ];
        if self.cfg.count {
            let c = self.counted.borrow();
            for (k, name) in ["fragments", "fragments in the box", "fragments marched", "hits", "depth reads", "march steps", "fragments hidden before the march", "", "far fragments", "far hits"].iter().enumerate().filter(|x| !x.1.is_empty()) {
                s.push((format!("count: {name}"), c[k] as f64));
            }
        }
        s
    }
}
