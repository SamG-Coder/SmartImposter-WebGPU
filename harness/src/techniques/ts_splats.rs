//! Technique "splats": one plant species drawn as an ordered set of surfels (or as gaussian
//! splats made from them) instanced over the forest, with the level of detail just the number of
//! points drawn; every other plant, and the reference the splats are judged against, drawn the
//! desktop's way (a port of `impostor.rint`, ts_splats_imp.wgsl).
//!
//! The surfels come from `web/splat-study/surfels.py` (`splats_NN.bin` in the pack folder):
//! points sampled on the variant's mesh by area, lit with the texels the desktop baked into its
//! impostor atlas, in a progressive stratified order so that every prefix is an even sample of
//! the tree. A plant of w x h pixels on screen draws the first `ceil(k w h)` of them.
//!
//! An experiment is chosen in the page's address, `&so=key:value,...` (`Config::parse`), and can
//! be changed while the page runs by setting `globalThis.splatCfg` to the same kind of string
//! (the study page, www/splats.js, does that). web/RESULTS-splats.md has the table.
//!
//! Ways of drawing the points (`mode:`):
//!   cs    compute rasteriser: discs, nearest kept with a 32-bit atomicMax on depth, then the
//!         point's number written where its depth won, then one shading per pixel (default)
//!   quad  hardware quads, the same discs tested per fragment
//!   pt    hardware points: one pixel, kept with probability = the point's area in pixels
//!   sto   gaussians, stochastic transparency (kept with probability alpha, depth tested)
//!   hash  gaussians, hashed alpha (threshold fixed to the splat's surface, moved every frame)
//!   wb    gaussians, weighted blended order-independent transparency
//!   sort  gaussians sorted back to front on the CPU and blended (`solo` only: the reference)
//!   imp   no splats: the species drawn as impostors as well (the control)

use super::{Entry, Technique, World};
use crate::gpu::{Ctx, FrameInfo, FrameUniform, DEPTH_FORMAT, HDR_FORMAT};
use crate::pack::{variant_of, KIND_TREE};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};

pub const ENTRY: Entry = Entry {
    name: "splats",
    about: "one species as ordered surfels or gaussian splats (compute or hardware raster), the rest as the desktop's impostor march",
    atlas_skip_levels: 0,
    keep_atlas_files: false,
    create: |ctx, world| Box::new(Splats::new(ctx, world)),
};

const MODES: [&str; 8] = ["cs", "quad", "pt", "sto", "hash", "wb", "sort", "imp"];
const M_CS: u32 = 0;
const M_PT: u32 = 2;
const M_STO: u32 = 3;
const M_HASH: u32 = 4;
const M_WB: u32 = 5;
const M_SORT: u32 = 6;
const M_IMP: u32 = 7;

/// Heights on screen (pixels) of the five trees of the `solo` layout, and where they stand.
const SOLO_PX: [f32; 5] = [512.0, 128.0, 32.0, 8.0, 2.0];
const SOLO_X: [f32; 5] = [0.20, 0.47, 0.64, 0.77, 0.87];
const SOLO_Y: f32 = 0.42;
/// items of 64 points the frame can hold (256 M points)
const ITEM_CAP: u32 = 4 << 20;
/// single points the frame can hold (plants of at most `tiny` points)
const TINY_CAP: u32 = 64 << 20;

// ------------------------------------------------------------------------------------ switches

#[derive(Clone, Debug, PartialEq)]
struct Config {
    mode: u32,
    /// points per pixel of the plant's frame on screen (w x h)
    k: f32,
    /// a fixed number of points for every plant (0: by `k`)
    n: u32,
    /// fewest points a plant is drawn with
    nmin: u32,
    /// scale on every point's area
    area: f32,
    /// 0 area kept (each of n points stands for 1/n of the mesh's area), 1 coverage kept (the
    /// atlas's covered share of the frame for this view, for n discs dropped at random in the
    /// frame), 2 none, 3 union (coverage kept for n discs dropped in the effective area that
    /// makes the full set come out at its own size: exact at n = 1 and at the full set)
    rule: u32,
    /// area x |n . v| instead of x 0.5
    orient: bool,
    /// 0 baked occlusion and visibility, 1 the normal only
    shade: u32,
    /// gaussian peak opacity
    opacity: f32,
    /// largest disc radius in pixels the compute rasteriser draws
    rmax: f32,
    /// every tree of the scene as this species
    all: bool,
    /// draw the other plants (as impostors)
    others: bool,
    /// the running mean while the camera stands still
    acc: bool,
    /// a sub-pixel offset per still frame (Halton 2, 3)
    jit: bool,
    /// clear the frame to black first
    black: bool,
    /// the mask view: species pixels (1, band / 16, 0), others (0, 0, 1)
    mask: bool,
    /// five trees in front of the camera, 512 .. 2 px tall, nothing else
    solo: bool,
    species: u32,
    /// added to the frame number in the random numbers
    seed: u32,
    /// plants of at most this many points (at most 8) go into a list of single points, one
    /// thread each, instead of a 64-thread item each (compute rasteriser only; 0 = off)
    tiny: u32,
    /// the surfel file's name suffix (`rand`: the shuffled control)
    file: String,
}

