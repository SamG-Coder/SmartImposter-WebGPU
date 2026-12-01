//! A temporal anti-aliasing and accumulation pass any technique can use: sub-pixel jitter,
//! reprojection from the depth buffer and the previous view matrix, a history clip, and, for a
//! camera that stands still, the plain running average of its frames. It works at the picture's
//! own resolution: nothing is rendered smaller and scaled up.
//!
//! It needs nothing from the harness that is not already there, so no shared file changed:
//!
//! ```ignore
//! use super::t5_near::temporal::Temporal;          // (from another technique's file)
//! let mut temporal = Temporal::new(ctx);           // once
//! // every frame, in Technique::render:
//! temporal.begin(ctx, frame);                      // before recording any pass
//! // ... draw into ctx.targets.hdr_view and ctx.targets.depth_view as usual ...
//! temporal.resolve(ctx, frame, enc);               // last: leaves the result in the HDR target
//! ```
//!
//! `begin` moves the whole picture by a fraction of a pixel: it rewrites the view-projection
//! matrix of the harness's `Frame` uniform block with the jitter in it. The harness has by then
//! recorded its sky and terrain pass, but nothing has been submitted, and a buffer write lands
//! before the frame's commands run: so the terrain, the technique and everything else that reads
//! `frame.view_proj` are all drawn with the same offset. (The sky is drawn from `cam_fwd`, not
//! from the matrix, and is not jittered: it has no edges of its own but the sun's disc.)
//! `FrameInfo`'s matrices on the CPU stay unjittered, which is what culling wants.
//!
//! Stochastic techniques should take their random numbers from the frame number
//! (`frame.counters.x`) so each frame is a new sample; this pass averages them.
//!
//! What it guarantees (measured: web/RESULTS-near.md, "the temporal pass"): once the camera has
//! stood still for `fade_frames` frames the picture is the plain, unweighted average of every
//! frame drawn since it stopped, held in 32-bit floats: no clip, no reprojection, no history from
//! the move left in it. While the camera moves it is the desktop's TAA (shaders/taa.comp).

use crate::gpu::{Ctx, FrameInfo, HDR_FORMAT};
use bytemuck::{Pod, Zeroable};
use glam::{DMat4, Mat4, Vec2};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    inv_view_proj: [[f32; 4]; 4],
    prev_view_proj: [[f32; 4]; 4],
    cam_delta: [f32; 4],
    params: [f32; 4],
    fade: [f32; 4],
    size: [f32; 4],
}

pub struct Temporal {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    /// this frame's picture as the technique drew it, before the resolve
    pub raw: wgpu::Texture,
    hist: [wgpu::TextureView; 2],
    mean: [wgpu::TextureView; 2],
    binds: [wgpu::BindGroup; 2],
    flip: usize,
    have_history: bool,
    /// off: `begin` and `resolve` do nothing (the picture is the frame as drawn)
    pub enabled: bool,
    /// move the picture by a sub-pixel offset every frame (off: the pass only accumulates)
    pub jitter: bool,
    /// this frame's weight while the camera moves (the desktop's 0.1)
    pub blend: f32,
    /// width of the history clip in standard deviations of the 3 x 3 neighbourhood (the desktop's
    /// 1.25; 0 = no clip: ghosts)
    pub clip: f32,
    /// frames over which a stopped camera's picture goes from the moving history to the average
    pub fade_frames: f32,
}

fn halton(mut i: u32, base: u32) -> f32 {
    let (mut f, mut r) = (1.0f32, 0.0f32);
    while i > 0 {
        f /= base as f32;
        r += f * (i % base) as f32;
        i /= base;
    }
    r
}

