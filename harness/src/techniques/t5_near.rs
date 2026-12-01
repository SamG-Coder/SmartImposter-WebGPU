//! Technique `near`: the near field. Real meshes close to the camera, handed over to impostors
//! the way the desktop does it, leaves whose transparency needs no sorting, and a temporal pass
//! that holds the picture still (web/RESULTS-near.md has the measurements).
//!
//! * **Meshes.** The pack's meshes are full detail and have no levels (a tree is up to 120
//!   million triangles once its branches are placed), so `web/tools/near_lods.py` builds a chain
//!   of reduced meshes per branch (`near_NN.bin`). Every frame the CPU finds the plants within
//!   the desktop's mesh distance (`--lod 50`, band 12 m, scaled per variant as `renderer.rs
//!   update_instances` does), culls their parts against the frustum, picks for each part the
//!   coarsest level whose grid is under `k` pixels, and draws each (mesh, level) as one instanced
//!   indirect draw.
//! * **Handover.** Inside the band a plant is drawn both ways, and one random number per (pixel,
//!   frame, plant) decides which copy a pixel shows (`rt.glsl lodRand`, `meshFade`).
//! * **Leaves.** A reduced leaf is a card with a `cover` under 1, a grass card has a texture
//!   alpha, an impostor texel a coverage. How such an opacity becomes pixels is the leaf mode:
//!   alpha test, alpha to coverage (a 4x multisampled mesh pass), hashed alpha, a blue-noise
//!   threshold, or the desktop's white noise. None of them sorts anything.
//! * **Temporal pass.** `near/temporal.rs`: jitter, reprojection, history clip, and the plain
//!   average of a still camera's frames. Other techniques can use it as it is.
//!
//! Not here: the sun's shadows (another technique's work; meshes and impostors are unshadowed, as
//! the baseline), and the desktop's traced ambient occlusion, for which a mesh borrows the
//! occlusion of its own impostor bake.
//!
//! No shared file of the harness is changed. The files this needs beyond the harness's pack are
//! fetched by the technique itself (`near/data.rs`); experiment switches are URL parameters
//! (`Settings::from_url`), e.g. `?technique=near&leaf=hashed&taa=0`, or
//! `python tools/run_bench.py --technique "near&leaf=hashed&taa=0" --run near_hashed_1m`.

#[path = "near/data.rs"]
mod data;
#[path = "near/temporal.rs"]
pub mod temporal;

use super::{Entry, Technique, World};
use crate::gpu::{Ctx, FrameInfo, DEPTH_FORMAT, HDR_FORMAT};
use crate::pack::variant_of;
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Vec3};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

pub const ENTRY: Entry = Entry {
    name: "near",
    about: "meshes near the camera at levels of detail, stochastic handover to impostors, leaf modes, temporal pass",
    atlas_skip_levels: 0,
    keep_atlas_files: false,
    create: |ctx, world| Box::new(Near::new(ctx, world)),
};

// ------------------------------------------------------------------------------------ settings

pub const LEAF_TEST: u32 = 0;
pub const LEAF_A2C: u32 = 1;
pub const LEAF_HASHED: u32 = 2;
pub const LEAF_BLUE: u32 = 3;
pub const LEAF_WHITE: u32 = 4;

/// The experiment switches, from the page's URL (and `near_set` while running).
#[derive(Clone, Debug)]
pub struct Settings {
    /// `leaf=test|a2c|hashed|blue|white`: how an opacity under 1 becomes pixels
    pub leaf: u32,
    /// `dissolve=hard|frame|still`: 0 no band (a pop), 1 per pixel and frame (the desktop's), 2 per pixel
    pub dissolve: u32,
    /// `taa=0|1`: the temporal pass
    pub taa: bool,
    /// `jitter=0|1` (default: as `taa`)
    pub jitter: bool,
    /// `clip=1.25`: the history clip's width; 0 = none
    pub clip: f32,
    /// `k=1`: the coarsest level's grid may be this many pixels
    pub k: f32,
    /// `lod=50`, `band=12`: the desktop's mesh distance and band (m); `lod=0`: impostors only
    pub lod: f32,
    pub band: f32,
    /// `ao=1|0`: meshes take their occlusion from the impostor bake
    pub baked_ao: bool,
    /// `cutoff=0.5`, `falling=0|1`: the alpha test's cutoff; falling = the desktop's, lower on coarse levels
    pub cutoff: f32,
    pub falling: bool,
    /// `hasht=0|1`: hashed alpha's threshold shifted every frame
    pub hash_time: bool,
    /// `cull=1|0`: frustum culling of plants and parts
    pub cull: bool,
    /// `indirect=1|0`: indirect draws (0: the same draws, direct)
    pub indirect: bool,
    /// `meshes=1|0`: draw the meshes (0: only their place is kept free of impostors)
    pub meshes: bool,
    /// `bias=0`: impostor atlas level bias (the desktop's is -0.75, for its temporal filter)
    pub bias: f32,
    /// `seed=1|0`: a new random seed every frame (0: the same noise every frame)
    pub seed: bool,
    /// `level=-1`: force one level for every part (a debug switch)
    pub level: i32,
    /// `occl=1`: a measurement, not a technique: after the frame, every mesh part drawn is drawn
    /// again with an occlusion query against the finished depth, to count the parts (and their
    /// triangles) that show at all. Adds a pass; never in a timed run.
    pub occl: bool,
    /// set by `near_set("reset", ..)`: forget the temporal history at the next frame
    pub reset: bool,
}

impl Settings {
    fn from_url() -> Self {
        let get = |n: &str| data::url_param(n);
        let num = |n: &str, d: f32| get(n).and_then(|v| v.parse().ok()).unwrap_or(d);
        let flag = |n: &str, d: bool| get(n).map_or(d, |v| v != "0");
        let taa = flag("taa", true);
        let mut s = Settings {
            leaf: LEAF_BLUE,
            dissolve: 1,
            taa,
            jitter: flag("jitter", taa),
            clip: num("clip", 1.25),
            k: num("k", 1.0),
            lod: num("lod", 50.0),
            band: num("band", 12.0),
            baked_ao: flag("ao", true),
            cutoff: num("cutoff", 0.5),
            falling: flag("falling", false),
            hash_time: flag("hasht", true),
            cull: flag("cull", true),
            indirect: flag("indirect", true),
            meshes: flag("meshes", true),
            bias: num("bias", 0.0),
            seed: flag("seed", true),
            level: num("level", -1.0) as i32,
            occl: flag("occl", false),
            reset: false,
        };
        if let Some(v) = get("leaf") {
            s.set("leaf", &v);
        }
        if let Some(v) = get("dissolve") {
            s.set("dissolve", &v);
        }
        s
    }

