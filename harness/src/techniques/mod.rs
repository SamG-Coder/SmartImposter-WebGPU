//! Techniques: the ways of drawing the forest that the experiments compare.
//!
//! A technique is one file in this folder (plus whatever shaders it includes). It defines a type
//! implementing [`Technique`] and a `pub const ENTRY: Entry` naming it. build.rs lists every file
//! here, so nothing else has to be edited: see `t0_baseline.rs` for the smallest complete one,
//! and web/README.md, "Adding a technique".

use crate::atlas::AtlasSet;
use crate::gpu::{Ctx, FrameInfo};
use crate::pack::{Scene, Terrain, Variant};

/// The loaded pack, as a technique sees it.
pub struct World<'a> {
    pub variants: &'a [Variant],
    pub terrain: &'a Terrain,
    pub scene: &'a Scene,
    /// the impostor atlases as texture arrays (levels left out as `Entry::atlas_skip_levels` asks)
    pub atlases: &'a AtlasSet,
    /// the pack's atlas files as fetched, one per variant; empty unless `Entry::keep_atlas_files`
    pub atlas_files: &'a [Vec<u8>],
}

pub trait Technique {
    /// Draw the scene's plants for this frame. The harness has already cleared the targets and
    /// drawn the sky and the terrain into `ctx.targets` (HDR colour and reverse-Z depth), and it
    /// tonemaps the HDR target to the screen afterwards. Record every pass into `enc`, and give
    /// each one `ctx.timer.render(..)` / `ctx.timer.compute(..)` as its `timestamp_writes` so the
    /// result file shows where the time goes.
    fn render(&mut self, ctx: &Ctx, world: &World, frame: &FrameInfo, enc: &mut wgpu::CommandEncoder);

    /// Numbers for the result file and the overlay, e.g. ("instances drawn", n). Called after
    /// `render`.
    fn stats(&self) -> Vec<(String, f64)> {
        Vec::new()
    }
}

pub struct Entry {
    /// what `?technique=` selects and results are recorded under
    pub name: &'static str,
    pub about: &'static str,
    /// how many of each atlas's finest levels the shared texture arrays leave out (0: all of it)
    pub atlas_skip_levels: u32,
    /// keep the fetched atlas files in memory for `World::atlas_files` (a technique that builds
    /// its own textures from them)
    pub keep_atlas_files: bool,
    pub create: fn(&Ctx, &World) -> Box<dyn Technique>,
}

include!(concat!(env!("OUT_DIR"), "/registry.rs"));

pub fn find(name: &str) -> Option<&'static Entry> {
    all().into_iter().find(|e| e.name == name)
}