impl Config {
    fn parse(text: &str) -> Self {
        let mut c = Config {
            mode: M_CS,
            k: 1.0,
            n: 0,
            nmin: 1,
            area: 1.0,
            rule: 1,
            orient: false,
            shade: 0,
            opacity: 0.8,
            rmax: 24.0,
            all: false,
            others: true,
            acc: true,
            jit: true,
            black: false,
            mask: false,
            solo: false,
            species: 4,
            seed: 0,
            tiny: 8,
            file: String::new(),
        };
        for item in text.split(',').filter(|s| !s.is_empty()) {
            let (k, v) = item.split_once(':').unwrap_or((item, "1"));
            let f = v.parse::<f32>().unwrap_or(0.0);
            match k {
                "mode" => c.mode = MODES.iter().position(|m| *m == v).unwrap_or(0) as u32,
                "k" => c.k = f,
                "n" => c.n = f as u32,
                "nmin" => c.nmin = f as u32,
                "area" => c.area = f,
                "rule" => c.rule = match v { "area" => 0, "cov" => 1, "none" => 2, "union" => 3, "mix" => 4, _ => f as u32 },
                "orient" => c.orient = f != 0.0,
                "shade" => c.shade = f as u32,
                "op" => c.opacity = f,
                "rmax" => c.rmax = f,
                "all" => c.all = f != 0.0,
                "others" => c.others = f != 0.0,
                "acc" => c.acc = f != 0.0,
                "jit" => c.jit = f != 0.0,
                "black" => c.black = f != 0.0,
                "mask" => c.mask = f != 0.0,
                "solo" => c.solo = f != 0.0,
                "species" => c.species = f as u32,
                "seed" => c.seed = f as u32,
                "tiny" => c.tiny = (f as u32).min(8),
                "file" => c.file = v.to_string(),
                _ => web_sys::console::warn_1(&format!("splats: unknown option {k}").into()),
            }
        }
        c
    }
}

fn url_param(name: &str) -> Option<String> {
    let location = js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("location")).ok()?;
    let search = js_sys::Reflect::get(&location, &JsValue::from_str("search")).ok()?.as_string()?;
    search.trim_start_matches('?').split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (k == name).then(|| js_sys::decode_uri_component(v).ok().and_then(|s| s.as_string()).unwrap_or_else(|| v.to_string()))
    })
}

/// `globalThis.splatCfg`, if a page has set it.
fn runtime_config() -> Option<String> {
    js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("splatCfg")).ok()?.as_string()
}

/// A file of the server's, fetched synchronously (Technique::create is synchronous). The
/// request asks for text in a character set that maps every byte to one character.
fn fetch_sync(url: &str) -> Result<Vec<u8>, String> {
    let f = js_sys::Function::new_with_args(
        "url",
        "var x = new XMLHttpRequest(); x.open('GET', url, false); x.overrideMimeType('text/plain; charset=x-user-defined'); x.send();
         if (x.status !== 200) return x.status;
         var s = x.responseText, n = s.length, a = new Uint8Array(n);
         for (var i = 0; i < n; i++) a[i] = s.charCodeAt(i) & 255;
         return a;",
    );
    let r = f.call1(&JsValue::NULL, &JsValue::from_str(url)).map_err(|e| format!("{url}: {e:?}"))?;
    match r.dyn_into::<js_sys::Uint8Array>() {
        Ok(a) => Ok(a.to_vec()),
        Err(status) => Err(format!("{url}: HTTP {}", status.as_f64().unwrap_or(0.0))),
    }
}

// ------------------------------------------------------------------------------------ data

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

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    a: [u32; 4],
    b: [f32; 4],
    c: [u32; 4],
    d: [f32; 4],
    lo: [f32; 4],
    hi: [f32; 4],
    e: [u32; 4],
    planes: [[f32; 4]; 5],
    cover: [[f32; 4]; 72],
}

/// A splat plant (24 bytes): position, scale, yaw, data.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SplatInst {
    pos: [f32; 3],
    scale: f32,
    yaw: f32,
    data: u32,
}

/// An impostor plant (32 bytes): position, scale, yaw, up x and z (0, 0: upright), data.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ImpInst {
    pos: [f32; 3],
    scale: f32,
    yaw: f32,
    up: [f32; 2],
    data: u32,
}

struct SurfelFile {
    count: u32,
    lo: Vec3,
    hi: Vec3,
    area: f32,
    cover: Vec<f32>,
    records: Vec<u8>,
}

fn parse_surfels(b: &[u8]) -> Result<SurfelFile, String> {
    let u = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let f = |o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    if b.len() < 96 || &b[..4] != b"SISF" || u(4) != 1 {
        return Err("not a version 1 SISF surfel file".into());
    }
    let count = u(8);
    let nc = u(72) as usize;
    let start = 96 + nc * 4;
    if b.len() < start + count as usize * 16 {
        return Err("surfel file is truncated".into());
    }
    Ok(SurfelFile {
        count,
        lo: Vec3::new(f(16), f(20), f(24)),
        hi: Vec3::new(f(28), f(32), f(36)),
        area: f(40),
        cover: (0..nc).map(|i| f(96 + i * 4)).collect(),
        records: b[start..start + count as usize * 16].to_vec(),
    })
}

fn halton(mut i: u32, b: u32) -> f32 {
    let (mut f, mut r) = (1.0f32, 0.0f32);
    while i > 0 {
        f /= b as f32;
        r += f * (i % b) as f32;
        i /= b;
    }
    r
}

// ------------------------------------------------------------------------------------ technique

struct Pipes {
    lod: wgpu::ComputePipeline,
    args: wgpu::ComputePipeline,
    depth: wgpu::ComputePipeline,
    ident: wgpu::ComputePipeline,
    depth_tiny: wgpu::ComputePipeline,
    ident_tiny: wgpu::ComputePipeline,
    resolve: wgpu::RenderPipeline,
    quad: wgpu::RenderPipeline,
    point: wgpu::RenderPipeline,
    gauss: wgpu::RenderPipeline,
    wb: wgpu::RenderPipeline,
    wbcomp: wgpu::RenderPipeline,
    sort: wgpu::RenderPipeline,
    imp: wgpu::RenderPipeline,
    accum: wgpu::ComputePipeline,
    accout: wgpu::RenderPipeline,
}

