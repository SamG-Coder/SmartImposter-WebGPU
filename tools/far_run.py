"""One far-field experiment: run it in the browser, compare its captures, keep its numbers.

    python tools/far_run.py NAME --scene 4m --far "hand:2,jit:1,acc:150" [--stations high,far]
                                 [--frames N] [--path] [--debug N] [--against OTHER_RUN]

The far-field technique (harness/src/techniques/tf_far.rs) is built per experiment from the
page's `far=` parameter. `tools/run_bench.py` has no option for extra page parameters, so this
passes them behind the technique's name (`--technique "far&far=..."`), which the page reads as
two parameters. The run goes to results/NAME as usual (under the GPU lock, taken by
run_bench.py), and a short record of it to far-results/NAME.json, which is in git:
the run's summary, each timed pass's median per station, the technique's counters and the
picture differences (against the desktop reference, and against `--against` if given).

`--technique baseline` (or any other) runs that technique the same way, for controls.
"""
import argparse
import json
import os
import subprocess
import sys

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PY = sys.executable


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("name")
    ap.add_argument("--scene", default="4m")
    ap.add_argument("--far", default="", help="the far= settings, key:value,key:value")
    ap.add_argument("--technique", default="far")
    ap.add_argument("--stations", default="")
    ap.add_argument("--frames", type=int, default=0)
    ap.add_argument("--path", action="store_true", help="fly the camera path too")
    ap.add_argument("--debug", type=int, default=0)
    ap.add_argument("--against", default="", help="another run (results/<name>) to compare the captures with")
    ap.add_argument("--no-reference", action="store_true", help="do not compare with the desktop reference")
    ap.add_argument("--timeout", type=float, default=900.0)
    a = ap.parse_args()

    technique = a.technique + (f"&far={a.far}" if a.technique == "far" else "")
    cmd = [PY, os.path.join(WEB, "tools", "run_bench.py"), "--technique", technique, "--scene", a.scene, "--run", a.name, "--timeout", str(a.timeout)]
    if a.stations:
        cmd += ["--stations", a.stations]
    if a.frames:
        cmd += ["--frames", str(a.frames)]
    if not a.path:
        cmd += ["--no-path"]
    if a.debug:
        cmd += ["--debug", str(a.debug)]
    r = subprocess.run(cmd, cwd=WEB, capture_output=True, text=True)
    if r.returncode != 0:
        print(r.stdout[-3000:])
        print(r.stderr[-3000:])
        sys.exit(f"{a.name}: the run failed")
    run_dir = os.path.join(WEB, "results", a.name)
    res = json.load(open(os.path.join(run_dir, "results.json")))

    out = {
        "name": a.name, "technique": a.technique, "far": a.far, "scene": a.scene, "date": res["date"], "debug": a.debug,
        "frames": res["protocol"]["station_frames"], "summary": res["summary"], "stations": {},
    }
    for s in res["stations"]:
        out["stations"][s["name"]] = {
            "gpu_ms": (s.get("gpu_ms") or {}).get("median"),
            "gpu_ms_p95": (s.get("gpu_ms") or {}).get("p95"),
            "fps": s.get("fps"),
            "cpu_ms": s["cpu_ms"]["median"],
            "passes_ms": {k: v["median"] for k, v in (s.get("gpu_spans_ms") or {}).items()},
            "stats": s.get("stats"),
        }
    if res.get("path"):
        out["path"] = {"gpu_ms": res["path"]["gpu_ms"], "fps": res["path"]["fps"], "passes_ms": {k: v["median"] for k, v in (res["path"].get("gpu_spans_ms") or {}).items()}}

    def compare(extra, key):
        c = subprocess.run([PY, os.path.join(WEB, "tools", "compare.py"), run_dir, "--quiet"] + extra, cwd=WEB, capture_output=True, text=True)
        if c.returncode != 0:
            out[key] = {"error": (c.stdout + c.stderr).strip()[-300:]}
            return
        j = json.load(open(os.path.join(run_dir, "compare", "compare.json")))
        out[key] = {"picture_difference": j["picture_difference"], "mean": j["mean"], "stations": {k: {m: round(v[m], 4) for m in ("diff", "tone", "ssim", "psnr")} for k, v in j["stations"].items()}}
        os.replace(os.path.join(run_dir, "compare", "compare.json"), os.path.join(run_dir, "compare", f"compare_{key}.json"))

    if not a.no_reference:
        if a.debug:
            ref = os.path.join(WEB, "reference", res["pack"], a.scene, f"debug{a.debug}")
            if os.path.isdir(ref):
                compare(["--reference", ref], "against_reference")
        else:
            compare([], "against_reference")
    if a.against:
        compare(["--against", os.path.join(WEB, "results", a.against)], "against_run")
        out["against_run"]["run"] = a.against

    os.makedirs(os.path.join(WEB, "far-results"), exist_ok=True)
    json.dump(out, open(os.path.join(WEB, "far-results", a.name + ".json"), "w"), indent=1)

    S = out["summary"]
    print(f"{a.name}: {a.scene} [{a.far}]")
    for n, s in out["stations"].items():
        passes = "  ".join(f"{k} {v:.3f}" for k, v in s["passes_ms"].items() if k not in ("environment", "present"))
        print(f"  {n:<7} GPU {s['gpu_ms'] or 0:6.2f} ms  fps {s['fps'] or 0:5.0f}  | {passes}")
    if out.get("path"):
        print(f"  path    GPU median {out['path']['gpu_ms']['median']:.2f} p95 {out['path']['gpu_ms']['p95']:.2f} ms  fps {out['path']['fps']:.0f}")
    st = next(iter(out["stations"].values()))["stats"] or {}
    print("  " + ", ".join(f"{k}: {v:g}" for k, v in st.items() if k.startswith("far")))
    for key in ("against_reference", "against_run"):
        if key in out and "picture_difference" in out[key]:
            per = "  ".join(f"{k} {v['diff']:.2f}" for k, v in out[key]["stations"].items())
            print(f"  {key}{' ' + out[key].get('run', '') if key == 'against_run' else ''}: {out[key]['picture_difference']:.3f}   ({per})")
        elif key in out:
            print(f"  {key}: {out[key]['error']}")
    print(f"  worst station GPU {S['stations_gpu_ms_worst']:.2f} ms, worst fps {S['stations_fps_worst']:.0f}")


if __name__ == "__main__":
    main()
