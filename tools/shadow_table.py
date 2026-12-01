"""Summarise the shadow matrix runs (tools/shadow_matrix.py) as rows for web/RESULTS-shadows.md.

    python tools/shadow_table.py --scene 4m
"""
import argparse
import glob
import json
import os

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def load(path):
    return json.load(open(path)) if os.path.exists(path) else None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--scene", default="4m")
    a = ap.parse_args()
    for run in sorted(glob.glob(os.path.join(WEB, "results", f"sx_{a.scene}_*"))):
        name = os.path.basename(run)[len(f"sx_{a.scene}_"):]
        r = load(os.path.join(run, "results.json"))
        if not r:
            print(f"{name}: no results")
            continue
        c = load(os.path.join(run, "compare", "compare.json")) or {}
        sc = (load(os.path.join(run, "compare", "shadow_compare.json")) or {}).get("mean", {})
        s = r["summary"]
        sh = [st["gpu_spans_ms"].get("shadows", {}).get("median") for st in r["stations"]]
        sm = [st["gpu_spans_ms"].get("shadow maps", {}).get("median", 0) for st in r["stations"]]
        bld = [sum(v["median"] for k, v in st["gpu_spans_ms"].items() if k.startswith("grid ")) for st in r["stations"]]
        worst_sh = max(x for x in sh if x is not None)
        stats = r["stations"][0]["stats"]
        facts = {k: v for k, v in stats.items() if any(w in k for w in ("build ms", "megabytes", "references", "nodes", "cells per side"))}
        p = load(os.path.join(WEB, "results", f"sxp_{a.scene}_{name}", "results.json"))
        pc = load(os.path.join(WEB, "results", f"sxp_{a.scene}_{name}", "compare", "compare.json"))
        line = (f"{name}: stations GPU worst {s['stations_gpu_ms_worst']:.2f} (median {s['stations_gpu_ms_median']:.2f}); shadow pass worst {worst_sh:.2f}"
                f"{f'; shadow maps worst {max(sm):.2f}' if max(sm) else ''}{f'; GPU build {max(bld):.2f}' if max(bld) else ''}"
                f" | debug5 diff {c.get('picture_difference', float('nan')):.2f} ssim {c.get('mean', {}).get('ssim', float('nan')):.3f}"
                f" | ground {sc.get('ground_diff', float('nan')):.2f}/{sc.get('ground_diff8', float('nan')):.2f} bias {sc.get('ground_bias', float('nan')):+.2f}"
                f" | plants {sc.get('plants_diff', float('nan')):.2f}/{sc.get('plants_diff8', float('nan')):.2f} bias {sc.get('plants_bias', float('nan')):+.2f}")
        if p:
            ps = p["summary"]
            line += (f" || picture: GPU {ps['stations_gpu_ms_worst']:.2f} / {ps['path_gpu_ms_p95'] or float('nan'):.2f}, fps {ps['stations_fps_worst']:.0f} / {ps['path_fps'] or float('nan'):.0f},"
                     f" diff {pc['picture_difference'] if pc else float('nan'):.2f} ssim {pc['mean']['ssim'] if pc else float('nan'):.3f}")
        print(line)
        if facts:
            print("    " + ", ".join(f"{k} {v:.1f}" for k, v in facts.items()))
        per = " ".join(f"{st['name']} {st['gpu_ms']['median']:.2f}" for st in r["stations"])
        print("    stations: " + per)


if __name__ == "__main__":
    main()