struct Binds {
    g0: wgpu::BindGroup,
    lod: wgpu::BindGroup,
    args: wgpu::BindGroup,
    rast: wgpu::BindGroup,
    resolve: wgpu::BindGroup,
    draw: wgpu::BindGroup,
    wbcomp: wgpu::BindGroup,
    accum: wgpu::BindGroup,
    accout: wgpu::BindGroup,
    empty: wgpu::BindGroup,
}

pub struct Splats {
    cfg: Config,
    cfg_text: String,
    pipes: Pipes,
    binds: Binds,
    params: wgpu::Buffer,
    inst: wgpu::Buffer,
    imp_inst: wgpu::Buffer,
    counters: wgpu::Buffer,
    args: wgpu::Buffer,
    zbuf: wgpu::Buffer,
    ids: wgpu::Buffer,
    sorted: wgpu::Buffer,
    accp: wgpu::Buffer,
    wb_accum: wgpu::TextureView,
    wb_reveal: wgpu::TextureView,
    readback: wgpu::Buffer,
    reading: Rc<Cell<bool>>,
    last: Rc<Cell<[u32; 8]>>,
    n_splat: u32,
    n_others: u32,
    n_imp_species: u32,
    file: SurfelFile,
    /// plant-space positions of the surfels (the sorted reference sorts them on the CPU)
    positions: Vec<Vec3>,
    variant_frame: Vec<([f32; 2], Vec3)>,
    debug: u32,
    acc_frames: u32,
    sorted_count: u32,
    solo_base: Vec<SplatInst>,
    /// per atlas frame: the union rule's effective area over the frame's area
    union_area: Vec<f32>,
    has_rand: bool,
}

