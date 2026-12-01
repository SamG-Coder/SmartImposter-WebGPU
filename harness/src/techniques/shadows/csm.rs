//! The control: cascaded shadow maps of the impostors, rasterised from the sun (csm.wgsl).

use super::{Opts, Params};
use crate::gpu::{Ctx, FrameInfo};
use crate::techniques::World;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CascadeUniform {
    to_clip: [[f32; 4]; 4],
    info: [f32; 4],
}

pub struct Cascades {
    pub array_view: wgpu::TextureView,
    pub compare: wgpu::Sampler,
    layers: Vec<wgpu::TextureView>,
    uniforms: Vec<wgpu::Buffer>,
    binds: Vec<wgpu::BindGroup>,
    pipeline: wgpu::RenderPipeline,
    size: u32,
    fars: [f32; 4],
    depth_range: f32,
    bias: f32,
}

/// A one-texel map and a comparison sampler, bound when there are no cascades.
pub fn dummy_map(ctx: &Ctx) -> (wgpu::TextureView, wgpu::Sampler) {
    (map(ctx, 1, 1).create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() }), compare_sampler(ctx))
}

fn map(ctx: &Ctx, size: u32, layers: u32) -> wgpu::Texture {
    ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shadow maps"),
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: layers },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

pub fn compare_sampler(ctx: &Ctx) -> wgpu::Sampler {
    ctx.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("shadow map compare"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        compare: Some(wgpu::CompareFunction::GreaterEqual),
        ..Default::default()
    })
}

impl Cascades {
    pub fn new(ctx: &Ctx, opts: &Opts, _instances: &wgpu::Buffer, infos: &wgpu::Buffer, world: &World, layout: wgpu::VertexBufferLayout, facts: &mut Vec<(String, f64)>) -> Self {
        let d = &ctx.device;
        let n = opts.cascades as usize;
        // each cascade reaches five times as far as the one before it
        let mut fars = [0.0f32; 4];
        for (k, f) in fars.iter_mut().enumerate().take(n) {
            *f = opts.csm_far / 5f32.powi((n - 1 - k) as i32);
        }
        let tex = map(ctx, opts.csm_size, n as u32);
        let array_view = tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let layers: Vec<wgpu::TextureView> = (0..n as u32)
            .map(|k| tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: k, array_layer_count: Some(1), ..Default::default() }))
            .collect();
        let uniforms: Vec<wgpu::Buffer> = (0..n).map(|_| ctx.buffer_with("cascade", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&CascadeUniform::zeroed()))).collect();
        let uniform = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let bgl = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow maps"),
            entries: &[
                uniform(0),
                uniform(1),
                uniform(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let binds = uniforms
            .iter()
            .map(|u| {
                d.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("shadow maps"),
                    layout: &bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: ctx.frame_buffer.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: infos.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 2, resource: u.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&world.atlases.depth) },
                        wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&world.atlases.sampler) },
                    ],
                })
            })
            .collect();
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("shadow maps"), bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let module = ctx.shader("shadow maps", include_str!("csm.wgsl"));
        let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow maps"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[Some(layout)] },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[] }),
            multiview_mask: None,
            cache: None,
        });
        facts.push(("shadow map cascades".into(), n as f64));
        facts.push(("shadow map size".into(), opts.csm_size as f64));
        facts.push(("shadow map megabytes".into(), (opts.csm_size as f64).powi(2) * 4.0 * n as f64 / 1e6));
        for (k, f) in fars.iter().enumerate().take(n) {
            facts.push((format!("cascade {k} reaches (m)"), *f as f64));
        }
        Cascades { array_view, compare: compare_sampler(ctx), layers, uniforms, binds, pipeline, size: opts.csm_size, fars, depth_range: 2.0 * (opts.csm_far * 1.2 + 2500.0), bias: opts.csm_bias }
    }

    /// Fit each cascade to the camera's view up to its distance and write the matrices.
    pub fn place(&mut self, ctx: &Ctx, frame: &FrameInfo, params: &mut Params) {
        let l = ctx.light.sun_dir;
        let x = Vec3::Y.cross(l).normalize();
        let y = l.cross(x);
        let n = self.layers.len();
        params.csm = [n as f32, self.size as f32, self.bias / self.depth_range, 0.0];
        params.cascade_far = [0.0; 4];
        for k in 0..n {
            let far = self.fars[k];
            // the sphere around the view's corners at that distance, centred on the view's axis
            let k2 = frame.tan_half_fov.powi(2) * (1.0 + frame.aspect.powi(2));
            let along = (far * (1.0 + k2) * 0.5).min(far);
            let r = (along * along).max((far - along).powi(2) + far * far * k2).sqrt();
            let texel = 2.0 * r / self.size as f32;
            // (the centre on whole texels of the map, so a still light does not shimmer)
            let c = frame.cam.pos + frame.fwd * along;
            let snap = |v: f32| (v / texel).round() * texel;
            let c = x * snap(c.dot(x)) + y * snap(c.dot(y)) + l * c.dot(l);
            let rel = c - frame.cam.pos;
            let row = |a: Vec3, s: f32, o: f32| Vec4::new(a.x * s, a.y * s, a.z * s, o - a.dot(rel) * s);
            let m = Mat4::from_cols(row(x, 1.0 / r, 0.0), row(y, 1.0 / r, 0.0), row(l, 1.0 / self.depth_range, 0.5), Vec4::W).transpose();
            params.cascades[k] = m.to_cols_array_2d();
            params.cascade_far[k] = far;
            ctx.queue.write_buffer(&self.uniforms[k], 0, bytemuck::bytes_of(&CascadeUniform { to_clip: m.to_cols_array_2d(), info: [texel, self.depth_range, 0.0, 0.0] }));
        }
    }

    pub fn draw(&self, ctx: &Ctx, enc: &mut wgpu::CommandEncoder, instances: &wgpu::Buffer, count: u32) {
        for (k, layer) in self.layers.iter().enumerate() {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow map"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: layer,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: ctx.timer.render("shadow maps"),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.binds[k], &[]);
            pass.set_vertex_buffer(0, instances.slice(..));
            pass.draw(0..4, 0..count);
        }
    }
}
