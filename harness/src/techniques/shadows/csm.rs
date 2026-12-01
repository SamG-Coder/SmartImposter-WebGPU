//! The control: cascaded shadow maps of the impostors, rasterised from the sun.

use super::{Opts, Params};
use crate::gpu::{Ctx, FrameInfo};
use crate::techniques::World;

pub struct Cascades {
    pub array_view: wgpu::TextureView,
    pub compare: wgpu::Sampler,
}

/// A one-texel map and a comparison sampler, bound when there are no cascades.
pub fn dummy_map(ctx: &Ctx) -> (wgpu::TextureView, wgpu::Sampler) {
    let t = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("no shadow map"),
        size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
    (view, compare_sampler(ctx))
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
    pub fn new(_ctx: &Ctx, _opts: &Opts, _instances: &wgpu::Buffer, _infos: &wgpu::Buffer, _world: &World, _layout: wgpu::VertexBufferLayout, _facts: &mut Vec<(String, f64)>) -> Self {
        unimplemented!("sv=csm")
    }

    pub fn place(&mut self, _ctx: &Ctx, _frame: &FrameInfo, _params: &mut Params) {}

    pub fn draw(&self, _ctx: &Ctx, _enc: &mut wgpu::CommandEncoder, _instances: &wgpu::Buffer, _count: u32) {}
}