impl Temporal {
    pub fn new(ctx: &Ctx) -> Self {
        let d = &ctx.device;
        let (w, h) = (ctx.targets.width, ctx.targets.height);
        let make = |label: &str, format: wgpu::TextureFormat| {
            d.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let raw = make("temporal raw", HDR_FORMAT);
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let hist = [view(&make("temporal history 0", HDR_FORMAT)), view(&make("temporal history 1", HDR_FORMAT))];
        let mean = [view(&make("temporal mean 0", wgpu::TextureFormat::Rgba32Float)), view(&make("temporal mean 1", wgpu::TextureFormat::Rgba32Float))];
        let uniform = d.create_buffer(&wgpu::BufferDescriptor { label: Some("temporal"), size: std::mem::size_of::<Uniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let tex = |binding: u32, sample_type: wgpu::TextureSampleType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let unfiltered = wgpu::TextureSampleType::Float { filterable: false };
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("temporal"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                tex(1, unfiltered),
                tex(2, wgpu::TextureSampleType::Depth),
                tex(3, unfiltered),
                tex(4, unfiltered),
            ],
        });
        let raw_view = view(&raw);
        let bind = |k: usize| {
            d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("temporal"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&raw_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&ctx.targets.depth_view) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&hist[k]) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&mean[k]) },
                ],
            })
        };
        let binds = [bind(0), bind(1)];
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("temporal"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("temporal"), source: wgpu::ShaderSource::Wgsl(include_str!("temporal.wgsl").into()) });
        let target = |format| Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL });
        let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("temporal"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[target(HDR_FORMAT), target(HDR_FORMAT), target(wgpu::TextureFormat::Rgba32Float)],
            }),
            multiview_mask: None,
            cache: None,
        });
        Temporal { pipeline, uniform, raw, hist, mean, binds, flip: 0, have_history: false, enabled: true, jitter: true, blend: 0.1, clip: 1.25, fade_frames: 16.0, }
    }

    /// This frame's sub-pixel offset, in pixels (-0.5 .. 0.5). Moving: the desktop's 32 Halton
    /// points. Still: the Halton sequence without end, so the average keeps refining.
    pub fn jitter_of(&self, frame: &FrameInfo) -> Vec2 {
        if !self.enabled || !self.jitter {
            return Vec2::ZERO;
        }
        let i = if frame.still > 0 { frame.still + 33 } else { frame.index % 32 + 1 };
        Vec2::new(halton(i, 2) - 0.5, halton(i, 3) - 0.5)
    }

    /// Call first in `Technique::render`: puts this frame's jitter into the `Frame` block's
    /// view-projection matrix (see the module's notes). Returns the jitter in pixels.
    pub fn begin(&mut self, ctx: &Ctx, frame: &FrameInfo) -> Vec2 {
        let j = self.jitter_of(frame);
        if j != Vec2::ZERO {
            let mut m = frame.view_proj_rel;
            let (ox, oy) = (2.0 * j.x / ctx.targets.width as f32, 2.0 * j.y / ctx.targets.height as f32);
            for c in [&mut m.x_axis, &mut m.y_axis, &mut m.z_axis, &mut m.w_axis] {
                c.x += c.w * ox;
                c.y += c.w * oy;
            }
            ctx.queue.write_buffer(&ctx.frame_buffer, 0, bytemuck::bytes_of(&m.to_cols_array_2d()));
        }
        j
    }

    /// Forget the history (the next frame shows itself alone).
    pub fn reset(&mut self) {
        self.have_history = false;
    }

    /// Call last in `Technique::render`: blends this frame (what is in the HDR target) into the
    /// history and leaves the result in the HDR target for the harness to show.
    pub fn resolve(&mut self, ctx: &Ctx, frame: &FrameInfo, enc: &mut wgpu::CommandEncoder) {
        if !self.enabled {
            return;
        }
        let (w, h) = (ctx.targets.width, ctx.targets.height);
        let inv = DMat4::from_cols_array(&frame.view_proj_rel.to_cols_array().map(|v| v as f64)).inverse();
        let inv = Mat4::from_cols_array(&inv.to_cols_array().map(|v| v as f32));
        let delta = frame.cam.pos - frame.prev_pos;
        let u = Uniform {
            inv_view_proj: inv.to_cols_array_2d(),
            prev_view_proj: frame.prev_view_proj_rel.to_cols_array_2d(),
            cam_delta: [delta.x, delta.y, delta.z, 0.0],
            params: [frame.still as f32, if self.have_history { 0.0 } else { 1.0 }, self.blend, self.clip],
            fade: [1.0 / self.blend.max(1e-3) - 1.0, self.fade_frames.max(1.0), 0.0, 0.0],
            size: [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32],
        };
        ctx.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
        enc.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo { texture: &ctx.targets.hdr, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyTextureInfo { texture: &self.raw, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let next = 1 - self.flip;
        let attach = |view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("temporal"),
                color_attachments: &[attach(&ctx.targets.hdr_view), attach(&self.hist[next]), attach(&self.mean[next])],
                depth_stencil_attachment: None,
                timestamp_writes: ctx.timer.render("temporal"),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.binds[self.flip], &[]);
            pass.draw(0..3, 0..1);
        }
        self.flip = next;
        self.have_history = true;
    }
}
