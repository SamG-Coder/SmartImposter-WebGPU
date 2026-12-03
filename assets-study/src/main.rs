//! Measures ways to make SmartImposter's impostor atlases small enough for a browser.
//! See REPORT.md. Reads the desktop engine's cache (read-only); writes under ./work and ./images.

mod atlas;
mod basis;
mod bc;
mod cache;
mod codecs;
mod eval;
mod formats;
mod lossless;
mod near;
mod reduce;
mod render;
mod similar;

use anyhow::Result;
use atlas::Atlas;
use cache::Cache;
use render::{Camera, Info, Opts};
use std::path::{Path, PathBuf};

pub const SET: [&str; 8] = [
    "Tree_English_Oak_Forest_01_A",
    "Tree_European_Beech_01_A",
    "Tree_Silver_Birch_01_A",
    "Tree_Norway_Spruce_01_A",
    "Tree_Baltic_Pine_01_A",
    "Tree_Common_Hazel_01_A",
    "Shrub_Heather_01_A",
    "Tall_Grass_Patch_A",
];

pub struct Env {
    pub cache_dir: PathBuf,
    pub assets: PathBuf,
    pub out: PathBuf,
    pub images: PathBuf,
}

/// 1080 rows, 60 degrees: the engine's camFwd.w.
pub const PIXEL_1080: f32 = 2.0 * 0.577_350_26 / 1080.0;

fn inventory(env: &Env) -> Result<()> {
    let mut total = 0usize;
    let mut by_kind: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    println!("{:<44} {:>4} {:>9} {:>4} {:>12}", "variant", "grid", "frame", "mips", "bytes");
    for p in cache::list(&env.cache_dir)? {
        let c = Cache::open(&p, false)?;
        let b = c.total_bytes();
        total += b;
        let kind = c.name.split('_').next().unwrap_or("").to_string();
        let e = by_kind.entry(kind).or_default();
        e.0 += 1;
        e.1 += b;
        println!("{:<44} {:>4} {:>4}x{:<4} {:>4} {:>12}", c.name, c.grid, c.res[0], c.res[1], c.mips, b);
    }
    println!("total {:.3} GB", total as f64 / 1e9);
    for (k, (n, b)) in by_kind {
        println!("  {k:<10} {n:>4} files {:>8.1} MB", b as f64 / 1e6);
    }
    Ok(())
}

pub fn load(env: &Env, name: &str) -> Result<(Cache, cache::Meta)> {
    let c = Cache::open(&cache::find(&env.cache_dir, name)?, true)?;
    let m = cache::meta(&env.assets, name)?;
    Ok((c, m))
}

fn info(env: &Env) -> Result<()> {
    println!("| variant | frames | frame (texels) | of square | levels | radius m | texel cm | cache MB | level 0 share | covered |");
    println!("|---|---|---|---|---|---|---|---|---|---|");
    for name in SET {
        let (c, m) = load(env, name)?;
        let a = Atlas::decode(&c, 0);
        let d = &a.dep.levels[0];
        let covered = d.d.chunks_exact(2).filter(|t| t[1] > 0).count() as f64 / (d.w * d.h) as f64;
        let l0: usize = c.regions.iter().filter(|r| (r.img < 3 && r.level == 0) || (r.img == 3 && r.level == 0)).map(|r| r.bytes).sum();
        println!(
            "| {name} | {0}x{0} | {1}x{2} | {3} | {4} | {5:.2} | {6:.1} | {7:.1} | {8:.0}% | {9:.0}% |",
            c.grid,
            c.res[0],
            c.res[1],
            m.square,
            c.mips,
            m.radius,
            m.texel() * 100.0,
            c.total_bytes() as f64 / 1e6,
            100.0 * l0 as f64 / c.total_bytes() as f64,
            covered * 100.0
        );
    }
    Ok(())
}

