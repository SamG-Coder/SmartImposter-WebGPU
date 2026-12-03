//! Export tool: from the desktop engine's assets to the web pack (web/README.md, "Pack format").
//!
//! The forest, the catalog and the atlas layout are the desktop engine's own code, compiled in
//! from `../../src` by path (nothing of the engine is changed): the exported forest is the one
//! the desktop grows from the same species and radius.
//!
//!   si_web_export stage --assets D:\SmartImposter\assets --stage web\stage
//!   (run the desktop engine once in the staging folder: it bakes the impostor atlases there,
//!    web/tools/reference.py)
//!   si_web_export pack --stage web\stage --out web\packs\temperate8 --protocol web\bench\protocol.json
//!       --scenes 1m:4000,4m:8000,16m:16000 --species Tree_,Shrub_,Wild_Grass
//!
//! The staging folder is a private working directory with its own `assets`: the engine prunes
//! its caches down to what the current scene uses (atlas.rs prune, world.rs grow_forest_cached),
//! so neither this tool nor a desktop reference run may ever work in the shared assets folder.

#![allow(dead_code)]

#[path = "../../desktop/src/asset.rs"]
mod asset;
#[path = "../../desktop/src/atlas.rs"]
mod atlas;
#[path = "../../desktop/src/biome.rs"]
mod biome;
#[path = "../../desktop/src/catalog.rs"]
mod catalog;
#[path = "../../desktop/src/erosion.rs"]
mod erosion;
#[path = "../../desktop/src/world.rs"]
mod world;

/// What the engine sources above name but this tool never runs: the lawn's switches (their
/// defaults), the fallback texture search, and the real-site Earth data.
mod lawn {
    pub fn short_grass() -> f32 {
        1.0
    }
    pub fn wild() -> f32 {
        0.0
    }
}
mod textures {
    pub fn find(_dir: &std::path::Path, _suffix: &str, _foliage: bool) -> Option<std::path::PathBuf> {
        None
    }
}
mod globe {
    pub mod dem {
        pub struct Cover;
        impl Cover {
            pub fn class(&self, _lat: f64, _lon: f64) -> u8 {
                0
            }
            pub fn fractions(&self, _lat: f64, _lon: f64, _span: f64) -> Option<[f32; 10]> {
                None
            }
        }
        pub struct Terrain {
            pub cover: Cover,
        }
        impl Terrain {
            pub fn height(&self, _lat: f64, _lon: f64) -> f32 {
                0.0
            }
        }
    }
    pub mod tiles {
        pub fn dir_from_lat_lon(_lat: f64, _lon: f64) -> glam::DVec3 {
            glam::DVec3::Y
        }
        pub fn lat_lon(_d: glam::DVec3) -> (f64, f64) {
            (0.0, 0.0)
        }
    }
    pub mod landcover {
        pub const TREE: usize = 0;
    }
}

mod pack;
mod stage;
mod tex;

use anyhow::{bail, Context, Result};
use std::path::PathBuf;

pub struct Args(Vec<String>);

impl Args {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().position(|a| a == name).and_then(|i| self.0.get(i + 1)).map(String::as_str)
    }
    pub fn need(&self, name: &str) -> Result<&str> {
        self.get(name).with_context(|| format!("missing {name} <value>"))
    }
    pub fn path(&self, name: &str) -> Result<PathBuf> {
        let p = PathBuf::from(self.need(name)?);
        Ok(if p.is_absolute() { p } else { std::env::current_dir()?.join(p) })
    }
}

fn main() -> Result<()> {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = all.first().cloned() else {
        bail!("usage: si_web_export stage|pack|textures ... (see web/README.md)");
    };
    let args = Args(all);
    match cmd.as_str() {
        "stage" => stage::run(&args),
        "pack" => pack::run(&args),
        "textures" => tex::run(&args),
        other => bail!("unknown command {other} (stage, pack or textures)"),
    }
}
