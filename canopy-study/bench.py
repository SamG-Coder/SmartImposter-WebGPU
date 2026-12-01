"""Run the canopy technique's experiments: tools/run_bench.py with two more things, the
technique's switches (`--canopy shadow-2_thin-0`, passed on in the page's address) and a pack
folder of the study's own (`--packs results/packs --pack shadow`, made by views.py pack).

    python bench.py --run c01_shadow --scene 1m --canopy shadow-2_thin-0 [--no-path] [--debug 5]
    python bench.py --run s_shadow --pack shadow --packs results/packs --scene 4m --no-path --frames 20

Results go to web/results/<run>/ as run_bench.py's do (results.json, one capture per station),
so tools/compare.py reads them. Takes the GPU lock for the run.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import threading
import time

import siweb

sys.path.insert(0, os.path.join(siweb.WEB, "tools"))
import gpulock  # noqa: E402
import run_bench  # noqa: E402
import serve  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--run", required=True)
    ap.add_argument("--technique", default="canopy")
    ap.add_argument("--canopy", default="", help="the technique's switches: key-value pairs joined by _")
    ap.add_argument("--scene", default="1m")
    ap.add_argument("--pack", default="temperate8")
    ap.add_argument("--packs", default=None)
    ap.add_argument("--stations", default="")
    ap.add_argument("--no-path", action="store_true")
    ap.add_argument("--frames", type=int, default=0)
    ap.add_argument("--warmup", type=int, default=-1)
    ap.add_argument("--debug", type=int, default=0)
    ap.add_argument("--timeout", type=float, default=900.0)
    a = ap.parse_args()

    results = os.path.join(siweb.WEB, "results")
    out_dir = os.path.join(results, a.run)
    shutil.rmtree(out_dir, ignore_errors=True)
    os.makedirs(out_dir)
    done = threading.Event()
    state = {"error": None}

    def on_save(name, path):
        if name.endswith("/done.txt"):
            done.set()
        elif name.endswith("/error.txt"):
            state["error"] = open(path, encoding="utf8", errors="replace").read()
            done.set()

    packs = os.path.abspath(a.packs) if a.packs else None
    srv, port = serve.start(0, packs, results, on_save)
    exe = run_bench.find_browser()
    profile = os.path.join(results, "_profile_canopy")
    shutil.rmtree(profile, ignore_errors=True)
    query = f"pack={a.pack}&scene={a.scene}&technique={a.technique}&bench=1&run={a.run}&unthrottled=1"
    if a.canopy:
        query += f"&canopy={a.canopy}"
    if a.stations:
        query += f"&stations={a.stations}"
    if a.no_path:
        query += "&path=0"
    if a.frames:
        query += f"&frames={a.frames}"
    if a.warmup >= 0:
        query += f"&warmup={a.warmup}"
    if a.debug:
        query += f"&debug={a.debug}"
    url = f"http://127.0.0.1:{port}/?{query}"
    flags = [
        f"--user-data-dir={profile}", "--no-first-run", "--no-default-browser-check", "--disable-sync",
        "--disable-extensions", "--disable-component-update", "--disable-features=Translate,msEdgeWelcomePage,msImplicitSignin",
        "--enable-webgpu-developer-features", "--force_high_performance_gpu",
        "--disable-backgrounding-occluded-windows", "--disable-renderer-backgrounding", "--disable-background-timer-throttling",
        "--window-position=60,60", "--window-size=1320,820", "--new-window", "--disable-gpu-vsync", "--disable-frame-rate-limit",
    ]
    print(url, flush=True)
    t0 = time.time()
    with gpulock.gpu_lock(f"canopy study: web run {a.run}"):
        proc = subprocess.Popen([exe] + flags + [f"--app={url}"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            while not done.wait(5.0):
                gpulock.touch()
                if time.time() - t0 > a.timeout:
                    state["error"] = f"no result after {a.timeout:.0f} s"
                    break
        finally:
            subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], capture_output=True)
            subprocess.run(["powershell", "-NoProfile", "-Command",
                            f"Get-CimInstance Win32_Process | Where-Object {{ $_.CommandLine -like '*{profile}*' }} | ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }}"],
                           capture_output=True)
    srv.shutdown()
    if state["error"]:
        print("FAILED:\n" + state["error"])
        sys.exit(1)
    res_path = os.path.join(out_dir, "results.json")
    r = json.load(open(res_path))
    r["canopy"] = a.canopy
    r["browser"] = {"exe": exe, "version": run_bench.browser_version(exe)}
    json.dump(r, open(res_path, "w"), indent=1)
    ms = lambda v: "   n/a" if v is None else f"{v:6.2f}"
    print(f"{a.run}: {r['trees']:,} trees, {time.time() - t0:.0f} s")
    for s in r["stations"]:
        g = s.get("gpu_ms") or {}
        spans = " ".join(f"{k} {v['median']:.2f}" for k, v in (s.get("gpu_spans_ms") or {}).items())
        print(f"  {s['name']:<16} GPU {ms(g.get('median'))} p95 {ms(g.get('p95'))}  CPU {ms(s['cpu_ms']['median'])}  fps {ms(s.get('fps'))}  [{spans}]  drawn {s['stats'].get('instances drawn', 0):,.0f}")
    if r.get("path"):
        g = r["path"].get("gpu_ms") or {}
        print(f"  {'path':<16} GPU {ms(g.get('median'))} p95 {ms(g.get('p95'))}  CPU {ms(r['path']['cpu_ms']['median'])}  fps {ms(r['path'].get('fps'))}")


if __name__ == "__main__":
    main()