fn render_cmd(env: &Env, args: &[String]) -> Result<()> {
    let name = args.first().map(|s| s.as_str()).unwrap_or(SET[0]);
    let (c, m) = load(env, name)?;
    let a = Atlas::decode(&c, 0);
    let inf = Info::new(&m, c.res);
    for (i, dist) in [45.0f32, 90.0, 180.0, 400.0].iter().enumerate() {
        let dir = [0.83, 0.2, 0.52];
        let t = std::time::Instant::now();
        let p = render::render(&a, &inf, c.res, Camera::Perspective { dir, dist: *dist, pixel: PIXEL_1080 }, Opts::default());
        println!("{name} at {dist} m: {}x{} in {:.2}s", p.w, p.h, t.elapsed().as_secs_f32());
        render::save_png(&env.out.join(format!("render_{name}_{i}.png")), p.w, p.h, &p.rgb)?;
    }
    for show in 0..4 {
        let p = render::render(&a, &inf, c.res, Camera::Frame { cell: [0, 5] }, Opts { show, ..Opts::default() });
        render::save_png(&env.out.join(format!("frame_{name}_{show}.png")), p.w, p.h, &p.rgb)?;
    }
    Ok(())
}

/// The variants named on the command line, or the whole set.
fn names(args: &[String]) -> Vec<&str> {
    if args.is_empty() {
        SET.to_vec()
    } else {
        args.iter().map(|s| s.as_str()).collect()
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = std::env::var("SI_ROOT").unwrap_or("D:/SmartImposter".into());
    let env = Env { cache_dir: Path::new(&root).join("assets/cache/impostors"), assets: Path::new(&root).join("assets"), out: here.join("work"), images: here.join("images") };
    std::fs::create_dir_all(&env.out)?;
    match args.first().map(|s| s.as_str()) {
        Some("inventory") => inventory(&env),
        Some("info") => info(&env),
        Some("render") => render_cmd(&env, &args[1..]),
        Some("lossless") => lossless::run(&env, &SET, ""),
        // a larger pack: every variant of the set's species
        Some("lossless-species") => {
            let all: Vec<String> = cache::list(&env.cache_dir)?.iter().map(|p| Cache::open(p, false).map(|c| c.name)).collect::<Result<_>>()?;
            let species = ["Tree_English_Oak_Forest_01_", "Tree_European_Beech_01_", "Tree_Silver_Birch_01_", "Tree_Norway_Spruce_01_", "Tree_Baltic_Pine_01_", "Tree_Common_Hazel_01_", "Shrub_Heather_01_", "Tall_Grass_Patch_"];
            let names: Vec<&str> = all.iter().filter(|n| species.iter().any(|s| n.starts_with(s)) && !n.ends_with("_Snow")).map(|s| s.as_str()).collect();
            println!("{} variants", names.len());
            lossless::run(&env, &names, "_species")
        }
        Some("reduce") => reduce::run(&env, &names(&args[1..])),
        Some("views") => reduce::views(&env, &names(&args[1..])),
        Some("crop") => reduce::crop(&env),
        Some("formats") => formats::run(&env, &names(&args[1..])),
        Some("codecs") => codecs::run(&env, &names(&args[1..])),
        Some("dump") => codecs::dump(&env, &args[1]),
        Some("judge-planes") => codecs::judge_planes(&env, &args[1], &args[2..]),
        Some("mipcheck") => codecs::mipcheck(&env, &names(&args[1..])),
        Some("encode-pack") => lossless::encode_pack(Path::new(&args[1]), Path::new(&args[2])),
        Some("basis-dump") => basis::dump(&env, &names(&args[1..])),
        Some("basis-judge") => {
            let modes: Vec<String> = std::env::var("BASIS_MODES").unwrap_or("etc1s,uastc,uastc_rdo,xuastc".into()).split(',').map(String::from).collect();
            basis::judge(&env, &names(&args[1..]), &modes)
        }
        Some("keyviews") => similar::keyviews(&env, &names(&args[1..])),
        Some("near") => near::run(&env, Path::new(&args[1])),
        Some("pca") => similar::pca(&env, &names(&args[1..])),
        Some("predict") => similar::predict(&env, &names(&args[1..])),
        Some("variants") => similar::variants(&env),
        Some("far") => similar::far(&env, &names(&args[1..])),
        Some("cost") => similar::cost(&env),
        _ => {
            println!("commands (see REPORT.md): inventory | info | render [variant] | lossless | lossless-species | crop | reduce | views | formats | codecs | mipcheck | pca | predict | variants | far | cost | dump <variant> | judge-planes <variant> <tags>");
            Ok(())
        }
    }
}
