//! Technique 0, the baseline: the simplest thing that draws the forest. Every plant of the scene
//! is a camera-facing quad with its octahedral impostor, in one instanced draw: no culling, no
//! LOD, no shadows. It proves the pack and is the floor the experiments have to beat.
//!
//! Also the template for a new technique: copy this file and its .wgsl, change `ENTRY.name`.

use super::{Entry, Technique, World};
use crate::gpu::{Ctx, FrameInfo, HDR_FORMAT};
use crate::pack::variant_of;
use bytemuck::{Pod, Zeroable};

pub const ENTRY: Entry = Entry {
    name: "baseline",
    about: "one instanced draw of camera-facing octahedral impostor quads, no culling",
    atlas_skip_levels: 0,
    keep_atlas_files: false,
    create: |ctx, world| Box::new(Baseline::new(ctx, world)),
};

/// One plant on the GPU, 24 bytes.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    pos: [f32; 3],
    /// yaw in the low 16 bits (a full turn = 65536), scale in the high 16 (4.0 = 65535)
    yaw_scale: u32,
    /// the pack's plant data: variant, tint seed, dryness, look
    data: u32,
    /// the up axis of a plant lying on a slope: x and z, snorm16 (0, 0 = upright)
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
}

const MAX_VARIANTS: usize = 64;

pub struct Baseline {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    instances: wgpu::Buffer,
    count: u32,
}

fn pack_yaw_scale(yaw: f32, scale: f32) -> u32 {
    let turn = (yaw / std::f32::consts::TAU).rem_euclid(1.0);
    let y = ((turn * 65536.0).round() as u32) & 0xFFFF;
    let s = ((scale / 4.0).clamp(0.0, 1.0) * 65535.0).round() as u32;
    y | s << 16
}

impl Baseline {
    fn new(ctx: &Ctx, world: &World) -> Self {
        let d = &ctx.device;
        assert!(world.variants.len() <= MAX_VARIANTS, "the baseline's variant table holds {MAX_VARIANTS}");

        // ---- every plant of the scene, in the pack's order
        let (upright, tilted) = (world.scene.upright(), world.scene.tilted());
        let mut inst: Vec<Instance> = Vec::with_capacity(upright.len() + tilted.len());
        inst.extend(upright.iter().map(|p| Instance { pos: p.pos, yaw_scale: pack_yaw_scale(p.yaw, p.scale), data: p.data, tilt: [0, 0] }));
        let q = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        inst.extend(tilted.iter().map(|p| Instance { pos: p.pos, yaw_scale: pack_yaw_scale(p.yaw, p.scale), data: p.data, tilt: [q(p.up_x), q(p.up_z)] }));
        debug_assert!(inst.iter().all(|i| variant_of(i.data) < world.variants.len()));
        let count = inst.len() as u32;
        let instances = ctx.buffer_with("baseline instances", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&inst));
        drop(inst);

        // ---- per variant: its frame and where its atlas is in the arrays
        let mut infos = [VariantInfo::zeroed(); MAX_VARIANTS];
        for (i, (v, a)) in world.variants.iter().zip(&world.atlases.places).enumerate() {
            infos[i] = VariantInfo {
                center_radius: [v.center.x, v.center.y, v.center.z, v.radius],
                frame: [v.frame_half[0], v.frame_half[1], v.cull, v.class()],
                atlas: [a.uv_scale[0], a.uv_scale[1], v.grid as f32, a.mips as f32],
                res: [a.res[0], a.res[1], a.layer as f32, 0.0],
                trans: [v.impostor_trans[0], v.impostor_trans[1], v.impostor_trans[2], 0.0],
            };
        }
        let info_buf = ctx.buffer_with("baseline variants", wgpu::BufferUsages::UNIFORM, bytemuck::cast_slice(&infos));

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
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("baseline"),
            entries: &[
                uniform(0),
                uniform(1),
                tex(2),
                tex(3),
                tex(4),
                tex(5),
                wgpu::BindGroupLayoutEntry { binding: 6, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let a = world.atlases;
        fn view(binding: u32, v: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) }
        }
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("baseline"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: ctx.frame_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: info_buf.as_entire_binding() },
                view(2, &a.albedo),
                view(3, &a.normal),
                view(4, &a.depth),
                view(5, &a.vis),
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&a.sampler) },
            ],
        });
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("baseline"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let module = ctx.shader("baseline", include_str!("t0_baseline.wgsl"));
        let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("baseline"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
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
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Baseline { pipeline, bind, instances, count }
    }
}

impl Technique for Baseline {
    fn render(&mut self, ctx: &Ctx, _world: &World, _frame: &FrameInfo, enc: &mut wgpu::CommandEncoder) {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("baseline"),
            color_attachments: &[Some(ctx.hdr_attachment())],
            depth_stencil_attachment: Some(ctx.depth_attachment()),
            timestamp_writes: ctx.timer.render("plants"),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        pass.draw(0..4, 0..self.count);
    }

    fn stats(&self) -> Vec<(String, f64)> {
        vec![("instances drawn".into(), self.count as f64), ("draw calls".into(), 1.0)]
    }
}
