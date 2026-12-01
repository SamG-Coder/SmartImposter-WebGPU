"""One experiment of the "march" technique: run it in the browser and compare its captures.

    python tools/march_run.py NAME --scene 4m --mo proxy:box,skip:1 [--stations a,b] [--path]
                              [--frames N] [--debug N] [--against RUN] [--reference DIR]

A thin wrapper round run_bench.py and compare.py (both unchanged): the technique's options ride
in the page's address as `&mo=...` (tm_march.rs Config), the run goes to results/NAME, and the
captures are compared with the desktop reference of the scene (or --reference DIR), and, with
--against, with another run's captures (for a change that must not alter the picture).
Stations only unless --path. Uses the pack in SI_WEB_PACKS (web/README.md).
"""
import argparse
import json
import os
import subprocess
import sys

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TOOLS = os.path.join(WEB, "tools")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("name")
    ap.add_argument("--scene", default="4m")
    ap.add_argument("--mo", default="", help="the technique's options, key:value,key:value")
    ap.add_argument("--technique", default="march")
    ap.add_argument("--stations", default="")
    ap.add_argument("--path", action="store_true", help="also fly the camera path")
    ap.add_argument("--frames", type=int, default=0)
    ap.add_argument("--debug", type=int, default=0)
    ap.add_argument("--against", default="", help="another run (a name under results/) to compare with as well")
    ap.add_argument("--reference", default="", help="folder of reference pictures instead of the scene's")
    ap.add_argument("--no-compare", action="store_true")
    a = ap.parse_args()

    technique = a.technique + (f"&mo={a.mo}" if a.mo else "")
    cmd = [sys.executable, os.path.join(TOOLS, "run_bench.py"), "--technique", technique, "--scene", a.scene, "--run", a.name]
    if a.stations:
        cmd += ["--stations", a.stations]
    if not a.path:
        cmd += ["--no-path"]
    if a.frames:
        cmd += ["--frames", str(a.frames)]
    if a.debug:
        cmd += ["--debug", str(a.debug)]
    r = subprocess.run(cmd, cwd=WEB)
    if r.returncode != 0:
        sys.exit(r.returncode)
    run_dir = os.path.join(WEB, "results", a.name)
    res_path = os.path.join(run_dir, "results.json")
    res = json.load(open(res_path))
    res["march_options"] = a.mo
    json.dump(res, open(res_path, "w"), indent=1)
    for s in res["stations"]:
        spans = {k: round(v["median"], 3) for k, v in (s.get("gpu_spans_ms") or {}).items()}
        counts = {k[7:]: int(v) for k, v in s["stats"].items() if k.startswith("count: ")}
        print(f"  {s['name']:<8} spans {spans}  drawn {int(s['stats'].get('instances drawn', 0)):,} in {int(s['stats'].get('draw calls', 0))} draws" + (f"  counts {counts}" if counts else ""))
    if a.no_compare:
        return
    cmp = [sys.executable, os.path.join(TOOLS, "compare.py"), run_dir]
    if a.reference:
        subprocess.run(cmp + ["--reference", a.reference], cwd=WEB)
    elif not a.debug:
        subprocess.run(cmp, cwd=WEB)
    if a.against:
        # (compare.py writes into <run>/compare: keep the reference comparison beside it)
        first = os.path.join(run_dir, "compare", "compare.json")
        if os.path.exists(first):
            os.replace(first, os.path.join(run_dir, "compare", "compare_reference.json"))
        subprocess.run(cmp + ["--against", os.path.join(WEB, "results", a.against)], cwd=WEB)
        if os.path.exists(first):
            os.replace(first, os.path.join(run_dir, "compare", "compare_against.json"))


if __name__ == "__main__":
    main()