impl Splats {
    fn new(ctx: &Ctx, world: &World) -> Self {
        let d = &ctx.device;
        let cfg_text = url_param("so").unwrap_or_default();
        let cfg = Config::parse(&cfg_text);
        let pack = url_param("pack").unwrap_or_else(|| "temperate8".into());
        let file = fetch_sync(&format!("/packs/{pack}/splats_{:02}.bin", cfg.species)).and_then(|b| parse_surfels(&b)).unwrap_or_else(|e| panic!("splats: {e}"));
        // the shuffled control order (`file:rand`), the same surfels, if it is there
        let rand = fetch_sync(&format!("/packs/{pack}/splats_{:02}_rand.bin", cfg.species)).and_then(|b| parse_surfels(&b)).ok().filter(|r| r.count == file.count);
        let has_rand = rand.is_some();
        let positions: Vec<Vec3> = file
            .records
            .chunks_exact(16)
            .map(|r| {
                let w0 = u32::from_le_bytes(r[0..4].try_into().unwrap());
                let w1 = u32::from_le_bytes(r[4..8].try_into().unwrap());
                let q = Vec3::new((w0 & 0xFFFF) as f32, (w0 >> 16) as f32, (w1 & 0xFFFF) as f32) / 65535.0;
                file.lo + q * (file.hi - file.lo)
            })
            .collect();

        // ---- which plants are splats
        let species = cfg.species;
        let up = world.scene.upright();
        let mut splat: Vec<SplatInst> = Vec::new();
        let mut others: Vec<ImpInst> = Vec::new();
        for (i, p) in up.iter().enumerate() {
            let is_tree = i < world.scene.trees && world.variants[variant_of(p.data)].kind == KIND_TREE;
            if (cfg.all && is_tree) || variant_of(p.data) as u32 == species {
                splat.push(SplatInst { pos: p.pos, scale: p.scale, yaw: p.yaw, data: (p.data & !0xFF) | species });
            } else {
                others.push(ImpInst { pos: p.pos, scale: p.scale, yaw: p.yaw, up: [0.0, 0.0], data: p.data });
            }
        }
        for p in world.scene.tilted() {
            others.push(ImpInst { pos: p.pos, scale: p.scale, yaw: p.yaw, up: [p.up_x, p.up_z], data: p.data });
        }
        let n_splat = splat.len() as u32;
        let n_others = others.len() as u32;
        // the impostor list: the others, then the species (drawn only by `mode:imp`)
        let mut imp = others;
        imp.extend(splat.iter().map(|s| ImpInst { pos: s.pos, scale: s.scale, yaw: s.yaw, up: [0.0, 0.0], data: s.data }));
        let n_imp_species = n_splat;
        while splat.len() < SOLO_PX.len() {
            splat.push(SplatInst::zeroed());
        }
        while imp.len() < n_others as usize + SOLO_PX.len() {
            imp.push(ImpInst::zeroed());
        }

        let storage = wgpu::BufferUsages::STORAGE;
        let inst = ctx.buffer_with("splat plants", storage, bytemuck::cast_slice(&splat));
        let imp_inst = ctx.buffer_with("splat impostor plants", storage, bytemuck::cast_slice(&imp));
        let mut all_records = file.records.clone();
        if let Some(r) = &rand {
            all_records.extend_from_slice(&r.records);
        }
        let surfels = ctx.buffer_with("surfels", storage, &all_records);
        drop(all_records);
        drop(rand);
        drop(splat);
        drop(imp);

        let mut infos = vec![VariantInfo::zeroed(); 64];
        let mut variant_frame = Vec::new();
        for (i, (v, a)) in world.variants.iter().zip(&world.atlases.places).enumerate() {
            infos[i] = VariantInfo {
                center_radius: [v.center.x, v.center.y, v.center.z, v.radius],
                frame: [v.frame_half[0], v.frame_half[1], v.cull, v.class()],
                atlas: [a.uv_scale[0], a.uv_scale[1], v.grid as f32, a.mips as f32],
                res: [a.res[0], a.res[1], a.layer as f32, 0.0],
                trans: [v.impostor_trans[0], v.impostor_trans[1], v.impostor_trans[2], 0.0],
                bmin: [v.bmin.x, v.bmin.y, v.bmin.z, 0.0],
                bmax: [v.bmax.x, v.bmax.y, v.bmax.z, 0.0],
            };
            variant_frame.push((v.frame_half, v.center));
        }
        let variants = ctx.buffer_with("splat variants", wgpu::BufferUsages::UNIFORM, bytemuck::cast_slice(&infos));
        let params = d.create_buffer(&wgpu::BufferDescriptor { label: Some("splat params"), size: std::mem::size_of::<Params>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let buf = |label: &str, size: u64, usage: wgpu::BufferUsages| d.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false });
        let n_slots = (n_splat as u64).max(SOLO_PX.len() as u64);
        let items = buf("splat items", ITEM_CAP as u64 * 8, storage);
        let counters = buf("splat counters", 32, storage | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC);
        let inst_n = buf("splat counts", n_slots * 4, storage);
        let args = buf("splat args", 48, storage | wgpu::BufferUsages::INDIRECT);
        let tiny = buf("splat single points", TINY_CAP as u64 * 4, storage);
        let (w, h) = (ctx.targets.width, ctx.targets.height);
        let px = w as u64 * h as u64;
        let zbuf = buf("splat depth", px * 4, storage | wgpu::BufferUsages::COPY_DST);
        let ids = buf("splat ids", px * 4, storage | wgpu::BufferUsages::COPY_DST);
        let sorted = buf("splat sorted", (SOLO_PX.len() as u64 * file.count as u64 * 4).max(4), storage | wgpu::BufferUsages::COPY_DST);
        let acc = buf("splat accumulation", px * 16, storage);
        let accp = buf("splat accumulation params", 16, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let readback = buf("splat counters readback", 32, wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        let tex = |label: &str, format: wgpu::TextureFormat| {
            d.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default())
        };
        let wb_accum = tex("splat wb accum", wgpu::TextureFormat::Rgba16Float);
        let wb_reveal = tex("splat wb reveal", wgpu::TextureFormat::R16Float);

        // ---- layouts
        use wgpu::ShaderStages as S;
        let all = S::VERTEX | S::FRAGMENT | S::COMPUTE;
        let ub = |binding: u32, vis: S| wgpu::BindGroupLayoutEntry { binding, visibility: vis, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let sb = |binding: u32, vis: S, read_only: bool| wgpu::BindGroupLayoutEntry { binding, visibility: vis, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let tx = |binding: u32, vis: S, dim: wgpu::TextureViewDimension, filterable: bool| wgpu::BindGroupLayoutEntry { binding, visibility: vis, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable }, view_dimension: dim, multisampled: false }, count: None };
        let arr = wgpu::TextureViewDimension::D2Array;
        let l0 = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("splats 0"),
            entries: &[
                ub(0, all),
                ub(1, all),
                ub(2, all),
                sb(3, all, true),
                sb(4, all, true),
                tx(5, all, arr, true),
                tx(6, all, arr, true),
                tx(7, all, arr, true),
                tx(8, all, arr, true),
                wgpu::BindGroupLayoutEntry { binding: 9, visibility: all, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                sb(10, all, true),
            ],
        });
        let layout = |label: &str, entries: &[wgpu::BindGroupLayoutEntry]| d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries });
        let l_lod = layout("splats lod", &[sb(0, S::COMPUTE, false), sb(1, S::COMPUTE, false), sb(2, S::COMPUTE, false), sb(7, S::COMPUTE, false)]);
        let l_args = layout("splats args", &[sb(1, S::COMPUTE, false), sb(3, S::COMPUTE, false)]);
        let l_rast = layout("splats rast", &[sb(0, S::COMPUTE, true), sb(1, S::COMPUTE, false), sb(2, S::COMPUTE, true), sb(4, S::COMPUTE, false), sb(5, S::COMPUTE, false), sb(7, S::COMPUTE, true)]);
        let l_resolve = layout("splats resolve", &[sb(0, S::FRAGMENT, true), sb(2, S::FRAGMENT, true), sb(4, S::FRAGMENT, true), sb(5, S::FRAGMENT, true), sb(7, S::FRAGMENT, true)]);
        let vf = S::VERTEX | S::FRAGMENT;
        let l_draw = layout("splats draw", &[sb(0, vf, true), sb(2, vf, true), sb(6, vf, true)]);
        let l_wbcomp = layout("splats wbcomp", &[tx(0, S::FRAGMENT, wgpu::TextureViewDimension::D2, false), tx(1, S::FRAGMENT, wgpu::TextureViewDimension::D2, false)]);
        let l_accum = layout("splats accum", &[tx(0, S::COMPUTE, wgpu::TextureViewDimension::D2, false), sb(1, S::COMPUTE, false), ub(2, S::COMPUTE)]);
        let l_accout = layout("splats accout", &[sb(1, S::FRAGMENT, true), ub(2, S::FRAGMENT)]);
        let l_empty = layout("splats empty", &[]);

        let a = world.atlases;
        fn be(binding: u32, b: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry { binding, resource: b.as_entire_binding() }
        }
        fn bt(binding: u32, v: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) }
        }
        let group = |label: &str, l: &wgpu::BindGroupLayout, entries: &[wgpu::BindGroupEntry]| d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout: l, entries });
        let hdr_view = &ctx.targets.hdr_view;
        let binds = Binds {
            g0: group(
                "splats 0",
                &l0,
                &[
                    be(0, &ctx.frame_buffer),
                    be(1, &params),
                    be(2, &variants),
                    be(3, &surfels),
                    be(4, &inst),
                    bt(5, &a.albedo),
                    bt(6, &a.normal),
                    bt(7, &a.depth),
                    bt(8, &a.vis),
                    wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::Sampler(&a.sampler) },
                    be(10, &imp_inst),
                ],
            ),
            lod: group("splats lod", &l_lod, &[be(0, &items), be(1, &counters), be(2, &inst_n), be(7, &tiny)]),
            args: group("splats args", &l_args, &[be(1, &counters), be(3, &args)]),
            rast: group("splats rast", &l_rast, &[be(0, &items), be(1, &counters), be(2, &inst_n), be(4, &zbuf), be(5, &ids), be(7, &tiny)]),
            resolve: group("splats resolve", &l_resolve, &[be(0, &items), be(2, &inst_n), be(4, &zbuf), be(5, &ids), be(7, &tiny)]),
            draw: group("splats draw", &l_draw, &[be(0, &items), be(2, &inst_n), be(6, &sorted)]),
            wbcomp: group("splats wbcomp", &l_wbcomp, &[bt(0, &wb_accum), bt(1, &wb_reveal)]),
            accum: group("splats accum", &l_accum, &[bt(0, hdr_view), be(1, &acc), be(2, &accp)]),
            accout: group("splats accout", &l_accout, &[be(1, &acc), be(2, &accp)]),
            empty: group("splats empty", &l_empty, &[]),
        };

        // ---- pipelines
        let common = include_str!("ts_splats_common.wgsl");
        let section = |src: &str, name: &str| -> String {
            let mut out = String::from(common);
            let mut on = false;
            for line in src.lines() {
                if let Some(n) = line.strip_prefix("//## ") {
                    on = n.trim() == name;
                } else if on {
                    out.push_str(line);
                    out.push('\n');
                }
            }
            out
        };
        let main_src = include_str!("ts_splats.wgsl");
        let imp_src = include_str!("ts_splats_imp.wgsl");
        let pl = |l1: &wgpu::BindGroupLayout| d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&l0), Some(l1)], immediate_size: 0 });
        let compute = |src: &str, name: &str, entry: &str, l1: &wgpu::BindGroupLayout| {
            let m = ctx.shader(&format!("splats {name}"), &section(src, name));
            d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(entry), layout: Some(&pl(l1)), module: &m, entry_point: Some(entry), compilation_options: Default::default(), cache: None })
        };
        let depth_state = |compare: wgpu::CompareFunction, write: bool| wgpu::DepthStencilState { format: DEPTH_FORMAT, depth_write_enabled: Some(write), depth_compare: Some(compare), stencil: Default::default(), bias: Default::default() };
        let premult = wgpu::BlendState { color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add }, alpha: wgpu::BlendComponent::OVER };
        let over = wgpu::BlendState::ALPHA_BLENDING;
        let add = wgpu::BlendState { color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add }, alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add } };
        let reveal = wgpu::BlendState { color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrc, operation: wgpu::BlendOperation::Add }, alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrc, operation: wgpu::BlendOperation::Add } };
        struct R<'a> {
            src: &'a str,
            name: &'a str,
            vs: &'a str,
            fs: &'a str,
            topo: wgpu::PrimitiveTopology,
            depth: Option<wgpu::DepthStencilState>,
            targets: Vec<Option<wgpu::ColorTargetState>>,
        }
        let render = |r: R, l1: &wgpu::BindGroupLayout| {
            let m = ctx.shader(&format!("splats {}", r.name), &section(r.src, r.name));
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(r.fs),
                layout: Some(&pl(l1)),
                vertex: wgpu::VertexState { module: &m, entry_point: Some(r.vs), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState { topology: r.topo, cull_mode: None, ..Default::default() },
                depth_stencil: r.depth,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &m, entry_point: Some(r.fs), compilation_options: Default::default(), targets: &r.targets }),
                multiview_mask: None,
                cache: None,
            })
        };
        let hdr = |blend: Option<wgpu::BlendState>| vec![Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend, write_mask: wgpu::ColorWrites::ALL })];
        use wgpu::CompareFunction as C;
        use wgpu::PrimitiveTopology as T;
        let draw = |fs: &str, topo: T, depth: Option<wgpu::DepthStencilState>, targets: Vec<Option<wgpu::ColorTargetState>>, vs: &str| render(R { src: main_src, name: "draw", vs, fs, topo, depth, targets }, &l_draw);
        let pipes = Pipes {
            lod: compute(main_src, "lod", "lod", &l_lod),
            args: compute(main_src, "args", "args_main", &l_args),
            depth: compute(main_src, "rast", "depth", &l_rast),
            ident: compute(main_src, "rast", "ident", &l_rast),
            depth_tiny: compute(main_src, "rast", "depth_tiny", &l_rast),
            ident_tiny: compute(main_src, "rast", "ident_tiny", &l_rast),
            resolve: render(R { src: main_src, name: "resolve", vs: "vs_full", fs: "fs_resolve", topo: T::TriangleList, depth: Some(depth_state(C::Always, true)), targets: hdr(None) }, &l_resolve),
            quad: draw("fs_disc", T::TriangleStrip, Some(depth_state(C::Greater, true)), hdr(None), "vs_items"),
            point: draw("fs_point", T::PointList, Some(depth_state(C::Greater, true)), hdr(None), "vs_items"),
            gauss: draw("fs_gauss", T::TriangleStrip, Some(depth_state(C::Greater, true)), hdr(None), "vs_items"),
            wb: draw(
                "fs_wb",
                T::TriangleStrip,
                Some(depth_state(C::Greater, false)),
                vec![
                    Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::Rgba16Float, blend: Some(add), write_mask: wgpu::ColorWrites::ALL }),
                    Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::R16Float, blend: Some(reveal), write_mask: wgpu::ColorWrites::ALL }),
                ],
                "vs_items",
            ),
            wbcomp: render(R { src: main_src, name: "wbcomp", vs: "vs_full", fs: "fs_wbcomp", topo: T::TriangleList, depth: None, targets: hdr(Some(over)) }, &l_wbcomp),
            sort: draw("fs_sort", T::TriangleStrip, Some(depth_state(C::Greater, false)), hdr(Some(premult)), "vs_sorted"),
            imp: render(R { src: imp_src, name: "imp", vs: "vs_imp", fs: "fs_imp", topo: T::TriangleList, depth: Some(depth_state(C::Greater, true)), targets: hdr(None) }, &l_empty),
            accum: compute(imp_src, "accum", "accum", &l_accum),
            accout: render(R { src: imp_src, name: "accout", vs: "vs_full", fs: "fs_accout", topo: T::TriangleList, depth: None, targets: hdr(None) }, &l_accout),
        };

        // the union rule's area per frame: x = F / C with -x ln(1 - 1/x) = (A / 2) / C
        let (fh, _) = variant_frame[species as usize];
        let frame_area = 4.0 * fh[0] * fh[1];
        let union_area: Vec<f32> = file
            .cover
            .iter()
            .map(|&phi| {
                let c = (phi * frame_area).max(1e-6);
                let r = (0.5 * file.area / c).max(1.0001);
                let h = |x: f64| -x * (1.0 - 1.0 / x).ln();
                let (mut lo, mut hi) = (1.0f64 + 1e-9, 1e9f64);
                for _ in 0..200 {
                    let mid = (lo * hi).sqrt();
                    if h(mid) > r as f64 { lo = mid } else { hi = mid }
                }
                (lo as f32 * c / frame_area).max(phi)
            })
            .collect();
        let debug = url_param("debug").and_then(|v| v.parse().ok()).unwrap_or(0);
        Splats {
            cfg,
            cfg_text,
            pipes,
            binds,
            params,
            inst,
            imp_inst,
            counters,
            args,
            zbuf,
            ids,
            sorted,
            accp,
            wb_accum,
            wb_reveal,
            readback,
            reading: Rc::new(Cell::new(false)),
            last: Rc::new(Cell::new([0; 8])),
            n_splat,
            n_others,
            n_imp_species,
            file,
            positions,
            variant_frame,
            debug,
            acc_frames: 0,
            sorted_count: 0,
            solo_base: Vec::new(),
            union_area,
            has_rand,
        }
    }

    /// The five trees of the solo layout, placed for this camera.
    fn solo_plants(&self, frame: &FrameInfo) -> Vec<SplatInst> {
        let (half, centre) = self.variant_frame[self.cfg.species as usize];
        let seed = 1234u32;
        let data = self.cfg.species | seed << 8;
        let yaw = 0.3f32;
        let rot = glam::Mat3::from_rotation_y(yaw);
        SOLO_PX
            .iter()
            .zip(SOLO_X)
            .map(|(&hpx, sx)| {
                let dist = 2.0 * half[1] / (hpx * frame.pixel_angle);
                let ndc = glam::Vec2::new(sx * 2.0 - 1.0, 1.0 - SOLO_Y * 2.0);
                let dir = (frame.fwd + frame.right * ndc.x * frame.tan_half_fov * frame.aspect + frame.up * ndc.y * frame.tan_half_fov).normalize();
                let c = frame.cam.pos + dir * dist;
                let pos = c - rot * centre;
                SplatInst { pos: pos.to_array(), scale: 1.0, yaw, data }
            })
            .collect()
    }

    /// How many points the GPU's lod pass gives a plant (for the CPU sort).
    fn count_for(&self, frame: &FrameInfo, p: &SplatInst) -> u32 {
        if self.cfg.n > 0 {
            return self.cfg.n.clamp(self.cfg.nmin.max(1), self.file.count);
        }
        let (half, centre) = self.variant_frame[self.cfg.species as usize];
        let c = Vec3::from(p.pos) + glam::Mat3::from_rotation_y(p.yaw) * (centre * p.scale);
        let dist = (c - frame.cam.pos).length().max(0.01);
        let k = p.scale / (dist * frame.pixel_angle);
        ((self.cfg.k * 2.0 * half[0] * k * 2.0 * half[1] * k).ceil() as u32).clamp(self.cfg.nmin.max(1), self.file.count)
    }

    fn write_params(&self, ctx: &Ctx, frame: &FrameInfo, n_inst: u32) {
        let c = &self.cfg;
        let mut cover = [[0f32; 4]; 72];
        for (i, v) in self.file.cover.iter().take(144).enumerate() {
            cover[i / 2][(i % 2) * 2] = *v;
            cover[i / 2][(i % 2) * 2 + 1] = self.union_area[i];
        }
        let p = Params {
            a: [c.mode, n_inst, self.file.count, c.species],
            b: [c.k, c.area, c.rule as f32, if c.orient { 1.0 } else { 0.0 }],
            c: [c.shade, c.n, c.nmin, c.mask as u32],
            d: [c.opacity, c.rmax, self.file.area, ITEM_CAP as f32],
            lo: [self.file.lo.x, self.file.lo.y, self.file.lo.z, if c.file == "rand" && self.has_rand { self.file.count as f32 } else { 0.0 }],
            hi: [self.file.hi.x, self.file.hi.y, self.file.hi.z, 0.0],
            e: [c.seed, c.tiny, TINY_CAP, 0],
            planes: frame.planes.map(|p| p.to_array()),
            cover,
        };
        ctx.queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&p));
    }

    /// The sorted reference: every point of the solo plants, farthest first.
    fn sort_points(&mut self, ctx: &Ctx, frame: &FrameInfo, plants: &[SplatInst]) {
        let mut keyed: Vec<(f32, u32)> = Vec::new();
        for (i, p) in plants.iter().enumerate() {
            let n = self.count_for(frame, p);
            let rot = glam::Mat3::from_rotation_y(p.yaw);
            let pos = Vec3::from(p.pos);
            for j in 0..n {
                let w = pos + rot * (self.positions[j as usize] * p.scale) - frame.cam.pos;
                keyed.push((w.dot(frame.fwd), (i as u32) << 21 | j));
            }
        }
        keyed.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let list: Vec<u32> = keyed.iter().map(|k| k.1).collect();
        ctx.queue.write_buffer(&self.sorted, 0, bytemuck::cast_slice(&list));
        self.sorted_count = list.len() as u32;
    }
}

