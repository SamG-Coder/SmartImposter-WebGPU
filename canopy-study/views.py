"""The canopy study's own cameras, and the two things that draw them: the desktop engine and the
web harness.

A view set is a JSON file in results/specs/<set>.json:
    { "scene": "1m", "sun": [azimuth, elevation], "views": [ { "name", "cam": [x, y, z, yaw, pitch],
      "debug": N (desktop only; 0 = the picture), ...whatever the maker wants to remember } ] }

    python views.py make-stand   --sun 35,38            the flat stands, a sweep of view directions
    python views.py make-shadow                          one piece of forest from 0.5, 2 and 8 km
    python views.py desktop <set> [--frames 32] [--dlss dlaa]
        the desktop engine's pictures of the set, to results/desktop/<set>/<name>.png
    python views.py pack <set> [--debug-of name]
        a pack folder for the harness with the set's cameras as its stations and the set's sun:
        results/packs/<set>/ (the big files are hard links to the real pack's, pack.json is new)

The desktop engine only ever runs in the staging folder (SI_WEB_STAGE), under the GPU lock, and
never beside another copy of itself (it waits).
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import threading
import time

import numpy as np

import siweb

sys.path.insert(0, os.path.join(siweb.WEB, "tools"))
import gpulock  # noqa: E402

EXE = os.environ.get("SI_DESKTOP_EXE", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "desktop", "target", "release", "smart_imposter.exe"))
DLSS = os.environ.get("SI_DLSS_DIR", r"D:\SmartImposter\assets\dlss")
SPECS = os.path.join(siweb.OUT, "specs")

# The flat stands (found by stand.py): centre x, z and what grows there.
STANDS = {
    "mixed": (-2200.0, -1800.0),   # pine, birch, some oak and beech (and hazel under them)
    "beech": (-2100.0, 1900.0),    # nearly pure beech, closed
}
STAND_DISTANCE = 800.0  # camera to the stand's centre: beyond the hazel's draw distance (650 m)
SWEEP = [(3, 0), (25, 0), (45, 0), (60, 0), (72, 0), (25, 90), (45, 90), (60, 90), (72, 90), (25, 180), (45, 180), (60, 180), (72, 180)]


def look_at_cam(target, zenith_deg, azimuth_deg, distance):
    """The camera `distance` from `target` in the direction with that zenith angle and azimuth
    (the sun's convention: from -z towards +x), looking at the target."""
    th, az = np.radians(zenith_deg), np.radians(azimuth_deg)
    d = np.array([np.sin(th) * np.sin(az), np.cos(th), -np.sin(th) * np.cos(az)])
    p = np.asarray(target) + d * distance
    return [float(p[0]), float(p[1]), float(p[2]), float((azimuth_deg + 180.0) % 360.0), float(zenith_deg - 90.0)]


def save_spec(name, spec):
    os.makedirs(SPECS, exist_ok=True)
    path = os.path.join(SPECS, name + ".json")
    json.dump(spec, open(path, "w"), indent=1)
    print("wrote", path, f"({len(spec['views'])} views)")


def load_spec(name):
    return json.load(open(os.path.join(SPECS, name + ".json")))


def make_stand(sun, debugs):
    T = siweb.Terrain()
    az, el = sun
    views = []
    for stand, (cx, cz) in STANDS.items():
        target = [cx, float(T.height(cx, cz)) + 8.0, cz]
        cams = [(zen, rel) for zen, rel in SWEEP]
        cams.append((90.0 - el, 0))  # the hotspot: the sun straight behind the viewer
        for zen, rel in cams:
            cam = look_at_cam(target, zen, az + rel, STAND_DISTANCE)
            above = cam[1] - float(T.surface(cam[0], cam[2]))
            if above < 30.0:
                print(f"skipped {stand} zenith {zen} azimuth {rel}: the camera would be {above:.0f} m over the ground")
                continue
            for dbg in debugs:
                views.append({"name": f"{stand}_z{zen:02.0f}_a{rel:03d}_d{dbg}", "cam": cam, "debug": dbg, "stand": stand, "target": target,
                              "view_zenith": zen, "rel_azimuth": rel})
    save_spec(f"stand_s{az:.0f}_{el:.0f}", {"scene": "1m", "sun": [az, el], "views": views})


def make_shadow(sun):
    T = siweb.Terrain()
    tx, tz = 1500.0, -1700.0
    target = [tx, float(T.height(tx, tz)), tz]
    views = []
    for dist, zen in ((500.0, 62.0), (2000.0, 70.0), (8000.0, 78.0)):
        cam = look_at_cam(target, zen, 225.0, dist)
        above = cam[1] - float(T.surface(cam[0], cam[2]))
        for dbg in (0, 5, 1):
            views.append({"name": f"shadow_{dist / 1000:g}km_d{dbg}", "cam": cam, "debug": dbg, "distance": dist, "target": target, "above_ground": above})
        print(f"{dist:6.0f} m: camera {above:.0f} m over the ground")
    save_spec("shadow", {"scene": "4m", "sun": list(sun), "views": views})


def run_desktop(set_name, frames, dlss, extra):
    spec = load_spec(set_name)
    pack = siweb.load_pack()
    scene = next(s for s in pack["scenes"] if s["name"] == spec["scene"])
    stage = os.environ.get("SI_WEB_STAGE") or os.path.join(siweb.WEB, "stage")
    if not os.path.isdir(os.path.join(stage, "assets")):
        sys.exit(f"no staging folder at {stage} (set SI_WEB_STAGE)")
    T = siweb.Terrain()
    out_dir = os.path.join(siweb.OUT, "desktop", set_name)
    tmp = os.path.join(out_dir, "_tmp")
    shutil.rmtree(tmp, ignore_errors=True)
    os.makedirs(tmp)
    vs = []
    for v in spec["views"]:
        c = v["cam"]
        above = c[1] - float(T.surface(c[0], c[2]))
        vs.append(",".join(f"{x:.6g}" for x in (c[0], above, c[2], c[3], c[4])) + f",-1,{v.get('debug', 0)}")
    w, h = pack["camera"]["resolution"]
    args = ["--size", f"{w}x{h}", "--species", pack.get("species_filter") or "Tree_,Shrub_,Wild_Grass", "--frames", str(frames),
            "--views", ";".join(vs), "--shot", os.path.join(tmp, "v.png"), "--clouds", "off",
            "--sun", f"{spec['sun'][0]:g},{spec['sun'][1]:g}"] + scene["desktop_args"] + (["--dlss", dlss] if dlss else []) + extra
    env = dict(os.environ)
    if os.path.isdir(DLSS):
        env["SI_DLSS_DIR"] = DLSS
    log_path = os.path.join(out_dir, "engine.log")
    with gpulock.gpu_lock(f"canopy study: desktop views {set_name}"):
        while gpulock.desktop_engine_running():
            print("another copy of the desktop engine is running: waiting", flush=True)
            gpulock.touch()
            time.sleep(10.0)
        stop = threading.Event()
        threading.Thread(target=lambda: [gpulock.touch() for _ in iter(lambda: stop.wait(60.0), True)], daemon=True).start()
        t0 = time.time()
        with open(log_path, "w", encoding="utf8", errors="replace") as log:
            p = subprocess.run([EXE] + args, cwd=stage, env=env, stdout=log, stderr=subprocess.STDOUT)
        stop.set()
    print(f"engine exit {p.returncode} after {time.time() - t0:.0f} s; log {log_path}")
    if p.returncode != 0:
        print(open(log_path, encoding="utf8", errors="replace").read()[-3000:])
        sys.exit("the desktop engine failed")
    missing = 0
    for k, v in enumerate(spec["views"]):
        src = os.path.join(tmp, f"v_{k}.png")
        if os.path.exists(src):
            shutil.move(src, os.path.join(out_dir, v["name"] + ".png"))
        else:
            missing += 1
    shutil.rmtree(tmp, ignore_errors=True)
    json.dump({"engine": EXE, "args": args, "frames": frames, "captured": time.strftime("%Y-%m-%d %H:%M:%S"), "spec": spec}, open(os.path.join(out_dir, "desktop.json"), "w"), indent=1)
    print(f"{len(spec['views']) - missing} pictures in {out_dir}" + (f" ({missing} missing)" if missing else ""))


def make_pack(set_name, only_debug):
    """A pack for the harness whose stations are the set's cameras (one per camera: the debug
    view is the run's, not the station's) and whose light is the set's sun."""
    spec = load_spec(set_name)
    src = siweb.pack_dir()
    pack = siweb.load_pack()
    dst = os.path.join(siweb.OUT, "packs", set_name)
    os.makedirs(dst, exist_ok=True)
    for f in os.listdir(src):
        if f == "pack.json" or f.endswith(".mtree") or f.startswith("tex_"):
            continue
        if not os.path.exists(os.path.join(dst, f)):
            os.link(os.path.join(src, f), os.path.join(dst, f))
    T = siweb.Terrain()
    stations, seen = [], set()
    for v in spec["views"]:
        if only_debug is not None and v.get("debug", 0) != only_debug:
            continue
        base = v["name"].rsplit("_d", 1)[0]
        if base in seen:
            continue
        seen.add(base)
        c = v["cam"]
        stations.append({"name": base, "about": "canopy study", "cam": c, "view": [c[0], c[1] - float(T.surface(c[0], c[2])), c[2], c[3], c[4]]})
    pack["stations"] = stations
    pack["name"] = set_name
    pack["light"]["sun_azimuth_deg"], pack["light"]["sun_elevation_deg"] = spec["sun"]
    pack["path"] = pack["path"][:2]
    json.dump(pack, open(os.path.join(dst, "pack.json"), "w"))
    print(f"pack {dst}: {len(stations)} stations, sun {spec['sun']}")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("cmd", choices=["make-stand", "make-shadow", "desktop", "pack"])
    ap.add_argument("set", nargs="?")
    ap.add_argument("--sun", default="35,38")
    ap.add_argument("--debugs", default="1,5,10,0")
    ap.add_argument("--frames", type=int, default=32)
    ap.add_argument("--dlss", default="dlaa")
    ap.add_argument("--only-debug", type=int, default=None)
    ap.add_argument("extra", nargs="*")
    a = ap.parse_args()
    sun = [float(x) for x in a.sun.split(",")]
    if a.cmd == "make-stand":
        make_stand(sun, [int(x) for x in a.debugs.split(",")])
    elif a.cmd == "make-shadow":
        make_shadow(sun)
    elif a.cmd == "desktop":
        run_desktop(a.set, a.frames, a.dlss, a.extra)
    else:
        make_pack(a.set, a.only_debug)


if __name__ == "__main__":
    main()
