"""Run a benchmark in the browser without a person, and collect its results and captures.

    python tools/run_bench.py --technique baseline --scene 4m [--run NAME] [--stations a,b] [--no-path]

Starts the harness's server, takes the GPU lock, opens the page in the machine's Chromium browser
(Edge or Chrome, found on disk; a fresh throwaway profile in results/_profile, so the user's own
browser session is not touched), waits until the page has posted results.json and its captures
to results/<run>/, closes the browser, releases the lock, and prints the summary.

Nothing is downloaded and no browser driver is used: the page drives itself (?bench=1) and posts
what it measured to the server.

Browser flags, and why:
  --enable-webgpu-developer-features   timestamp queries at full resolution (the default rounds
                                       them to 100 microseconds)
  --disable-gpu-vsync --disable-frame-rate-limit
                                       frames as fast as they come, so "fps" is a measured rate,
                                       not the display's refresh
  --disable-backgrounding-occluded-windows, --disable-renderer-backgrounding,
  --disable-background-timer-throttling
                                       the run does not slow down when the window is covered
  --force_high_performance_gpu         the discrete card on a machine with two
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
import serve  # noqa: E402

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

BROWSERS = [
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    os.path.expandvars(r"%LOCALAPPDATA%\Google\Chrome\Application\chrome.exe"),
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
]


def find_browser():
    env = os.environ.get("SI_BROWSER")
    if env:
        return env
    for p in BROWSERS:
        if os.path.exists(p):
            return p
    sys.exit("no Chromium browser found (looked for Chrome and Edge); set SI_BROWSER to its executable")


def browser_version(exe):
    try:
        out = subprocess.run(["powershell", "-NoProfile", "-Command", f"(Get-Item '{exe}').VersionInfo.ProductVersion"], capture_output=True, text=True, timeout=20).stdout.strip()
        return out or "?"
    except (OSError, subprocess.SubprocessError):
        return "?"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--technique", default="baseline")
    ap.add_argument("--scene", default="4m")
    ap.add_argument("--pack", default="temperate8")
    ap.add_argument("--packs", default=None, help="folder that holds the packs (default web/packs or SI_WEB_PACKS)")
    ap.add_argument("--site", default=None, help="benchmark a built site folder (tools/build_site.py) as it is served: its own pages, WebAssembly and compressed pack")
    ap.add_argument("--run", default="", help="results folder name (default <technique>_<scene>)")
    ap.add_argument("--stations", default="", help="only these stations (comma separated)")
    ap.add_argument("--no-path", action="store_true", help="stations only, not the camera path")
    ap.add_argument("--frames", type=int, default=0, help="frames measured per station (default: the protocol's)")
    ap.add_argument("--debug", type=int, default=0, help="a debug view instead of the picture (2 normals, 3 albedo, 4 occlusion, 5 sun visibility, 10 diffuse)")
    ap.add_argument("--timeout", type=float, default=900.0)
    ap.add_argument("--throttled", action="store_true", help="leave the browser's frame rate limit on (fps then reads the display's refresh rate)")
    ap.add_argument("--keep-open", action="store_true", help="leave the browser open at the end")
    a = ap.parse_args()

    run = a.run or f"{a.technique}_{a.scene}" + (f"_debug{a.debug}" if a.debug else "")
    results = os.path.join(WEB, "results")
    out_dir = os.path.join(results, run)
    shutil.rmtree(out_dir, ignore_errors=True)
    os.makedirs(out_dir)
    if not a.site and not os.path.exists(os.path.join(WEB, "harness", "pkg", "si_web_harness_bg.wasm")):
        sys.exit("the harness is not built: python tools/build.py")

    done = threading.Event()
    state = {"error": None}

    def on_save(name, path):
        if name.endswith("/done.txt"):
            done.set()
        elif name.endswith("/error.txt"):
            state["error"] = open(path, encoding="utf8", errors="replace").read()
            done.set()

    srv, port = serve.start(0, a.packs, results, on_save, site=a.site)
    exe = find_browser()
    profile = os.path.join(results, "_profile")
    shutil.rmtree(profile, ignore_errors=True)
    query = f"pack={a.pack}&scene={a.scene}&technique={a.technique}&bench=1&run={run}"
    if a.stations:
        query += f"&stations={a.stations}"
    if a.no_path:
        query += "&path=0"
    if a.frames:
        query += f"&frames={a.frames}"
    if a.debug:
        query += f"&debug={a.debug}"
    if not a.throttled:
        query += "&unthrottled=1"
    url = f"http://127.0.0.1:{port}/{'bench.html' if a.site else ''}?{query}"
    flags = [
        f"--user-data-dir={profile}", "--no-first-run", "--no-default-browser-check", "--disable-sync",
        "--disable-extensions", "--disable-component-update", "--disable-features=Translate,msEdgeWelcomePage,msImplicitSignin",
        "--enable-webgpu-developer-features", "--force_high_performance_gpu",
        "--disable-backgrounding-occluded-windows", "--disable-renderer-backgrounding", "--disable-background-timer-throttling",
        "--window-position=40,40", "--window-size=1320,820", "--new-window",
    ]
    if not a.throttled:
        flags += ["--disable-gpu-vsync", "--disable-frame-rate-limit"]
    print(f"{os.path.basename(exe)} {browser_version(exe)}: {url}", flush=True)

    t0 = time.time()
    with gpulock.gpu_lock(f"web benchmark {run}"):
        proc = subprocess.Popen([exe] + flags + [f"--app={url}"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            while not done.wait(5.0):
                gpulock.touch()
                if time.time() - t0 > a.timeout:
                    state["error"] = f"no result after {a.timeout:.0f} s"
                    break
        finally:
            if not a.keep_open:
                subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], capture_output=True)
                # (the first process hands over to the browser process it starts: close that too)
                subprocess.run(["powershell", "-NoProfile", "-Command",
                                f"Get-CimInstance Win32_Process | Where-Object {{ $_.CommandLine -like '*{profile}*' }} | ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }}"],
                               capture_output=True)
    srv.shutdown()
    if state["error"]:
        print("FAILED:\n" + state["error"])
        sys.exit(1)

    res_path = os.path.join(out_dir, "results.json")
    r = json.load(open(res_path))
    r["browser"] = {"exe": exe, "version": browser_version(exe), "flags": [f for f in flags if "user-data-dir" not in f]}
    json.dump(r, open(res_path, "w"), indent=1)
    ms = lambda v: "   n/a" if v is None else f"{v:6.2f}"
    print(f"\n{r['technique']} / {r['scene']}: {r['trees']:,} trees ({r['plants']:,} plants), {r['resolution'][0]}x{r['resolution'][1]}, {time.time() - t0:.0f} s")
    print(f"  {'station':<10} {'GPU ms':>7} {'p95':>7} {'CPU ms':>7} {'fps':>7}")
    for s in r["stations"]:
        g = s.get("gpu_ms") or {}
        print(f"  {s['name']:<10} {ms(g.get('median'))} {ms(g.get('p95'))}  {ms(s['cpu_ms']['median'])} {ms(s.get('fps'))}")
    if r.get("path"):
        g = r["path"].get("gpu_ms") or {}
        print(f"  {'path':<10} {ms(g.get('median'))} {ms(g.get('p95'))}  {ms(r['path']['cpu_ms']['median'])} {ms(r['path'].get('fps'))}")
    if not r.get("gpu_timing"):
        print("  (no GPU times: the browser gave no timestamp-query feature)")
    print("results:", res_path)


if __name__ == "__main__":
    main()
