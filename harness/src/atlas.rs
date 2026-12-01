//! The impostor atlases on the GPU, for techniques that sample them as the desktop bakes them:
//! four texture arrays, one layer per variant, so one bind group serves every plant.
//!
//! Variants have different atlas sizes (their frames are cropped to the plant), so each layer is
//! as large as the largest atlas and a variant's atlas sits in its layer's top-left corner
//! (`AtlasPlace::uv_scale` of the layer). A variant's level L is at the array's level L; a
//! variant with fewer levels than the array leaves the deeper ones empty (`AtlasPlace::mips`:
//! clamp the level you sample). The rest of a layer is zero: no coverage.

use crate::gpu::Ctx;
use crate::pack::{parse_atlas, Variant};

/// Where a variant's atlas is in the arrays.
#[derive(Clone, Copy, Debug)]
pub struct AtlasPlace {
    pub layer: u32,
    /// atlas uv (0..1 over the variant's own atlas) x this = uv in the layer
    pub uv_scale: [f32; 2],
    /// texels per frame at the arrays' level 0 (the atlas's own level `skip`)
    pub res: [f32; 2],
    /// levels this variant has in the arrays
    pub mips: u32,
    /// levels of the baked atlas that were left out (the finest ones)
    pub skip: u32,
}

pub struct AtlasSet {
    /// albedo + AO: rgb = sqrt(albedo), a = baked occlusion (BC3)
    pub albedo: wgpu::TextureView,
    /// normal, octahedral in rg (BC5): `oct_decode(rg * 2 - 1)`, in the plant's space
    pub normal: wgpu::TextureView,
    /// r = height along the frame's view direction, `r * 2 - 1` in units of the plant's radius;
    /// g = coverage (BC5)
    pub depth: wgpu::TextureView,
    /// directional visibility (BC3), at half the others' resolution: its level L goes with the
    /// others' level L + 1
    pub vis: wgpu::TextureView,
    /// trilinear, clamped
    pub sampler: wgpu::Sampler,
    pub size: [u32; 2],
    pub levels: u32,
    pub places: Vec<AtlasPlace>,
    textures: [wgpu::Texture; 4],
}

impl AtlasSet {
    /// Empty arrays sized for `variants`, leaving out each atlas's `skip` finest levels (0 = the
    /// full bake; an atlas always keeps at least 2 levels).
    pub fn new(ctx: &Ctx, variants: &[Variant], skip: u32) -> Self {
        let places: Vec<AtlasPlace> = variants
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let s = skip.min(v.mips.saturating_sub(2));
                AtlasPlace { layer: i as u32, uv_scale: [1.0; 2], res: [(v.res[0] >> s) as f32, (v.res[1] >> s) as f32], mips: v.mips - s, skip: s }
            })
            .collect();
        let dim = |k: usize| variants.iter().zip(&places).map(|(v, p)| (v.grid * v.res[k]) >> p.skip).max().unwrap_or(4).max(4);
        let size = [dim(0), dim(1)];
        let levels = places.iter().map(|p| p.mips).max().unwrap_or(1);
        let places = variants
            .iter()
            .zip(places)
            .map(|(v, p)| AtlasPlace { uv_scale: [((v.grid * v.res[0]) >> p.skip) as f32 / size[0] as f32, ((v.grid * v.res[1]) >> p.skip) as f32 / size[1] as f32], ..p })
            .collect();
        let layers = variants.len().max(1) as u32;
        let make = |label: &str, format: wgpu::TextureFormat, w: u32, h: u32, mips: u32| {
            ctx.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: layers },
                mip_level_count: mips,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let textures = [
            make("atlas albedo", wgpu::TextureFormat::Bc3RgbaUnorm, size[0], size[1], levels),
            make("atlas normal", wgpu::TextureFormat::Bc5RgUnorm, size[0], size[1], levels),
            make("atlas depth", wgpu::TextureFormat::Bc5RgUnorm, size[0], size[1], levels),
            make("atlas visibility", wgpu::TextureFormat::Bc3RgbaUnorm, size[0] / 2, size[1] / 2, (levels - 1).max(1)),
        ];
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        AtlasSet { albedo: view(&textures[0]), normal: view(&textures[1]), depth: view(&textures[2]), vis: view(&textures[3]), sampler, size, levels, places, textures }
    }

    /// Upload variant `v`'s atlas file (the pack's `atlas_NN.bin`) into its layer.
    pub fn upload(&self, ctx: &Ctx, v: usize, file: &[u8]) -> Result<(), String> {
        let atlas = parse_atlas(file)?;
        let place = self.places.get(v).ok_or("no such variant")?;
        for r in &atlas.regions {
            // visibility level L is the half-size image that goes with the others' level L + 1
            let colour_level = if r.image == 3 { r.level + 1 } else { r.level };
            if colour_level < place.skip {
                continue;
            }
            let level = r.level - place.skip.min(r.level);
            let tex = &self.textures[r.image as usize];
            if level >= tex.mip_level_count() || (r.image == 3 && r.level < place.skip) {
                continue;
            }
            ctx.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: tex, mip_level: level, origin: wgpu::Origin3d { x: 0, y: 0, z: place.layer }, aspect: wgpu::TextureAspect::All },
                &file[r.offset..r.offset + r.bytes],
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(r.size[0] / 4 * 16), rows_per_image: Some(r.size[1] / 4) },
                wgpu::Extent3d { width: r.size[0], height: r.size[1], depth_or_array_layers: 1 },
            );
        }
        Ok(())
    }

    /// GPU memory of the four arrays (bytes).
    pub fn bytes(&self) -> u64 {
        self.textures
            .iter()
            .map(|t| (0..t.mip_level_count()).map(|l| ((t.width() >> l).max(4) as u64 / 4) * ((t.height() >> l).max(4) as u64 / 4) * 16 * t.depth_or_array_layers() as u64).sum::<u64>())
            .sum()
    }
}