impl Technique for Splats {
    fn render(&mut self, ctx: &Ctx, world: &World, frame: &FrameInfo, enc: &mut wgpu::CommandEncoder) {
        // ---- a page may change the experiment while it runs
        if let Some(text) = runtime_config() {
            if text != self.cfg_text {
                self.cfg = Config::parse(&text);
                self.cfg_text = text;
                self.acc_frames = 0;
            }
        }
        let cfg = self.cfg.clone();
        let restart = frame.still == 0 || self.acc_frames == 0;

        // ---- a sub-pixel offset per still frame: written into the Frame block, which the
        // harness's own sky and terrain (already recorded in this encoder) read as well
        if cfg.jit && frame.still > 0 {
            let j = glam::Vec2::new(halton(frame.still % 64 + 1, 2) - 0.5, halton(frame.still % 64 + 1, 3) - 0.5);
            let (w, h) = (ctx.targets.width as f32, ctx.targets.height as f32);
            let t = Mat4::from_translation(Vec3::new(j.x * 2.0 / w, j.y * 2.0 / h, 0.0));
            let mut f = *frame;
            f.view_proj_rel = t * frame.view_proj_rel;
            let u = FrameUniform::new(&f, &ctx.light, ctx.targets.width, ctx.targets.height, world.scene.forest_radius, world.terrain.half, world.scene.plant_count() as u32, self.debug);
            ctx.queue.write_buffer(&ctx.frame_buffer, 0, bytemuck::bytes_of(&u));
        }

        // ---- which plants
        let (n_splat, imp_range) = if cfg.solo {
            let plants = self.solo_plants(frame);
            ctx.queue.write_buffer(&self.inst, 0, bytemuck::cast_slice(&plants));
            let imp: Vec<ImpInst> = plants.iter().map(|s| ImpInst { pos: s.pos, scale: s.scale, yaw: s.yaw, up: [0.0, 0.0], data: s.data }).collect();
            ctx.queue.write_buffer(&self.imp_inst, self.n_others as u64 * 32, bytemuck::cast_slice(&imp));
            if cfg.mode == M_SORT {
                self.sort_points(ctx, frame, &plants);
            }
            self.solo_base = plants;
            let n = SOLO_PX.len() as u32;
            (n, if cfg.mode == M_IMP { self.n_others..self.n_others + n } else { 0..0 })
        } else {
            let start = if cfg.others { 0 } else { self.n_others };
            let end = if cfg.mode == M_IMP { self.n_others + self.n_imp_species } else if cfg.others { self.n_others } else { start };
            (self.n_splat, start..end)
        };
        self.write_params(ctx, frame, n_splat);

        if cfg.black || cfg.mask {
            let _ = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("splats clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &ctx.targets.hdr_view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: if cfg.solo {
                    Some(wgpu::RenderPassDepthStencilAttachment { view: &ctx.targets.depth_view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }), stencil_ops: None })
                } else {
                    None
                },
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }

        // ---- impostors
        if !imp_range.is_empty() {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("splats impostors"),
                color_attachments: &[Some(ctx.hdr_attachment())],
                depth_stencil_attachment: Some(ctx.depth_attachment()),
                timestamp_writes: ctx.timer.render("impostors"),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipes.imp);
            pass.set_bind_group(0, &self.binds.g0, &[]);
            pass.set_bind_group(1, &self.binds.empty, &[]);
            pass.draw(0..36, imp_range.clone());
        }

        // ---- splats
        if cfg.mode != M_IMP && n_splat > 0 {
            enc.clear_buffer(&self.counters, 0, None);
            {
                let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("splats lod"), timestamp_writes: ctx.timer.compute("splat lod") });
                pass.set_pipeline(&self.pipes.lod);
                pass.set_bind_group(0, &self.binds.g0, &[]);
                pass.set_bind_group(1, &self.binds.lod, &[]);
                let groups = n_splat.div_ceil(64);
                pass.dispatch_workgroups(groups.min(65535), groups.div_ceil(65535), 1);
                pass.set_pipeline(&self.pipes.args);
                pass.set_bind_group(1, &self.binds.args, &[]);
                pass.dispatch_workgroups(1, 1, 1);
            }
            if cfg.mode == M_CS {
                let (w, h) = (ctx.targets.width, ctx.targets.height);
                enc.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo { texture: &ctx.targets.depth, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::DepthOnly },
                    wgpu::TexelCopyBufferInfo { buffer: &self.zbuf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) } },
                    wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                );
                enc.clear_buffer(&self.ids, 0, None);
                {
                    let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("splats depth"), timestamp_writes: ctx.timer.compute("splat depth") });
                    pass.set_pipeline(&self.pipes.depth);
                    pass.set_bind_group(0, &self.binds.g0, &[]);
                    pass.set_bind_group(1, &self.binds.rast, &[]);
                    pass.dispatch_workgroups_indirect(&self.args, 0);
                    pass.set_pipeline(&self.pipes.depth_tiny);
                    pass.dispatch_workgroups_indirect(&self.args, 32);
                }
                {
                    let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("splats ident"), timestamp_writes: ctx.timer.compute("splat ident") });
                    pass.set_pipeline(&self.pipes.ident);
                    pass.set_bind_group(0, &self.binds.g0, &[]);
                    pass.set_bind_group(1, &self.binds.rast, &[]);
                    pass.dispatch_workgroups_indirect(&self.args, 0);
                    pass.set_pipeline(&self.pipes.ident_tiny);
                    pass.dispatch_workgroups_indirect(&self.args, 32);
                }
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("splats resolve"),
                    color_attachments: &[Some(ctx.hdr_attachment())],
                    depth_stencil_attachment: Some(ctx.depth_attachment()),
                    timestamp_writes: ctx.timer.render("splat resolve"),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.pipes.resolve);
                pass.set_bind_group(0, &self.binds.g0, &[]);
                pass.set_bind_group(1, &self.binds.resolve, &[]);
                pass.draw(0..3, 0..1);
            } else if cfg.mode == M_WB {
                {
                    let clear = |v| wgpu::RenderPassColorAttachment { view: v, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } };
                    let mut r = clear(&self.wb_reveal);
                    r.ops.load = wgpu::LoadOp::Clear(wgpu::Color::WHITE);
                    let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("splats wb"),
                        color_attachments: &[Some(clear(&self.wb_accum)), Some(r)],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &ctx.targets.depth_view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }), stencil_ops: None }),
                        timestamp_writes: ctx.timer.render("splat draw"),
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    pass.set_pipeline(&self.pipes.wb);
                    pass.set_bind_group(0, &self.binds.g0, &[]);
                    pass.set_bind_group(1, &self.binds.draw, &[]);
                    pass.draw_indirect(&self.args, 16);
                }
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("splats wb composite"),
                    color_attachments: &[Some(ctx.hdr_attachment())],
                    depth_stencil_attachment: None,
                    timestamp_writes: ctx.timer.render("splat composite"),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.pipes.wbcomp);
                pass.set_bind_group(0, &self.binds.g0, &[]);
                pass.set_bind_group(1, &self.binds.wbcomp, &[]);
                pass.draw(0..3, 0..1);
            } else {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("splats draw"),
                    color_attachments: &[Some(ctx.hdr_attachment())],
                    depth_stencil_attachment: Some(ctx.depth_attachment()),
                    timestamp_writes: ctx.timer.render("splat draw"),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, &self.binds.g0, &[]);
                pass.set_bind_group(1, &self.binds.draw, &[]);
                if cfg.mode == M_SORT {
                    pass.set_pipeline(&self.pipes.sort);
                    pass.draw(0..4, 0..self.sorted_count);
                } else {
                    pass.set_pipeline(match cfg.mode {
                        M_PT => &self.pipes.point,
                        M_STO | M_HASH => &self.pipes.gauss,
                        _ => &self.pipes.quad,
                    });
                    pass.draw_indirect(&self.args, 16);
                }
            }
        }

        // ---- the still camera's mean
        if cfg.acc && !cfg.mask {
            self.acc_frames = if restart { 1 } else { self.acc_frames + 1 };
            ctx.queue.write_buffer(&self.accp, 0, bytemuck::cast_slice(&[restart as u32, self.acc_frames, 0, 0]));
            {
                let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("splats accum"), timestamp_writes: ctx.timer.compute("accumulate") });
                pass.set_pipeline(&self.pipes.accum);
                pass.set_bind_group(0, &self.binds.g0, &[]);
                pass.set_bind_group(1, &self.binds.accum, &[]);
                pass.dispatch_workgroups(ctx.targets.width.div_ceil(8), ctx.targets.height.div_ceil(8), 1);
            }
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("splats accout"),
                color_attachments: &[Some(ctx.hdr_attachment())],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipes.accout);
            pass.set_bind_group(0, &self.binds.g0, &[]);
            pass.set_bind_group(1, &self.binds.accout, &[]);
            pass.draw(0..3, 0..1);
        } else {
            self.acc_frames = 0;
        }

        // ---- the counters, a frame or two late
        if !self.reading.get() && cfg.mode != M_IMP {
            enc.copy_buffer_to_buffer(&self.counters, 0, &self.readback, 0, 32);
            self.reading.set(true);
            let (rb, reading, last) = (self.readback.clone(), self.reading.clone(), self.last.clone());
            // (mapped after this frame's submit: the harness submits when render returns)
            wasm_bindgen_futures::spawn_local(async move {
                let rb2 = rb.clone();
                rb.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    if r.is_ok() {
                        if let Ok(data) = rb2.slice(..).get_mapped_range() {
                            let v: Vec<u32> = data.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
                            last.set(v.try_into().unwrap_or([0; 8]));
                        }
                        rb2.unmap();
                    }
                    reading.set(false);
                });
            });
        }
    }

    fn stats(&self) -> Vec<(String, f64)> {
        let c = self.last.get();
        vec![
            ("splat plants".into(), self.n_splat as f64),
            ("impostor plants".into(), self.n_others as f64),
            ("surfels per species".into(), self.file.count as f64),
            ("surfel file megabytes".into(), (self.file.count as f64 * 16.0 + 96.0) / 1e6),
            ("point items".into(), c[0] as f64),
            ("points drawn".into(), c[1] as f64),
            ("plants over the item capacity".into(), c[2] as f64),
            ("footprints clamped".into(), c[3] as f64),
        ]
    }
}