    fn set(&mut self, name: &str, value: &str) -> bool {
        let f = value.parse::<f32>().unwrap_or(0.0);
        let b = value != "0";
        match name {
            "leaf" => {
                self.leaf = match value {
                    "test" => LEAF_TEST,
                    "a2c" => LEAF_A2C,
                    "hashed" => LEAF_HASHED,
                    "blue" => LEAF_BLUE,
                    "white" => LEAF_WHITE,
                    _ => return false,
                }
            }
            "dissolve" => {
                self.dissolve = match value {
                    "hard" => 0,
                    "frame" => 1,
                    "still" => 2,
                    _ => return false,
                }
            }
            "taa" => self.taa = b,
            "jitter" => self.jitter = b,
            "clip" => self.clip = f,
            "k" => self.k = f,
            "lod" => self.lod = f,
            "band" => self.band = f,
            "ao" => self.baked_ao = b,
            "cutoff" => self.cutoff = f,
            "falling" => self.falling = b,
            "hasht" => self.hash_time = b,
            "cull" => self.cull = b,
            "indirect" => self.indirect = b,
            "meshes" => self.meshes = b,
            "bias" => self.bias = f,
            "seed" => self.seed = b,
            "level" => self.level = f as i32,
            "occl" => self.occl = b,
            "reset" => self.reset = true,
            _ => return false,
        }
        true
    }
}

/// What the page's own script can reach while the technique runs (`near_set`, `near_read`,
/// `near_stats`: used by www/near.js for the measurements the benchmark protocol does not make).
struct Shared {
    device: wgpu::Device,
    queue: wgpu::Queue,
    settings: RefCell<Settings>,
    /// this frame before the temporal pass, and the frame as shown (both Rgba16Float)
    raw: wgpu::Texture,
    hdr: wgpu::Texture,
    size: [u32; 2],
    stats: RefCell<Vec<(String, f64)>>,
    /// settings changed: the gathered instance lists are stale
    dirty: std::cell::Cell<bool>,
}

thread_local! {
    static SHARED: RefCell<Option<Rc<Shared>>> = const { RefCell::new(None) };
}

/// Change a switch of the running `near` technique (the names of the URL parameters).
#[wasm_bindgen]
pub fn near_set(name: &str, value: &str) -> bool {
    SHARED.with(|s| {
        s.borrow().as_ref().is_some_and(|sh| {
            sh.dirty.set(true);
            sh.settings.borrow_mut().set(name, value)
        })
    })
}

/// The technique's counters of the last frame, as a JSON object.
#[wasm_bindgen]
pub fn near_stats() -> String {
    SHARED.with(|s| {
        s.borrow().as_ref().map_or("{}".to_string(), |sh| format!("{{{}}}", sh.stats.borrow().iter().map(|(k, v)| format!("\"{k}\":{v}")).collect::<Vec<_>>().join(",")))
    })
}

