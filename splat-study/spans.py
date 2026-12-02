"""Per-pass GPU time of benchmark runs of the `splats` technique.

    python web/splat-study/spans.py results/sc_mix_k1_4m [more runs]

Per station: the whole frame, the impostor pass, the splat passes' sum (`splat *`), and the
points drawn; then the worst station and the path's 95th percentile of the splat passes' sum
(the path's spans are per-frame medians of each pass, so the sum is approximate).
"""
import json
import os
import sys


def main():
    for run in sys.argv[1:]:
        r = json.load(open(os.path.join(run, "results.json")))
        print(f"{os.path.basename(run)}: {r['scene']}")
        worst = 0.0
        for s in r["stations"]:
            sp = {k: v["median"] for k, v in s.get("gpu_spans_ms", {}).items()}
            splat = sum(v for k, v in sp.items() if k.startswith("splat"))
            worst = max(worst, splat)
            st = s.get("stats", {})
            detail = " ".join(f"{k.replace('splat ', '')}={v:.2f}" for k, v in sp.items() if k.startswith("splat"))
            print(f"  {s['name']:<8} frame {s['gpu_ms']['median']:6.2f}  impostors {sp.get('impostors', 0):6.2f}  splats {splat:5.2f} ({detail})  points {st.get('points drawn', 0):>12,.0f}  plants {st.get('splat plants', 0):,.0f}")
        if r.get("path"):
            sp = {k: v for k, v in r["path"].get("gpu_spans_ms", {}).items()}
            p95 = sum(v["p95"] for k, v in sp.items() if k.startswith("splat"))
            print(f"  path     frame p95 {r['path']['gpu_ms']['p95']:6.2f}  splat passes (sum of p95s) {p95:5.2f}")
        print(f"  worst station, splat passes: {worst:.2f} ms")


if __name__ == "__main__":
    main()
