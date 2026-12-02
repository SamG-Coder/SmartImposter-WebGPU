"""One experiment of technique `forest`: run the benchmark (under the GPU lock, by run_bench.py),
compare with the desktop reference, and keep a summary in web/forest-runs/<run>.json.

    python tools/forest_run.py NAME --scene 4m [--fo "dist:2000,gnd:1"] [--against RUN] [--no-path] [--debug N]

Prints a table row for web/RESULTS-combined.md and the median GPU time of every pass per station.
Needs SI_WEB_PACKS pointing at a pack with the near technique's mesh files (tools/near_lods.py).
"""
import argparse
import json
import os
import subprocess
import sys

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TOOLS = os.path.join(WEB, "tools")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("run")
    ap.add_argument("--scene", default="4m")
    ap.add_argument("--fo", default="")
    ap.add_argument("--technique", default="forest")
    ap.add_argument("--against", default="")
    ap.add_argument("--no-path", action="store_true")
    ap.add_argument("--stations", default="")
    ap.add_argument("--debug", type=int, default=0)
    ap.add_argument("--reference", default="", help="compare against this reference folder instead")
    a = ap.parse_args()
    tech = a.technique + (f"&fo={a.fo}" if a.fo else "")
    cmd = [sys.executable, os.path.join(TOOLS, "run_bench.py"), "--technique", tech, "--scene", a.scene, "--run", a.run, "--timeout", "1800"]
    if a.no_path:
        cmd.append("--no-path")
    if a.stations:
        cmd += ["--stations", a.stations]
    if a.debug:
        cmd += ["--debug", str(a.debug)]
    r = subprocess.run(cmd, cwd=WEB)
    if r.returncode != 0:
        sys.exit(r.returncode)
    out = os.path.join(WEB, "results", a.run)
    cmp = [sys.executable, os.path.join(TOOLS, "compare.py"), out]
    if a.reference:
        cmp += ["--reference", a.reference]
    subprocess.run(cmp, cwd=WEB)
    summary = {"run": a.run, "scene": a.scene, "fo": a.fo, "technique": a.technique}
    if a.against:
        rr = subprocess.run([sys.executable, os.path.join(TOOLS, "compare.py"), out, "--against", os.path.join(WEB, "results", a.against)], cwd=WEB, capture_output=True, text=True)
        print(rr.stdout)
        for line in rr.stdout.splitlines():
            if line.startswith("picture difference"):
                summary["against"] = {"run": a.against, "difference": float(line.split(":")[1].split()[0])}
        # (the --against comparison writes its own compare folder; take the reference one again)
        subprocess.run(cmp, cwd=WEB, capture_output=True)
    res = json.load(open(os.path.join(out, "results.json")))
    summary["summary"] = res["summary"]
    try:
        c = json.load(open(os.path.join(out, "compare", "compare.json")))
        summary["picture_difference"] = c.get("picture_difference")
        summary["compare"] = c
    except FileNotFoundError:
        pass
    summary["passes"] = {}
    for s in res["stations"] + ([dict(res["path"], name="path")] if res.get("path") else []):
        summary["passes"][s["name"]] = {"total": round(s["gpu_ms"]["median"], 3), "p95": round(s["gpu_ms"]["p95"], 3), "fps": round(s.get("fps", 0) or 0, 1), **{k: round(v["median"], 3) for k, v in s["gpu_spans_ms"].items()}}
    summary["stats"] = {s["name"]: s.get("stats", {}) for s in res["stations"]}
    os.makedirs(os.path.join(WEB, "forest-runs"), exist_ok=True)
    json.dump(summary, open(os.path.join(WEB, "forest-runs", a.run + ".json"), "w"), indent=1)
    names = []
    for p in summary["passes"].values():
        for k in p:
            if k not in names:
                names.append(k)
    print("\n" + " " * 8 + "".join(f"{n[:11]:>12}" for n in names))
    for st, p in summary["passes"].items():
        print(f"{st:8}" + "".join(f"{p.get(n, 0):12.2f}" for n in names))
    sm = res["summary"]
    pd = summary.get("picture_difference")
    print(f"\n| {a.run} | {a.technique} | {a.scene} | 1920x1080 | {sm['stations_gpu_ms_worst']:.2f} / {sm.get('path_gpu_ms_p95') or 0:.2f} | {sm['stations_fps_worst']:.0f} / {sm.get('path_fps') or 0:.0f} | {pd if pd is None else round(pd, 2)} | fo={a.fo or '(defaults)'} |")


if __name__ == "__main__":
    main()