/// The last frame in linear radiance, as 16-bit floats: a promise of `width * height * 8` bytes,
/// RGBA, row by row from the top. `which` 0: the frame as drawn, before the temporal pass;
/// 1: the frame as shown (after it, before the tonemap).
#[wasm_bindgen]
pub fn near_read(which: u32) -> js_sys::Promise {
    let Some(sh) = SHARED.with(|s| s.borrow().clone()) else {
        return js_sys::Promise::reject(&JsValue::from_str("the near technique is not running"));
    };
    let (w, h) = (sh.size[0], sh.size[1]);
    let row = (w * 8).div_ceil(256) * 256;
    let buf = sh.device.create_buffer(&wgpu::BufferDescriptor { label: Some("near read"), size: row as u64 * h as u64, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let mut enc = sh.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: if which == 0 && sh.settings.borrow().taa { &sh.raw } else { &sh.hdr }, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    sh.queue.submit([enc.finish()]);
    js_sys::Promise::new(&mut |resolve, reject| {
        let b = buf.clone();
        buf.slice(..).map_async(wgpu::MapMode::Read, move |res| {
            if res.is_err() {
                let _ = reject.call1(&JsValue::NULL, &JsValue::from_str("near_read: the buffer could not be mapped"));
                return;
            }
            let mut px = vec![0u8; (w * h * 8) as usize];
            {
                let Ok(data) = b.slice(..).get_mapped_range() else { return };
                for y in 0..h as usize {
                    px[y * w as usize * 8..(y + 1) * w as usize * 8].copy_from_slice(&data[y * row as usize..y * row as usize + w as usize * 8]);
                }
            }
            b.unmap();
            let _ = resolve.call1(&JsValue::NULL, &js_sys::Uint8Array::from(&px[..]));
        });
    })
}

// ------------------------------------------------------------------------------------ GPU records

/// One plant of the impostor draw, 24 bytes (the baseline's record).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    pos: [f32; 3],
    yaw_scale: u32,
    data: u32,
    tilt: [i16; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct VariantInfo {
    center_radius: [f32; 4],
    frame: [f32; 4],
    atlas: [f32; 4],
    res: [f32; 4],
    trans: [f32; 4],
    leaf_tint: [f32; 4],
    bark_tint: [f32; 4],
    trans_tint: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct NearUniform {
    lod: [f32; 4],
    mode: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TreeRec {
    pos: [f32; 3],
    scale: f32,
    yaw: f32,
    up_x: f32,
    up_z: f32,
    fade: f32,
    data: u32,
    plant: u32,
    first_part: u32,
    pad: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct DrawArgs {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
}

const MAX_VARIANTS: usize = 64;
const MAX_TREES: usize = 8192;
/// The trans gain of the desktop's species table (renderer.rs TRANS_GAIN).
const TRANS_GAIN: f32 = 8.0;

fn pack_yaw_scale(yaw: f32, scale: f32) -> u32 {
    let turn = (yaw / std::f32::consts::TAU).rem_euclid(1.0);
    let y = ((turn * 65536.0).round() as u32) & 0xFFFF;
    let s = ((scale / 4.0).clamp(0.0, 1.0) * 65535.0).round() as u32;
    y | s << 16
}

/// v turned by the rotation that takes +y to the unit vector n (the shaders' `arc`).
fn arc(n: Vec3, v: Vec3) -> Vec3 {
    let a = Vec3::new(n.z, 0.0, -n.x);
    v * n.y + a.cross(v) + a * (a.dot(v) / (1.0 + n.y))
}

fn plant_rot(yaw: f32, up_x: f32, up_z: f32) -> Mat3 {
    let (s, c) = yaw.sin_cos();
    let (mut x, mut y, mut z) = (Vec3::new(c, 0.0, -s), Vec3::Y, Vec3::new(s, 0.0, c));
    if up_x != 0.0 || up_z != 0.0 {
        let n = Vec3::new(up_x, (1.0 - up_x * up_x - up_z * up_z).max(0.0).sqrt(), up_z);
        x = arc(n, x);
        y = n;
        z = arc(n, z);
    }
    Mat3::from_cols(x, y, z)
}

fn band_fade(centre: f32, width: f32, d: f32) -> f32 {
    let x = ((centre + 0.5 * width - d) / width.max(1e-3)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

// ------------------------------------------------------------------------------------ meshes

/// One (mesh, level) of a variant: what a draw needs.
#[derive(Clone, Copy)]
struct Bucket {
    variant: u32,
    first_index: u32,
    index_count: u32,
    base_vertex: i32,
}

struct PartCpu {
    /// the part's sphere in plant space (at scale 1)
    centre: Vec3,
    radius: f32,
    /// its scale: a level's grid in the mesh's space times this is its size in the plant's
    scale: f32,
    /// the levels of its mesh: (grid in metres, bucket), finest first
    first_level: u32,
    level_count: u32,
}

struct VariantMeshes {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    textures: wgpu::BindGroup,
    parts: Vec<PartCpu>,
    /// its parts' place in the `parts` storage buffer
    first_part: u32,
    /// (grid, bucket) of every level of every mesh
    levels: Vec<(f32, u32)>,
}

/// A uniform grid of the scene's plants, for "which plants are near the camera".
struct PlantGrid {
    lo: [f32; 2],
    cell: f32,
    n: [usize; 2],
    starts: Vec<u32>,
    order: Vec<u32>,
}

impl PlantGrid {
    fn new(world: &World) -> Self {
        let (up, tilted) = (world.scene.upright(), world.scene.tilted());
        let xz = |i: usize| if i < up.len() { (up[i].pos[0], up[i].pos[2]) } else { (tilted[i - up.len()].pos[0], tilted[i - up.len()].pos[2]) };
        let total = up.len() + tilted.len();
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for i in 0..total {
            let (x, z) = xz(i);
            lo = [lo[0].min(x), lo[1].min(z)];
            hi = [hi[0].max(x), hi[1].max(z)];
        }
        if total == 0 {
            (lo, hi) = ([0.0; 2], [1.0; 2]);
        }
        let cell = 32.0;
        let n = [((hi[0] - lo[0]) / cell) as usize + 1, ((hi[1] - lo[1]) / cell) as usize + 1];
        let at = |x: f32, z: f32| ((z - lo[1]) / cell) as usize * n[0] + ((x - lo[0]) / cell) as usize;
        let mut starts = vec![0u32; n[0] * n[1] + 1];
        for i in 0..total {
            let (x, z) = xz(i);
            starts[at(x, z) + 1] += 1;
        }
        for k in 1..starts.len() {
            starts[k] += starts[k - 1];
        }
        let mut fill = starts.clone();
        let mut order = vec![0u32; total];
        for i in 0..total {
            let (x, z) = xz(i);
            let c = at(x, z);
            order[fill[c] as usize] = i as u32;
            fill[c] += 1;
        }
        PlantGrid { lo, cell, n, starts, order }
    }

    fn for_each_near(&self, x: f32, z: f32, reach: f32, mut f: impl FnMut(u32)) {
        let c = |v: f32, k: usize| (((v - self.lo[k]) / self.cell).floor() as isize).clamp(0, self.n[k] as isize - 1) as usize;
        for j in c(z - reach, 1)..=c(z + reach, 1) {
            for i in c(x - reach, 0)..=c(x + reach, 0) {
                let k = j * self.n[0] + i;
                for &p in &self.order[self.starts[k] as usize..self.starts[k + 1] as usize] {
                    f(p);
                }
            }
        }
    }
}

struct Msaa {
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    mesh: wgpu::RenderPipeline,
    to_ms: wgpu::RenderPipeline,
    to_ms_bind: wgpu::BindGroup,
    from_ms: wgpu::RenderPipeline,
    from_ms_bind: wgpu::BindGroup,
}

pub struct Near {
    shared: Rc<Shared>,
    temporal: temporal::Temporal,
    imp_pipeline: wgpu::RenderPipeline,
    mesh_pipeline: wgpu::RenderPipeline,
    msaa: Msaa,
    bind: wgpu::BindGroup,
    near_uniform: wgpu::Buffer,
    instances: wgpu::Buffer,
    plant_count: u32,
    grid: PlantGrid,
    meshes: Vec<Option<VariantMeshes>>,
    buckets: Vec<Bucket>,
    max_reach_scale: f32,
    trees_buf: wgpu::Buffer,
    part_inst: wgpu::Buffer,
    part_inst_cap: usize,
    indirect: wgpu::Buffer,
    indirect_ok: bool,
    // this frame's lists (kept between frames while the camera stands still)
    trees: Vec<TreeRec>,
    triples: Vec<[u32; 3]>,
    sorted: Vec<[u32; 2]>,
    draws: Vec<(u32, DrawArgs)>,
    counts: Vec<u32>,
    stat: Vec<(String, f64)>,
    load_ms: f64,
    mesh_megabytes: f64,
    occl_pipeline: wgpu::RenderPipeline,
    /// (parts tested, parts seen, triangles tested, triangles seen) of the last measurement read back
    occl_result: Rc<RefCell<[f64; 4]>>,
    occl_busy: Rc<std::cell::Cell<bool>>,
}

/// A one-shot channel for a map callback (no extra crate): the sender and an awaitable receiver.
fn futures_channel_lite() -> (impl FnOnce(bool), impl std::future::Future<Output = bool>) {
    let cell: Rc<RefCell<(Option<bool>, Option<std::task::Waker>)>> = Rc::new(RefCell::new((None, None)));
    let c2 = cell.clone();
    let tx = move |v: bool| {
        let w = {
            let mut b = c2.borrow_mut();
            b.0 = Some(v);
            b.1.take()
        };
        if let Some(w) = w {
            w.wake();
        }
    };
    let rx = std::future::poll_fn(move |cx| {
        let mut b = cell.borrow_mut();
        match b.0 {
            Some(v) => std::task::Poll::Ready(v),
            None => {
                b.1 = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        }
    });
    (tx, rx)
}

fn now() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map_or(0.0, |p| p.now())
}

impl Near {
    fn new(ctx: &Ctx, world: &World) -> Self {
        let d = &ctx.device;
        let t_start = now();
        assert!(world.variants.len() <= MAX_VARIANTS, "the near technique's variant table holds {MAX_VARIANTS}");
        let settings = Settings::from_url();
        let pack = data::url_param("pack").unwrap_or_else(|| "temperate8".into());
        let base = format!("/packs/{pack}/");

        // ---- every plant of the scene, in the pack's order (the impostor draw)
        let (upright, tilted) = (world.scene.upright(), world.scene.tilted());
        let mut inst: Vec<Instance> = Vec::with_capacity(upright.len() + tilted.len());
        inst.extend(upright.iter().map(|p| Instance { pos: p.pos, yaw_scale: pack_yaw_scale(p.yaw, p.scale), data: p.data, tilt: [0, 0] }));
        let q = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        inst.extend(tilted.iter().map(|p| Instance { pos: p.pos, yaw_scale: pack_yaw_scale(p.yaw, p.scale), data: p.data, tilt: [q(p.up_x), q(p.up_z)] }));
        let plant_count = inst.len() as u32;
        let instances = ctx.buffer_with("near impostor instances", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&inst));
        drop(inst);
        let grid = PlantGrid::new(world);

        // ---- the reduced meshes and the materials, variant by variant
        let mat_sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("near materials"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let tex_entry = |binding: u32, dim: wgpu::TextureViewDimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: dim, multisampled: false },
            count: None,
        };
        let sampler_entry = |binding: u32| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None };
        let mat_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("near materials"),
            entries: &[
                tex_entry(0, wgpu::TextureViewDimension::D2),
                tex_entry(1, wgpu::TextureViewDimension::D2),
                tex_entry(2, wgpu::TextureViewDimension::D2),
                tex_entry(3, wgpu::TextureViewDimension::D2),
                sampler_entry(4),
            ],
        });
        let dummy = |rgba: [u8; 4]| {
            let t = d.create_texture(&wgpu::TextureDescriptor {
                label: Some("near dummy"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            ctx.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &rgba,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
                wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            );
            t.create_view(&Default::default())
        };
        let dummies = [dummy([128, 128, 128, 255]), dummy([128, 128, 255, 255]), dummy([110, 90, 70, 255]), dummy([128, 128, 255, 255])];

        let mut meshes: Vec<Option<VariantMeshes>> = Vec::new();
        let mut buckets: Vec<Bucket> = Vec::new();
        let mut part_recs: Vec<[f32; 12]> = Vec::new();
        let mut species: Vec<(f32, f32)> = Vec::new(); // (foliage brightness, translucency mean) per variant
        let mut mesh_bytes = 0usize;
        let mut species_tex: std::collections::HashMap<String, wgpu::BindGroup> = std::collections::HashMap::new();
        for (vi, v) in world.variants.iter().enumerate() {
            let file = match data::fetch_sync(&format!("{base}near_{vi:02}.bin")) {
                Ok(f) => f,
                Err(e) => {
                    web_sys::console::warn_1(&JsValue::from_str(&format!("near: {e}: this variant stays an impostor (python tools/near_lods.py builds the file)")));
                    meshes.push(None);
                    species.push((1.0, 0.33));
                    continue;
                }
            };
            let nf = data::parse_near(&file).unwrap_or_else(|e| panic!("near_{vi:02}.bin: {e}"));
            mesh_bytes += nf.vertices.len() + nf.indices.len();
            let vertices = ctx.buffer_with("near vertices", wgpu::BufferUsages::VERTEX, &file[nf.vertices.clone()]);
            let indices = ctx.buffer_with("near indices", wgpu::BufferUsages::INDEX, &file[nf.indices.clone()]);
            // a level that is the same data as the one before it is the same bucket
            let mut levels: Vec<(f32, u32)> = Vec::with_capacity(nf.levels.len());
            for (li, l) in nf.levels.iter().enumerate() {
                let same = li > 0 && nf.levels[li - 1].first_index == l.first_index && nf.levels[li - 1].base_vertex == l.base_vertex;
                if !same {
                    buckets.push(Bucket { variant: vi as u32, first_index: l.first_index, index_count: l.index_count, base_vertex: l.base_vertex as i32 });
                }
                levels.push((l.cell, buckets.len() as u32 - 1));
            }
            let first_part = part_recs.len() as u32;
            let parts = nf
                .parts
                .iter()
                .map(|p| {
                    let m = &nf.meshes[p.mesh as usize];
                    part_recs.push(p.m);
                    PartCpu { centre: p.apply(m.centre), radius: m.radius * p.scale, scale: p.scale, first_level: m.first_level, level_count: m.level_count }
                })
                .collect();
            species.push((nf.brightness, nf.translucency));
            drop(file);

            if !species_tex.contains_key(&v.species) {
                let mut views: [Option<wgpu::TextureView>; 4] = [None, None, None, None];
                match data::fetch_sync(&format!("{base}tex_{}.bin", v.species)) {
                    Ok(tf) => {
                        for m in data::parse_textures(&tf).unwrap_or_else(|e| panic!("tex_{}.bin: {e}", v.species)) {
                            if m.slot > 3 {
                                continue;
                            }
                            let tex = d.create_texture(&wgpu::TextureDescriptor {
                                label: Some("near material"),
                                size: wgpu::Extent3d { width: m.width, height: m.height, depth_or_array_layers: 1 },
                                mip_level_count: m.levels,
                                sample_count: 1,
                                dimension: wgpu::TextureDimension::D2,
                                format: if m.srgb { wgpu::TextureFormat::Bc7RgbaUnormSrgb } else { wgpu::TextureFormat::Bc7RgbaUnorm },
                                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                                view_formats: &[],
                            });
                            let mut o = m.offset;
                            for l in 0..m.levels {
                                // (a level's blocks cover its size rounded up to whole blocks)
                                let (bw, bh) = (((m.width >> l).max(1)).div_ceil(4), ((m.height >> l).max(1)).div_ceil(4));
                                let bytes = (bw * bh * 16) as usize;
                                ctx.queue.write_texture(
                                    wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: l, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                                    &tf[o..o + bytes],
                                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bw * 16), rows_per_image: Some(bh) },
                                    wgpu::Extent3d { width: bw * 4, height: bh * 4, depth_or_array_layers: 1 },
                                );
                                o += bytes;
                            }
                            mesh_bytes += m.bytes;
                            views[m.slot as usize] = Some(tex.create_view(&Default::default()));
                        }
                    }
                    Err(e) => web_sys::console::warn_1(&JsValue::from_str(&format!("near: {e}: flat colours instead (si_web_export textures)"))),
                }
                let view = |k: usize| wgpu::BindGroupEntry { binding: k as u32, resource: wgpu::BindingResource::TextureView(views[k].as_ref().unwrap_or(&dummies[k])) };
                let bg = d.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("near materials"),
                    layout: &mat_layout,
                    entries: &[view(0), view(1), view(2), view(3), wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&mat_sampler) }],
                });
                species_tex.insert(v.species.clone(), bg);
            }
            meshes.push(Some(VariantMeshes { vertices, indices, textures: species_tex[&v.species].clone(), parts, first_part, levels }));
        }
        if part_recs.is_empty() {
            part_recs.push([0.0; 12]);
        }
        let parts_buf = ctx.buffer_with("near parts", wgpu::BufferUsages::STORAGE, bytemuck::cast_slice(&part_recs));
        let load_ms = now() - t_start;

        // ---- per variant: its impostor's frame, its place in the atlases, its materials' tints
        let mut infos = [VariantInfo::zeroed(); MAX_VARIANTS];
        for (i, (v, a)) in world.variants.iter().zip(&world.atlases.places).enumerate() {
            let (bright, tb) = species[i];
            infos[i] = VariantInfo {
                center_radius: [v.center.x, v.center.y, v.center.z, v.radius],
                frame: [v.frame_half[0], v.frame_half[1], v.cull, v.class()],
                atlas: [a.uv_scale[0], a.uv_scale[1], v.grid as f32, a.mips as f32],
                res: [a.res[0], a.res[1], a.layer as f32, v.lod_scale.max(1e-3)],
                trans: [v.impostor_trans[0], v.impostor_trans[1], v.impostor_trans[2], if v.alpha_cards { 1.0 } else { 0.0 }],
                leaf_tint: [v.leaf_tint[0], v.leaf_tint[1], v.leaf_tint[2], bright],
                bark_tint: [v.bark_tint[0], v.bark_tint[1], v.bark_tint[2], 0.0],
                trans_tint: [2.0 * TRANS_GAIN * v.trans_tint[0], 2.0 * TRANS_GAIN * v.trans_tint[1], 2.0 * TRANS_GAIN * v.trans_tint[2], 0.33 / tb],
            };
        }
        let info_buf = ctx.buffer_with("near variants", wgpu::BufferUsages::UNIFORM, bytemuck::cast_slice(&infos));
        let near_uniform = d.create_buffer(&wgpu::BufferDescriptor { label: Some("near"), size: std::mem::size_of::<NearUniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let trees_buf = d.create_buffer(&wgpu::BufferDescriptor { label: Some("near trees"), size: (MAX_TREES * std::mem::size_of::<TreeRec>()) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let part_inst_cap = 1 << 20;
        let part_inst = d.create_buffer(&wgpu::BufferDescriptor { label: Some("near part instances"), size: (part_inst_cap * 8) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let indirect = d.create_buffer(&wgpu::BufferDescriptor { label: Some("near indirect"), size: (buckets.len().max(1) * 20) as u64, usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });

        // the blue-noise tile (void and cluster, 64 x 64; near/bluenoise64.bin)
        let blue = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("near blue noise"),
            size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &blue, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            include_bytes!("near/bluenoise64.bin"),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(64), rows_per_image: Some(64) },
            wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
        );

        let uniform = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let storage = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let arr = wgpu::TextureViewDimension::D2Array;
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("near"),
            entries: &[uniform(0), uniform(1), tex_entry(2, arr), tex_entry(3, arr), tex_entry(4, arr), tex_entry(5, arr), sampler_entry(6), uniform(7), storage(8), storage(9), tex_entry(10, wgpu::TextureViewDimension::D2)],
        });
        let a = world.atlases;
        fn view(binding: u32, v: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) }
        }
        let blue_view = blue.create_view(&Default::default());
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("near"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: ctx.frame_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: info_buf.as_entire_binding() },
                view(2, &a.albedo),
                view(3, &a.normal),
                view(4, &a.depth),
                view(5, &a.vis),
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&a.sampler) },
                wgpu::BindGroupEntry { binding: 7, resource: near_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 8, resource: parts_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 9, resource: trees_buf.as_entire_binding() },
                view(10, &blue_view),
            ],
        });

        let module = ctx.shader("near", include_str!("t5_near.wgsl"));
        let target = [Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })];
        let pl_imp = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("near impostors"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let imp_pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("near impostors"),
            layout: Some(&pl_imp),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_imp"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint32, 2 => Uint32, 3 => Snorm16x2],
                })],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, cull_mode: None, ..Default::default() },
            depth_stencil: Some(ctx.depth_state()),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_imp"), compilation_options: Default::default(), targets: &target }),
            multiview_mask: None,
            cache: None,
        });
        let pl_mesh = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("near meshes"), bind_group_layouts: &[Some(&layout), Some(&mat_layout)], immediate_size: 0 });
        let mesh_buffers = [
            Some(wgpu::VertexBufferLayout { array_stride: data::VERTEX_BYTES as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint8x4, 2 => Float32x2] }),
            Some(wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![3 => Uint32x2] }),
        ];
        let mesh = |samples: u32, entry: &str| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("near meshes"),
                layout: Some(&pl_mesh),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_mesh"), compilation_options: Default::default(), buffers: &mesh_buffers },
                // (leaves are single sheets seen from both sides)
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: Some(ctx.depth_state()),
                multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: samples > 1 },
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(entry), compilation_options: Default::default(), targets: &target }),
                multiview_mask: None,
                cache: None,
            })
        };
        let mesh_pipeline = mesh(1, "fs_mesh");
        let occl_pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("near occlusion measurement"),
            layout: Some(&pl_mesh),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_mesh"), compilation_options: Default::default(), buffers: &mesh_buffers },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { depth_write_enabled: Some(false), depth_compare: Some(wgpu::CompareFunction::GreaterEqual), ..ctx.depth_state() }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_mesh"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::empty() })] }),
            multiview_mask: None,
            cache: None,
        });

        // ---- the multisampled mesh pass (leaf mode: alpha to coverage)
        let (w, h) = (ctx.targets.width, ctx.targets.height);
        let ms = |label: &str, format: wgpu::TextureFormat| {
            d.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 4,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default())
        };
        let (ms_color, ms_depth) = (ms("near msaa colour", HDR_FORMAT), ms("near msaa depth", DEPTH_FORMAT));
        let temporal = temporal::Temporal::new(ctx);
        let helper = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("near msaa"), source: wgpu::ShaderSource::Wgsl(include_str!("near/msaa.wgsl").into()) });
        let always = wgpu::DepthStencilState { depth_compare: Some(wgpu::CompareFunction::Always), ..ctx.depth_state() };
        let to_ms = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("near to msaa"),
            layout: None,
            vertex: wgpu::VertexState { module: &helper, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: Some(always.clone()),
            multisample: wgpu::MultisampleState { count: 4, mask: !0, alpha_to_coverage_enabled: false },
            fragment: Some(wgpu::FragmentState { module: &helper, entry_point: Some("fs_to_ms"), compilation_options: Default::default(), targets: &target }),
            multiview_mask: None,
            cache: None,
        });
        let from_ms = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("near from msaa"),
            layout: None,
            vertex: wgpu::VertexState { module: &helper, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: Some(always),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &helper, entry_point: Some("fs_depth_from_ms"), compilation_options: Default::default(), targets: &[] }),
            multiview_mask: None,
            cache: None,
        });
        let raw_view = temporal.raw.create_view(&Default::default());
        let to_ms_bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("near to msaa"),
            layout: &to_ms.get_bind_group_layout(0),
            entries: &[view(0, &raw_view), view(1, &ctx.targets.depth_view)],
        });
        let from_ms_bind = d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("near from msaa"), layout: &from_ms.get_bind_group_layout(0), entries: &[view(2, &ms_depth)] });
        let msaa = Msaa { color_view: ms_color, depth_view: ms_depth, mesh: mesh(4, "fs_mesh_a2c"), to_ms, to_ms_bind, from_ms, from_ms_bind };

        let max_reach_scale = world.variants.iter().map(|v| v.lod_scale).fold(0.0f32, f32::max);
        let shared = Rc::new(Shared {
            device: ctx.device.clone(),
            queue: ctx.queue.clone(),
            settings: RefCell::new(settings),
            raw: temporal.raw.clone(),
            hdr: ctx.targets.hdr.clone(),
            size: [w, h],
            stats: RefCell::new(Vec::new()),
            dirty: std::cell::Cell::new(true),
        });
        SHARED.with(|s| *s.borrow_mut() = Some(shared.clone()));
        let n_buckets = buckets.len();
        Near {
            shared,
            temporal,
            imp_pipeline,
            mesh_pipeline,
            msaa,
            bind,
            near_uniform,
            instances,
            plant_count,
            grid,
            meshes,
            buckets,
            max_reach_scale,
            trees_buf,
            part_inst,
            part_inst_cap,
            indirect,
            indirect_ok: ctx.features.contains(wgpu::Features::INDIRECT_FIRST_INSTANCE),
            trees: Vec::new(),
            triples: Vec::new(),
            sorted: Vec::new(),
            draws: Vec::new(),
            counts: vec![0; n_buckets + 1],
            stat: Vec::new(),
            load_ms,
            mesh_megabytes: mesh_bytes as f64 / 1e6,
            occl_pipeline,
            occl_result: Rc::new(RefCell::new([0.0; 4])),
            occl_busy: Rc::new(std::cell::Cell::new(false)),
        }
    }

    /// The plants within the mesh distance, their parts in the frustum and each part's level:
    /// `self.trees` (one record per plant drawn as a mesh) and `self.draws` (one per (mesh, level)
    /// with parts to draw), the part instances sorted by draw in `self.sorted`.
    fn gather(&mut self, ctx: &Ctx, world: &World, frame: &FrameInfo, s: &Settings) {
        self.trees.clear();
        self.triples.clear();
        self.draws.clear();
        self.sorted.clear();
        if s.lod <= 0.0 {
            return;
        }
        let cam = frame.cam.pos;
        let (upright, tilted) = (world.scene.upright(), world.scene.tilted());
        let far = s.lod + 0.5 * s.band;
        let reach = far * self.max_reach_scale + 24.0;
        let (trees, triples, meshes) = (&mut self.trees, &mut self.triples, &self.meshes);
        self.grid.for_each_near(cam.x, cam.z, reach, |pi| {
            let i = pi as usize;
            let (pos, scale, yaw, up_x, up_z, data) = if i < upright.len() {
                let p = &upright[i];
                (Vec3::from(p.pos), p.scale, p.yaw, 0.0, 0.0, p.data)
            } else {
                let p = &tilted[i - upright.len()];
                (Vec3::from(p.pos), p.scale, p.yaw, p.up_x, p.up_z, p.data)
            };
            let vi = variant_of(data);
            let Some(vm) = meshes[vi].as_ref() else { return };
            let v = &world.variants[vi];
            // (cheap first: nothing further than the band's far side from the plant's foot plus its size)
            if (pos - cam).length_squared() > (far * v.lod_scale + 2.0 * v.radius * scale + 2.0).powi(2) || trees.len() >= MAX_TREES {
                return;
            }
            let rot = plant_rot(yaw, up_x, up_z);
            let centre = pos + rot * (v.center * scale);
            let d = centre.distance(cam);
            let mut fade = band_fade(s.lod, s.band, d / v.lod_scale.max(1e-3));
            if s.dissolve == 0 {
                fade = if fade >= 0.5 { 1.0 } else { 0.0 };
            }
            if fade <= 0.0 {
                return;
            }
            let r_tree = v.radius * scale;
            // (how far inside the frustum the plant's sphere is: all in, partly, or out)
            let inside = frame.planes.iter().map(|p| p.truncate().dot(centre) + p.w).fold(f32::MAX, f32::min);
            if s.cull && inside < -r_tree {
                return;
            }
            let whole = !s.cull || inside >= r_tree;
            let slot = trees.len() as u32;
            trees.push(TreeRec { pos: pos.to_array(), scale, yaw, up_x, up_z, fade, data, plant: pi, first_part: vm.first_part, pad: 0 });
            for (k, part) in vm.parts.iter().enumerate() {
                let c = pos + rot * (part.centre * scale);
                let r = part.radius * scale;
                if !whole && !frame.sphere_visible(c, r) {
                    continue;
                }
                // the coarsest level whose grid is under k pixels where the part is nearest
                let dd = (c.distance(cam) - r).max(0.05);
                let allowed = s.k * dd * frame.pixel_angle / (part.scale * scale).max(1e-6);
                let levels = &vm.levels[part.first_level as usize..(part.first_level + part.level_count) as usize];
                let mut pick = levels[0].1;
                if s.level >= 0 {
                    pick = levels[(s.level as usize).min(levels.len() - 1)].1;
                } else {
                    for l in levels {
                        if l.0 <= allowed {
                            pick = l.1;
                        }
                    }
                }
                triples.push([pick, slot, vm.first_part + k as u32]);
            }
        });

        // ---- the part instances, sorted by (mesh, level)
        self.counts.iter_mut().for_each(|c| *c = 0);
        for t in &self.triples {
            self.counts[t[0] as usize + 1] += 1;
        }
        for k in 1..self.counts.len() {
            self.counts[k] += self.counts[k - 1];
        }
        self.sorted.resize(self.triples.len(), [0, 0]);
        let mut fill = self.counts.clone();
        for t in &self.triples {
            let at = &mut fill[t[0] as usize];
            self.sorted[*at as usize] = [t[1], t[2]];
            *at += 1;
        }
        for (b, bucket) in self.buckets.iter().enumerate() {
            let (first, end) = (self.counts[b], self.counts[b + 1]);
            if end > first {
                self.draws.push((bucket.variant, DrawArgs { index_count: bucket.index_count, instance_count: end - first, first_index: bucket.first_index, base_vertex: bucket.base_vertex, first_instance: first }));
            }
        }
        if self.sorted.len() > self.part_inst_cap {
            self.part_inst_cap = self.sorted.len().next_power_of_two();
            self.part_inst = ctx.device.create_buffer(&wgpu::BufferDescriptor { label: Some("near part instances"), size: (self.part_inst_cap * 8) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        }
        if !self.trees.is_empty() {
            ctx.queue.write_buffer(&self.trees_buf, 0, bytemuck::cast_slice(&self.trees));
            ctx.queue.write_buffer(&self.part_inst, 0, bytemuck::cast_slice(&self.sorted));
            let args: Vec<DrawArgs> = self.draws.iter().map(|d| d.1).collect();
            ctx.queue.write_buffer(&self.indirect, 0, bytemuck::cast_slice(&args));
        }
    }

    /// Every part instance drawn this frame, drawn again one by one with an occlusion query
    /// against the frame's finished depth (equal depth passes: the part is what the pixel shows).
    fn measure_occlusion(&self, ctx: &Ctx, enc: &mut wgpu::CommandEncoder) {
        // (WebGPU allows 4096 queries in a set here: one pass and one set per 4096 parts)
        const CHUNK: u32 = 4096;
        let n = self.sorted.len().min(1 << 20) as u32;
        let d = &ctx.device;
        let resolve = d.create_buffer(&wgpu::BufferDescriptor { label: Some("near occlusion resolve"), size: n as u64 * 8, usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
        let read = d.create_buffer(&wgpu::BufferDescriptor { label: Some("near occlusion read"), size: n as u64 * 8, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        // every part instance in draw order: (draw, instance)
        let mut list: Vec<(usize, u32)> = Vec::with_capacity(n as usize);
        for (k, (_, a)) in self.draws.iter().enumerate() {
            for i in a.first_instance..a.first_instance + a.instance_count {
                list.push((k, i));
            }
        }
        list.truncate(n as usize);
        let tris: Vec<f64> = list.iter().map(|&(k, _)| self.draws[k].1.index_count as f64 / 3.0).collect();
        for (c, chunk) in list.chunks(CHUNK as usize).enumerate() {
            let set = d.create_query_set(&wgpu::QuerySetDescriptor { label: Some("near occlusion"), ty: wgpu::QueryType::Occlusion, count: chunk.len() as u32 });
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("near occlusion measurement"),
                    color_attachments: &[Some(ctx.hdr_attachment())],
                    depth_stencil_attachment: Some(ctx.depth_attachment()),
                    timestamp_writes: None,
                    occlusion_query_set: Some(&set),
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.occl_pipeline);
                pass.set_bind_group(0, &self.bind, &[]);
                pass.set_vertex_buffer(1, self.part_inst.slice(..));
                let mut bound = usize::MAX;
                for (q, &(k, i)) in chunk.iter().enumerate() {
                    let (variant, a) = &self.draws[k];
                    if bound != *variant as usize {
                        let vm = self.meshes[*variant as usize].as_ref().unwrap();
                        pass.set_vertex_buffer(0, vm.vertices.slice(..));
                        pass.set_index_buffer(vm.indices.slice(..), wgpu::IndexFormat::Uint32);
                        pass.set_bind_group(1, &vm.textures, &[]);
                        bound = *variant as usize;
                    }
                    pass.begin_occlusion_query(q as u32);
                    pass.draw_indexed(a.first_index..a.first_index + a.index_count, a.base_vertex, i..i + 1);
                    pass.end_occlusion_query();
                }
            }
            enc.resolve_query_set(&set, 0..chunk.len() as u32, &resolve, (c as u64) * CHUNK as u64 * 8);
        }
        let q = list.len() as u32;
        enc.copy_buffer_to_buffer(&resolve, 0, &read, 0, q as u64 * 8);
        // (mapped once the frame is submitted: the callback runs after the GPU is done)
        let (result, busy, r) = (self.occl_result.clone(), self.occl_busy.clone(), read.clone());
        busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            let (tx, rx) = futures_channel_lite();
            r.slice(..q as u64 * 8).map_async(wgpu::MapMode::Read, move |res| tx(res.is_ok()));
            if rx.await {
                let data = r.slice(..q as u64 * 8).get_mapped_range().unwrap();
                let seen: Vec<bool> = data.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap()) > 0).collect();
                let tri_seen: f64 = tris.iter().zip(&seen).filter(|x| *x.1).map(|x| *x.0).sum();
                *result.borrow_mut() = [q as f64, seen.iter().filter(|&&b| b).count() as f64, tris.iter().sum(), tri_seen];
                drop(data);
                r.unmap();
            }
            busy.set(false);
        });
    }

    fn draw_meshes(&self, pass: &mut wgpu::RenderPass, s: &Settings) {
        if self.draws.is_empty() || !s.meshes {
            return;
        }
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(1, self.part_inst.slice(..));
        let mut bound = u32::MAX;
        for (k, (variant, a)) in self.draws.iter().enumerate() {
            if *variant != bound {
                let vm = self.meshes[*variant as usize].as_ref().unwrap();
                pass.set_vertex_buffer(0, vm.vertices.slice(..));
                pass.set_index_buffer(vm.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.set_bind_group(1, &vm.textures, &[]);
                bound = *variant;
            }
            if s.indirect && self.indirect_ok {
                pass.draw_indexed_indirect(&self.indirect, k as u64 * 20);
            } else {
                pass.draw_indexed(a.first_index..a.first_index + a.index_count, a.base_vertex, a.first_instance..a.first_instance + a.instance_count);
            }
        }
    }
}

