//! The forest growth cache key of the desktop engine (its build.rs): a hash of the sources the
//! growth lives in. Worked out the same way here, so that this tool and a desktop build of the
//! same sources name the cached forest alike (world.rs grow_forest_cached): when the tool finds
//! the forest the desktop grew, the two have the same code and the same forest.

fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../desktop");
    let mut code = 0xcbf2_9ce4_8422_2325u64;
    for f in ["src/world.rs", "src/biome.rs", "src/erosion.rs"] {
        let p = root.join(f);
        println!("cargo:rerun-if-changed={}", p.display());
        for b in std::fs::read(&p).expect("the desktop engine's world sources").iter().filter(|b| **b != 13) {
            code = (code ^ *b as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    println!("cargo:rustc-env=SI_WORLD_CODE={code:016x}");
}
