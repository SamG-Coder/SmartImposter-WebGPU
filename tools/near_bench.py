"""Run a near-field measurement page (harness/www/near.js) in the browser and collect its results.

    python tools/near_bench.py --run near_converge --test converge --scene 1m --args "stop=60&frames=64"
    python tools/near_bench.py --run near_pop --test motion --configs "dissolve:hard,taa:0;dissolve:frame,taa:1" --args "move=dolly&frames=240"

The same way tools/run_bench.py runs the benchmark: the harness's server on a free port, the GPU
lock, the machine's Chromium browser with a throwaway profile, and the page posts its results to
results/<run>/ (near.json, pictures). Nothing is downloaded.

--configs   sets of the technique's switches, `name:value,name:value;name:value`: each set is
            measured in turn in one page load
--args      further URL parameters for the test (near.js has the list)
--set       URL parameters the technique starts with (`leaf=blue&k=1`)
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gpulock  # noqa: E402
import run_bench  # noqa: E402
import serve  # noqa: E402

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--run", required=True)
    ap.add_argument("--test", required=True, choices=["converge", "motion"])
    ap.add_argument("--scene", default="1m")
    ap.add_argument("--pack", default="temperate8")
    ap.add_argument("--packs", default=None)
    ap.add_argument("--configs", default="")
    ap.add_argument("--args", default="")
    ap.add_argument("--set", default="")
    ap.add_argument("--debug", type=int, default=0)
    ap.add_argument("--timeout", type=float, default=1200.0)
    a = ap.parse_args()

    results = os.path.join(WEB, "results")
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

    srv, port = serve.start(0, a.packs, results, on_save)
    exe = run_bench.find_browser()
    profile = os.path.join(results, "_profile_near")
    shutil.rmtree(profile, ignore_errors=True)
    query = f"pack={a.pack}&scene={a.scene}&run={a.run}&test={a.test}"
    for extra in (a.set, a.args):
        if extra:
            query += "&" + extra
    if a.configs:
        query += "&configs=" + a.configs
    if a.debug:
        query += f"&debug={a.debug}"
    url = f"http://127.0.0.1:{port}/near.html?{query}"
    flags = [
        f"--user-data-dir={profile}", "--no-first-run", "--no-default-browser-check", "--disable-sync",
        "--disable-extensions", "--disable-component-update", "--disable-features=Translate,msEdgeWelcomePage,msImplicitSignin",
        "--enable-webgpu-developer-features", "--force_high_performance_gpu",
        "--disable-backgrounding-occluded-windows", "--disable-renderer-backgrounding", "--disable-background-timer-throttling",
        "--window-position=40,40", "--window-size=1320,820", "--new-window", "--disable-gpu-vsync", "--disable-frame-rate-limit",
    ]
    print(url, flush=True)
    t0 = time.time()
    with gpulock.gpu_lock(f"near measurement {a.run}"):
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
    r = json.load(open(os.path.join(out_dir, "near.json")))
    print(f"{a.run}: {a.test}, {time.time() - t0:.0f} s")
    for res in r["results"]:
        print(" ", res["config"])
        if a.test == "converge":
            for c in res["checks"]:
                print(f"    {c['still_frames']:4d} still frames: shown - average  mean {c['mean_abs_levels']:.4f} max {c['max_abs_levels']:.3f} levels   (linear: mean {c['mean_abs_linear']:.2e} max {c['max_abs_linear']:.2e}, picture mean {c['mean_radiance']:.3f})")
        else:
            print(f"    frame to frame: median {res['frame_diff_median']:.3f}  p95 {res['frame_diff_p95']:.3f}  max {res['frame_diff_max']:.3f} (frame {res['frame_diff_max_at']})  pop {res['pop']:.3f}  changed pixels {res['changed_pixels_median'] * 100:.2f}%"
                  f"   last moving against held {res['last_moving_frame_against_held']}")
            print(f"    shrunk 16x: frame to frame median {res['tone_diff_median']:.3f} max {res['tone_diff_max']:.3f}; largest block median {res['block_max_median']:.2f} max {res['block_max']:.2f} levels")
            print(f"    mesh triangles mean {res['mesh_triangles_mean'] / 1e6:.1f} M max {res['mesh_triangles_max'] / 1e6:.1f} M   gather CPU mean {res['gather_ms_mean']:.2f} ms max {res['gather_ms_max']:.2f} ms")
    print("results:", out_dir)


if __name__ == "__main__":
    main()