impl Technique for Near {
    fn render(&mut self, ctx: &Ctx, world: &World, frame: &FrameInfo, enc: &mut wgpu::CommandEncoder) {
        let s = self.shared.settings.borrow().clone();
        if s.reset {
            self.shared.settings.borrow_mut().reset = false;
            self.temporal.reset();
        }
        let t0 = now();
        self.temporal.enabled = s.taa;
        self.temporal.jitter = s.jitter;
        self.temporal.clip = s.clip;
        self.temporal.begin(ctx, frame);

        let flags = (s.baked_ao as u32) | (s.falling as u32) << 1 | (s.hash_time as u32) << 2;
        let u = NearUniform { lod: [s.lod, s.band, s.bias, s.cutoff], mode: [s.leaf, s.dissolve, flags, if s.seed { frame.index } else { 0 }] };
        ctx.queue.write_buffer(&self.near_uniform, 0, bytemuck::bytes_of(&u));

        // (a camera that stands still draws what it drew: the lists are kept)
        if frame.still == 0 || self.shared.dirty.replace(false) {
            self.gather(ctx, world, frame, &s);
        }
        let gather_ms = now() - t0;

        if s.leaf == LEAF_A2C && s.meshes && !self.draws.is_empty() {
            // the frame so far into the multisampled targets, the meshes with alpha to coverage,
            // the colour resolved back into the frame, then the depth
            let (w, h) = (ctx.targets.width, ctx.targets.height);
            enc.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo { texture: &ctx.targets.hdr, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyTextureInfo { texture: &self.temporal.raw, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("near meshes, multisampled"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.msaa.color_view,
                        depth_slice: None,
                        resolve_target: Some(&ctx.targets.hdr_view),
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Discard },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.msaa.depth_view,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: ctx.timer.render("meshes"),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.msaa.to_ms);
                pass.set_bind_group(0, &self.msaa.to_ms_bind, &[]);
                pass.draw(0..3, 0..1);
                pass.set_pipeline(&self.msaa.mesh);
                self.draw_meshes(&mut pass, &s);
            }
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("near depth from multisampled"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(ctx.depth_attachment()),
                    timestamp_writes: ctx.timer.render("depth resolve"),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.msaa.from_ms);
                pass.set_bind_group(0, &self.msaa.from_ms_bind, &[]);
                pass.draw(0..3, 0..1);
            }
        } else {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("near meshes"),
                color_attachments: &[Some(ctx.hdr_attachment())],
                depth_stencil_attachment: Some(ctx.depth_attachment()),
                timestamp_writes: ctx.timer.render("meshes"),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.mesh_pipeline);
            self.draw_meshes(&mut pass, &s);
        }
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("near impostors"),
                color_attachments: &[Some(ctx.hdr_attachment())],
                depth_stencil_attachment: Some(ctx.depth_attachment()),
                timestamp_writes: ctx.timer.render("impostors"),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.imp_pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.instances.slice(..));
            pass.draw(0..4, 0..self.plant_count);
        }
        if s.occl && s.meshes && !self.sorted.is_empty() && !self.occl_busy.get() {
            self.measure_occlusion(ctx, enc);
        }
        self.temporal.resolve(ctx, frame, enc);

        let triangles: f64 = self.draws.iter().map(|d| d.1.index_count as f64 / 3.0 * d.1.instance_count as f64).sum();
        self.stat = vec![
            ("instances drawn".into(), self.plant_count as f64),
            ("draw calls".into(), self.draws.len() as f64 + 1.0),
            ("mesh plants".into(), self.trees.len() as f64),
            ("mesh parts".into(), self.sorted.len() as f64),
            ("mesh triangles".into(), triangles),
            ("mesh megabytes".into(), self.mesh_megabytes),
            ("near load ms".into(), self.load_ms),
            ("gather ms".into(), gather_ms),
            ("occlusion parts tested".into(), self.occl_result.borrow()[0]),
            ("occlusion parts seen".into(), self.occl_result.borrow()[1]),
            ("occlusion triangles tested".into(), self.occl_result.borrow()[2]),
            ("occlusion triangles seen".into(), self.occl_result.borrow()[3]),
        ];
        *self.shared.stats.borrow_mut() = self.stat.clone();
    }

    fn stats(&self) -> Vec<(String, f64)> {
        self.stat.clone()
    }
}
