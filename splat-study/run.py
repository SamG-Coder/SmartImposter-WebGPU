"""Run a splats study plan in the browser under the GPU lock (as tools/run_bench.py does for the
benchmark), and collect its captures and timings in results/<run>/.

    python web/splat-study/run.py <plan name> [--scene 4m] [--run NAME]

The plan is harness/www/splat-plans/<plan name>.json (written by plans.py). The page is
harness/www/splats.html. Same browser, flags and throwaway profile as run_bench.py.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
WEB = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(WEB, "tools"))
import gpulock  # noqa: E402
import run_bench  # noqa: E402
import serve  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("plan")
    ap.add_argument("--scene", default="4m")
    ap.add_argument("--pack", default="temperate8")
    ap.add_argument("--run", default="")
    ap.add_argument("--timeout", type=float, default=1200.0)
    a = ap.parse_args()
    run = a.run or f"sp_{a.plan}_{a.scene}"
    results = os.path.join(WEB, "results")
    out_dir = os.path.join(results, run)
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

    srv, port = serve.start(0, None, results, on_save)
    exe = run_bench.find_browser()
    profile = os.path.join(results, "_profile_splats")
    shutil.rmtree(profile, ignore_errors=True)
    url = f"http://127.0.0.1:{port}/splats.html?pack={a.pack}&scene={a.scene}&plan={a.plan}.json&run={run}"
    flags = [
        f"--user-data-dir={profile}", "--no-first-run", "--no-default-browser-check", "--disable-sync",
        "--disable-extensions", "--disable-component-update", "--disable-features=Translate,msEdgeWelcomePage,msImplicitSignin",
        "--enable-webgpu-developer-features", "--force_high_performance_gpu",
        "--disable-backgrounding-occluded-windows", "--disable-renderer-backgrounding", "--disable-background-timer-throttling",
        "--window-position=40,40", "--window-size=1320,820", "--new-window", "--disable-gpu-vsync", "--disable-frame-rate-limit",
    ]
    print(url, flush=True)
    t0 = time.time()
    with gpulock.gpu_lock(f"splats study {run}"):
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
    r = json.load(open(os.path.join(out_dir, "results.json")))
    print(f"{run}: {len(r['items'])} items, {time.time() - t0:.0f} s")
    for it in r["items"]:
        g = it.get("gpu_ms") or {}
        sp = " ".join(f"{k}={v['median']:.2f}" for k, v in it["gpu_spans_ms"].items())
        print(f"  {it['name']:<28} GPU {g.get('median', 0):6.2f}  {sp}   points {it['stats'].get('points drawn', 0):,.0f}")


if __name__ == "__main__":
    main()
