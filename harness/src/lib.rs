//! Browser WebGPU benchmark harness for the forest experiments (web/README.md).
//!
//! The page (www/main.js) fetches a pack, hands its files to a [`Harness`], names a technique
//! and then asks for frames from given cameras; the harness draws sky and terrain, lets the
//! technique draw the plants, tonemaps to the canvas, and times the frame on the CPU and, with
//! timestamp queries, on the GPU.

pub mod atlas;
pub mod env;
pub mod gpu;
pub mod pack;
pub mod techniques;

use gpu::{Camera, Ctx, FrameInfo, FrameUniform, Light, Targets, Timer};
use wasm_bindgen::prelude::*;

/// WebGPU errors nobody caught (a shader that does not compile, a draw that fails validation):
/// kept for the page, which stops a benchmark on the first one.
static ERRORS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The browser has one thread: what a callback holds never leaves it.
struct OneThread<T>(T);
unsafe impl<T> Send for OneThread<T> {}

/// The WebGPU errors since the last call, one per line (empty: none).
#[wasm_bindgen]
pub fn take_errors() -> String {
    ERRORS.lock().map(|mut e| e.drain(..).collect::<Vec<_>>().join("
")).unwrap_or_default()
}

/// Decode one brotli stream: a part of a file of the site's compressed pack
/// (`tools/build_site.py`). Lossless: what comes out is the pack file's own bytes.
#[wasm_bindgen]
pub fn unbrotli(bytes: &[u8], raw_size: usize) -> Result<Vec<u8>, JsValue> {
    let mut out = Vec::with_capacity(raw_size);
    std::io::copy(&mut brotli_decompressor::Decompressor::new(bytes, 1 << 16), &mut out).map_err(js_err)?;
    if out.len() != raw_size {
        return Err(js_err(format!("a brotli part decoded to {} bytes, not {raw_size}", out.len())));
    }
    Ok(out)
}

fn js_err(e: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}

fn json_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

#[wasm_bindgen]
pub struct Harness {
    ctx: Ctx,
    surface: wgpu::Surface<'static>,
    adapter_info: String,
    present: env::Present,
    variants: Vec<pack::Variant>,
    atlases: Option<atlas::AtlasSet>,
    atlas_files: Vec<Vec<u8>>,
    keep_atlas_files: bool,
    terrain: Option<pack::Terrain>,
    scene: Option<pack::Scene>,
    environment: Option<env::Environment>,
    technique: Option<(&'static techniques::Entry, Box<dyn techniques::Technique>)>,
    frame_index: u32,
    still: u32,
    last: Option<FrameInfo>,
    debug: u32,
}

/// The techniques built into this harness: a JSON list of { name, about }.
#[wasm_bindgen]
pub fn technique_list() -> String {
    let items: Vec<String> = techniques::all().iter().map(|e| format!("{{\"name\":{},\"about\":{}}}", json_str(e.name), json_str(e.about))).collect();
    format!("[{}]", items.join(","))
}

#[wasm_bindgen]
impl Harness {
    /// Set WebGPU up on `canvas` (its width and height are the picture's size).
    pub async fn create(canvas: web_sys::HtmlCanvasElement, fov_y_deg: f32) -> Result<Harness, JsValue> {
        console_error_panic_hook::set_once();
        let (width, height) = (canvas.width(), canvas.height());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas)).map_err(js_err)?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, compatible_surface: Some(&surface), ..Default::default() })
            .await
            .map_err(js_err)?;
        let info = adapter.get_info();
        let have = adapter.features();
        if !have.contains(wgpu::Features::TEXTURE_COMPRESSION_BC) {
            return Err(js_err("this adapter has no BC texture compression: the impostor atlases are BC3 / BC5"));
        }
        let mut features = wgpu::Features::TEXTURE_COMPRESSION_BC;
        // whatever else the adapter has that a technique may want
        for f in [
            wgpu::Features::TIMESTAMP_QUERY,
            wgpu::Features::INDIRECT_FIRST_INSTANCE,
            wgpu::Features::FLOAT32_FILTERABLE,
            wgpu::Features::DEPTH32FLOAT_STENCIL8,
            wgpu::Features::RG11B10UFLOAT_RENDERABLE,
            wgpu::Features::BGRA8UNORM_STORAGE,
            wgpu::Features::DEPTH_CLIP_CONTROL,
            wgpu::Features::SHADER_F16,
        ] {
            if have.contains(f) {
                features |= f;
            }
        }
        // the adapter's own limits: the 16 million tree scene needs buffers far over the defaults
        let limits = adapter.limits();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor { label: Some("harness"), required_features: features, required_limits: limits.clone(), ..Default::default() })
            .await
            .map_err(js_err)?;
        device.on_uncaptured_error(std::sync::Arc::new(|e: wgpu::Error| {
            web_sys::console::error_1(&JsValue::from_str(&e.to_string()));
            if let Ok(mut list) = ERRORS.lock() {
                if list.len() < 20 {
                    list.push(e.to_string());
                }
            }
        }));
        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).or(caps.formats.first().copied()).ok_or_else(|| js_err("the canvas has no surface format"))?;
        let mut config = surface.get_default_config(&adapter, width, height).ok_or_else(|| js_err("the canvas cannot be configured"))?;
        config.format = format;
        config.view_formats = vec![];
        surface.configure(&device, &config);

        let frame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: std::mem::size_of::<FrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let timer = Timer::new(&device, features.contains(wgpu::Features::TIMESTAMP_QUERY));
        let ctx = Ctx {
            targets: Targets::new(&device, width, height),
            device,
            queue,
            features,
            limits: limits.clone(),
            frame_buffer,
            timer,
            light: Light::new(35.0, 38.0, 4.6, 2.2, 1.0),
            fov_y_deg,
        };
        let present = env::Present::new(&ctx, format);
        let adapter_info = format!(
            "{{\"vendor\":{},\"device\":{},\"name\":{},\"driver\":{},\"backend\":{},\"timestamp_query\":{},\"surface_format\":{},\"max_buffer_size\":{},\"max_texture_dimension_2d\":{},\"max_storage_buffer_binding_size\":{}}}",
            info.vendor,
            info.device,
            json_str(&info.name),
            json_str(&info.driver_info),
            json_str(&format!("{:?}", info.backend)),
            ctx.timer.enabled(),
            json_str(&format!("{format:?}")),
            limits.max_buffer_size,
            limits.max_texture_dimension_2d,
            limits.max_storage_buffer_binding_size
        );
        Ok(Harness {
            ctx,
            surface,
            adapter_info,
            present,
            variants: Vec::new(),
            atlases: None,
            atlas_files: Vec::new(),
            keep_atlas_files: false,
            terrain: None,
            scene: None,
            environment: None,
            technique: None,
            frame_index: 0,
            still: 0,
            last: None,
            debug: 0,
        })
    }

    /// The adapter and its limits, as JSON.
    pub fn adapter_info(&self) -> String {
        self.adapter_info.clone()
    }

    /// The pack's light (pack.json "light").
    pub fn set_light(&mut self, sun_azimuth_deg: f32, sun_elevation_deg: f32, sun_intensity: f32, exposure: f32, haze: f32) {
        self.ctx.light = Light::new(sun_azimuth_deg, sun_elevation_deg, sun_intensity, exposure, haze);
    }

    /// A debug view (common.wgsl debug_view; the desktop's `--debug N`): 0 = the picture.
    pub fn set_debug(&mut self, mode: u32) {
        self.debug = mode;
    }

    /// plants.bin. `technique` decides how the atlases are kept (its `Entry`).
    pub fn load_plants(&mut self, bytes: &[u8], technique: &str) -> Result<u32, JsValue> {
        let entry = techniques::find(technique).ok_or_else(|| js_err(format!("no technique named {technique}")))?;
        self.variants = pack::parse_plants(bytes).map_err(js_err)?;
        self.atlases = Some(atlas::AtlasSet::new(&self.ctx, &self.variants, entry.atlas_skip_levels));
        self.keep_atlas_files = entry.keep_atlas_files;
        self.atlas_files = vec![Vec::new(); if entry.keep_atlas_files { self.variants.len() } else { 0 }];
        Ok(self.variants.len() as u32)
    }

    /// One variant's atlas file.
    pub fn load_atlas(&mut self, variant: u32, bytes: Vec<u8>) -> Result<(), JsValue> {
        let set = self.atlases.as_ref().ok_or_else(|| js_err("load the plants first"))?;
        set.upload(&self.ctx, variant as usize, &bytes).map_err(js_err)?;
        if self.keep_atlas_files {
            self.atlas_files[variant as usize] = bytes;
        }
        Ok(())
    }

    pub fn load_terrain(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        self.terrain = Some(pack::Terrain::parse(bytes).map_err(js_err)?);
        Ok(())
    }

    /// A scene file; returns its plant count.
    pub fn load_scene(&mut self, bytes: Vec<u8>) -> Result<u32, JsValue> {
        let scene = pack::Scene::parse(bytes).map_err(js_err)?;
        let n = scene.plant_count() as u32;
        self.scene = Some(scene);
        Ok(n)
    }

    /// Trees (plants of kind tree) and all plants of the loaded scene.
    pub fn scene_counts(&self) -> Vec<u32> {
        self.scene.as_ref().map_or(vec![0, 0], |s| vec![s.trees as u32, s.plant_count() as u32])
    }

    /// Build the environment and the technique. Everything must be loaded.
    pub fn start(&mut self, technique: &str) -> Result<(), JsValue> {
        let entry = techniques::find(technique).ok_or_else(|| js_err(format!("no technique named {technique}")))?;
        let (Some(terrain), Some(scene), Some(atlases)) = (self.terrain.as_ref(), self.scene.as_ref(), self.atlases.as_ref()) else {
            return Err(js_err("load the plants, the terrain and a scene first"));
        };
        self.environment = Some(env::Environment::new(&self.ctx, terrain, scene));
        let world = techniques::World { variants: &self.variants, terrain, scene, atlases, atlas_files: &self.atlas_files };
        self.technique = Some((entry, (entry.create)(&self.ctx, &world)));
        self.frame_index = 0;
        self.still = 0;
        self.last = None;
        Ok(())
    }

    /// Height of the ground (or the water) at (x, z): for a camera that walks.
    pub fn surface_at(&self, x: f32, z: f32) -> f32 {
        self.terrain.as_ref().map_or(0.0, |t| t.surface_at(x, z))
    }

    /// Draw one frame from the camera at (x, y, z), yaw and pitch in degrees. Returns the CPU
    /// time spent in this call (ms).
    pub fn frame(&mut self, x: f32, y: f32, z: f32, yaw: f32, pitch: f32) -> Result<f64, JsValue> {
        let t0 = now();
        let (Some(terrain), Some(scene), Some(atlases)) = (self.terrain.as_ref(), self.scene.as_ref(), self.atlases.as_ref()) else {
            return Err(js_err("not started"));
        };
        let (Some(environment), Some((_, technique))) = (self.environment.as_mut(), self.technique.as_mut()) else {
            return Err(js_err("not started"));
        };
        let cam = Camera { pos: glam::Vec3::new(x, y, z), yaw, pitch };
        self.still = if self.last.as_ref().is_some_and(|l| l.cam == cam) { self.still + 1 } else { 0 };
        let (w, h) = (self.ctx.targets.width, self.ctx.targets.height);
        let info = FrameInfo::new(cam, self.ctx.fov_y_deg, w, h, self.frame_index, self.still, self.last.as_ref());
        let uniform = FrameUniform::new(&info, &self.ctx.light, w, h, scene.forest_radius, terrain.half, scene.plant_count() as u32, self.debug);
        self.ctx.queue.write_buffer(&self.ctx.frame_buffer, 0, bytemuck::bytes_of(&uniform));

        let screen = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            _ => return Err(js_err("the canvas gave no texture to draw to")),
        };
        let screen_view = screen.texture.create_view(&Default::default());
        let mut enc = self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        self.ctx.timer.begin_frame();
        environment.draw(&self.ctx, &info, &mut enc);
        let world = techniques::World { variants: &self.variants, terrain, scene, atlases, atlas_files: &self.atlas_files };
        technique.render(&self.ctx, &world, &info, &mut enc);
        self.present.draw(&self.ctx, &mut enc, &screen_view);
        let pending = self.ctx.timer.resolve(&self.ctx.device, &mut enc);
        self.ctx.queue.submit([enc.finish()]);
        self.ctx.timer.read_back(pending, self.frame_index);
        self.ctx.queue.present(screen);

        self.frame_index += 1;
        self.last = Some(info);
        Ok(now() - t0)
    }

    /// A promise that resolves when the GPU has finished everything submitted so far: the
    /// benchmark waits for it after each frame, so the time from frame to frame is the time the
    /// frame really took (CPU and GPU, nothing queued up behind it).
    pub fn work_done(&self) -> js_sys::Promise {
        js_sys::Promise::new(&mut |resolve, _reject| {
            let resolve = OneThread(resolve);
            self.ctx.queue.on_submitted_work_done(move || {
                let r = resolve;
                let _ = r.0.call0(&JsValue::NULL);
            });
        })
    }

    /// The GPU times that have come back since the last call, flattened: for each frame its
    /// number, its total (ms), then one value per name of `gpu_span_names` (ms, -1 if that pass
    /// did not run in the frame).
    pub fn take_gpu_samples(&mut self) -> Vec<f64> {
        let names = self.gpu_names();
        let mut out = Vec::new();
        for s in self.ctx.timer.samples.borrow_mut().drain(..) {
            out.push(s.frame as f64);
            out.push(s.total_ms);
            for n in &names {
                out.push(s.spans.iter().filter(|x| &x.0 == n).map(|x| x.1).reduce(|a, b| a + b).unwrap_or(-1.0));
            }
        }
        out
    }

    fn gpu_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for s in self.ctx.timer.samples.borrow().iter() {
            for (n, _) in &s.spans {
                if !names.contains(n) {
                    names.push(n.clone());
                }
            }
        }
        names
    }

    /// The timed passes of the samples waiting in `take_gpu_samples`, as a JSON list of names
    /// (call it before taking them).
    pub fn gpu_span_names(&self) -> String {
        format!("[{}]", self.gpu_names().iter().map(|n| json_str(n)).collect::<Vec<_>>().join(","))
    }

    /// Whether GPU times are measured (the `timestamp-query` feature).
    pub fn gpu_timing(&self) -> bool {
        self.ctx.timer.enabled()
    }

    /// The technique's counters and the harness's own, as a JSON object.
    pub fn stats(&self) -> String {
        let mut items: Vec<(String, f64)> = Vec::new();
        if let Some(e) = &self.environment {
            items.push(("terrain triangles drawn".into(), e.drawn_triangles as f64));
        }
        if let Some(a) = &self.atlases {
            items.push(("atlas megabytes".into(), a.bytes() as f64 / 1e6));
        }
        if let Some((_, t)) = &self.technique {
            items.extend(t.stats());
        }
        format!("{{{}}}", items.iter().map(|(k, v)| format!("{}:{}", json_str(k), v)).collect::<Vec<_>>().join(","))
    }

    /// The last frame's picture as it was shown: a promise of the RGBA8 pixels, row by row from
    /// the top, `width * height * 4` bytes.
    pub fn capture(&self) -> js_sys::Promise {
        let (w, h) = (self.ctx.targets.width, self.ctx.targets.height);
        let row = (w * 4).div_ceil(256) * 256;
        let buf = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture"),
            size: row as u64 * h as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = self.ctx.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &self.ctx.targets.ldr, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.ctx.queue.submit([enc.finish()]);
        js_sys::Promise::new(&mut |resolve, reject| {
            let b = buf.clone();
            buf.slice(..).map_async(wgpu::MapMode::Read, move |res| {
                if res.is_err() {
                    let _ = reject.call1(&JsValue::NULL, &JsValue::from_str("capture: the buffer could not be mapped"));
                    return;
                }
                let mut px = vec![0u8; (w * h * 4) as usize];
                {
                    let Ok(data) = b.slice(..).get_mapped_range() else { return };
                    for y in 0..h as usize {
                        px[y * w as usize * 4..(y + 1) * w as usize * 4].copy_from_slice(&data[y * row as usize..y * row as usize + w as usize * 4]);
                    }
                }
                b.unmap();
                let _ = resolve.call1(&JsValue::NULL, &js_sys::Uint8Array::from(&px[..]));
            });
        })
    }
}

fn now() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map_or(0.0, |p| p.now())
}
