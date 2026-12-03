"""The study's plans: lists of `splats` settings run by run.py in one page load.

    python web/splat-study/plans.py      (writes harness/www/splat-plans/*.json)

`solo` plans draw five beeches 512, 128, 32, 8 and 2 px tall in front of the `canopy` camera on
black, nothing else; analyse.py cuts each tree out and compares it with the same tree drawn as
the desktop's impostor (`mode:imp`).
"""
import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "harness", "www", "splat-plans")
FULL = 1 << 20

SOLO = "solo:1,black:1"
plans = {}

# a first look: the reference, the default, the full set as is
plans["solo_first"] = {
    "camera": "canopy", "warm": 4, "frames": 64, "base": SOLO,
    "items": [
        {"name": "imp", "so": "mode:imp"},
        {"name": "cs_k1", "so": "k:1"},
        {"name": "cs_full_none", "so": f"n:{FULL},rule:none"},
        {"name": "cs_full_none_orient", "so": f"n:{FULL},rule:none,orient:1"},
        {"name": "cs_full_cov", "so": f"n:{FULL},rule:cov"},
    ],
}

# how many points: k (points per pixel of the tree's frame on screen), both size rules, and the
# noise floors (the impostor against itself, the full set)
KS = (0.0625, 0.125, 0.25, 0.5, 1, 2, 4, 8, 16)
plans["solo_k"] = {
    "camera": "canopy", "warm": 4, "frames": 64, "base": SOLO,
    "items": [{"name": "imp", "so": "mode:imp"}, {"name": "imp2", "so": "mode:imp"}, {"name": "cs_full", "so": f"n:{FULL},rule:none"}]
    + [{"name": f"area_k{k}", "so": f"k:{k},rule:area"} for k in KS]
    + [{"name": f"cov_k{k}", "so": f"k:{k},rule:cov"} for k in KS]
    + [{"name": f"none_k{k}", "so": f"k:{k},rule:none"} for k in (0.25, 1, 4)],
}

# the union size rule, and the order: the progressive stratified order against a plain shuffle
plans["solo_union"] = {
    "camera": "canopy", "warm": 4, "frames": 64, "base": SOLO,
    "items": [{"name": "imp", "so": "mode:imp"}, {"name": "cs_full", "so": f"n:{FULL},rule:none"}]
    + [{"name": f"union_k{k}", "so": f"k:{k},rule:union"} for k in KS]
    + [{"name": f"mix_k{k}", "so": f"k:{k},rule:mix"} for k in KS]
    + [{"name": f"rand_union_k{k}", "so": f"k:{k},rule:union,file:rand"} for k in (0.0625, 0.25, 1, 4)]
    + [{"name": f"rand_area_k{k}", "so": f"k:{k},rule:area,file:rand"} for k in (0.25, 1)],
}

# the same trees in the debug views: albedo (coverage and texel choice without light), occlusion,
# diffuse light; surfels with their baked occlusion and visibility (shade 0) and without (shade 1)
for dbg in (3, 4, 10):
    plans[f"solo_debug{dbg}"] = {
        "camera": "canopy", "warm": 4, "frames": 64, "base": SOLO, "debug": dbg,
        "items": [{"name": "imp", "so": "mode:imp"}, {"name": "imp2", "so": "mode:imp"}, {"name": "cs_full", "so": f"n:{FULL},rule:none"},
                  {"name": "cs_full_shade1", "so": f"n:{FULL},rule:none,shade:1"},
                  {"name": "union_k1", "so": "k:1,rule:union"}, {"name": "union_k4", "so": "k:4,rule:union"}],
    }

# ways of drawing the same points: compute discs, hardware quads and points; gaussians made from
# the surfels with stochastic transparency, hashed alpha, weighted blended transparency and the
# sorted reference (a fixed 20,000 points per tree, so the CPU sort sees exactly what the GPU draws)
G = "n:20000,rule:mix"
plans["solo_modes"] = {
    "camera": "canopy", "warm": 4, "frames": 64, "base": SOLO,
    "items": [{"name": "imp", "so": "mode:imp"}, {"name": "imp_1f", "so": "mode:imp,acc:0"},
              {"name": "cs_k1", "so": "k:1,rule:mix"}, {"name": "quad_k1", "so": "k:1,rule:mix,mode:quad"},
              {"name": "pt_k1", "so": "k:1,rule:mix,mode:pt"}, {"name": "pt_k4", "so": "k:4,rule:mix,mode:pt"},
              {"name": "cs_n20k", "so": G},
              {"name": "sort", "so": G + ",mode:sort"}, {"name": "sort_1f", "so": G + ",mode:sort,acc:0"},
              {"name": "sto", "so": G + ",mode:sto"}, {"name": "sto_1f", "so": G + ",mode:sto,acc:0"},
              {"name": "hash", "so": G + ",mode:hash"}, {"name": "hash_1f", "so": G + ",mode:hash,acc:0"},
              {"name": "wb", "so": G + ",mode:wb"}, {"name": "wb_1f", "so": G + ",mode:wb,acc:0"},
              {"name": "sto_op1", "so": G + ",mode:sto,op:1"}, {"name": "sort_op1", "so": G + ",mode:sort,op:1"},
              {"name": "mix_rand_k1", "so": "k:1,rule:mix,file:rand"}, {"name": "mix_rand_k4", "so": "k:4,rule:mix,file:rand"}],
}

for name, plan in plans.items():
    os.makedirs(OUT, exist_ok=True)
    json.dump(plan, open(os.path.join(OUT, name + ".json"), "w"), indent=1)
    print(name, len(plan["items"]))
