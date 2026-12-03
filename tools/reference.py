"""Desktop reference pictures: the ray-traced engine at the benchmark's camera stations.

    python tools/reference.py bake
        The first desktop run in the staging folder: bakes the impostor atlases of the staged
        species into <stage>/assets/cache/impostors (the export's `pack` step reads them there).

    python tools/reference.py capture --pack packs/temperate8 --scene 4m [--frames 64]
        Every station of the pack's protocol, with the scene's forest, to
        reference/<pack>/<scene>/<station>.png, and what was run to reference.json beside them.

The engine always runs in the staging folder (web/stage), never in the shared assets: it prunes
its atlas and forest caches down to what the current scene uses. It runs under the GPU lock and
not at all while another copy of it is running.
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

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXE = os.environ.get("SI_DESKTOP_EXE", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "desktop", "target", "release", "smart_imposter.exe"))
DLSS = os.environ.get("SI_DLSS_DIR", r"D:\SmartImposter\assets\dlss")
# every species pack in the staging folder (file name contains one of these): passed to the
# engine and to the export alike, so both grow the same forest
SPECIES = "Tree_,Shrub_,Wild_Grass"
# what a reference run adds to the engine's defaults: no drifting cloud shadows (the browser has
# no clouds; the sky keeps the engine's painted cumulus)
EXTRA = ["--clouds", "off"]


def run_engine(stage, args, what, log_path):
    if not os.path.exists(EXE):
        sys.exit(f"desktop engine not found: {EXE} (set SI_DESKTOP_EXE)")
    if gpulock.desktop_engine_running():
        sys.exit("a copy of the desktop engine is already running: not starting another")
    env = dict(os.environ)
    if os.path.isdir(DLSS):
        env["SI_DLSS_DIR"] = DLSS
    cmd = [EXE] + args
    print("in", stage, "\n ", " ".join(f'"{a}"' if (" " in a or ";" in a) else a for a in cmd), flush=True)
    os.makedirs(os.path.dirname(log_path), exist_ok=True)
    with gpulock.gpu_lock(what):
        stop = threading.Event()

        def keep():
            while not stop.wait(60.0):
                gpulock.touch()

        threading.Thread(target=keep, daemon=True).start()
        t0 = time.time()
        with open(log_path, "w", encoding="utf8", errors="replace") as log:
            p = subprocess.run(cmd, cwd=stage, env=env, stdout=log, stderr=subprocess.STDOUT)
        stop.set()
    out = open(log_path, encoding="utf8", errors="replace").read()
    print(f"  exit {p.returncode} after {time.time() - t0:.0f} s; log: {log_path}")
    if p.returncode != 0:
        print(out[-3000:])
        sys.exit("the desktop engine failed")
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("cmd", choices=["bake", "capture"])
    ap.add_argument("--stage", default=os.environ.get("SI_WEB_STAGE") or os.path.join(WEB, "stage"), help="the staging folder (default web/stage or SI_WEB_STAGE)")
    ap.add_argument("--pack", default=os.path.join(os.environ.get("SI_WEB_PACKS") or os.path.join(WEB, "packs"), "temperate8"), help="the pack's folder (default <web/packs or SI_WEB_PACKS>/temperate8)")
    ap.add_argument("--scene", default="4m")
    ap.add_argument("--frames", type=int, default=64, help="frames accumulated per station")
    ap.add_argument("--stations", default="", help="only these (comma separated)")
    ap.add_argument("--debug", type=int, default=0, help="a debug view (the engine's --debug: 2 normals, 3 albedo, 4 occlusion, 5 sun visibility); goes to .../<scene>/debug<N>")
    ap.add_argument("--out", default="", help="default reference/<pack>/<scene>")
    a = ap.parse_args()
    stage = os.path.abspath(a.stage)
    logs = os.path.join(WEB, "results", "logs")

    if a.cmd == "bake":
        shot = os.path.join(WEB, "results", "_bake", "bake.png")
        out = run_engine(stage, ["--size", "1280x720", "--species", SPECIES, "--radius", "400", "--frames", "4",
                                 "--views", "0,1.8,0,0,3", "--shot", shot] + EXTRA, "desktop bake", os.path.join(logs, "bake.log"))
        for line in out.splitlines():
            if line.startswith(("Baked", "Impostor", "Catalog", "World:")):
                print("  " + line)
        return

    pack_dir = os.path.abspath(a.pack)
    pack = json.load(open(os.path.join(pack_dir, "pack.json")))
    scene = next((s for s in pack["scenes"] if s["name"] == a.scene), None)
    if scene is None:
        sys.exit(f"no scene {a.scene} in {pack_dir} ({', '.join(s['name'] for s in pack['scenes'])})")
    only = [s for s in a.stations.split(",") if s]
    stations = [s for s in pack["stations"] if not only or s["name"] in only]
    w, h = pack["camera"]["resolution"]
    out_dir = os.path.abspath(a.out) if a.out else os.path.join(WEB, "reference", pack["name"], a.scene)
    if a.debug and not a.out:
        out_dir = os.path.join(out_dir, f"debug{a.debug}")
    os.makedirs(out_dir, exist_ok=True)
    tmp = os.path.join(WEB, "results", "_ref_tmp")
    shutil.rmtree(tmp, ignore_errors=True)
    os.makedirs(tmp)
    # (a view's sixth and seventh numbers: mesh distance, unchanged, and the debug view)
    views = ";".join(",".join(f"{v:g}" for v in s["view"]) + (f",-1,{a.debug}" if a.debug else "") for s in stations)
    args = ["--size", f"{w}x{h}", "--species", pack.get("species_filter") or SPECIES, "--frames", str(a.frames),
            "--views", views, "--shot", os.path.join(tmp, "ref.png")] + scene["desktop_args"] + EXTRA
    if pack.get("biome") and pack["biome"] != "temperate":
        args += ["--biome", pack["biome"]]
    out = run_engine(stage, args, f"desktop reference {a.scene}", os.path.join(logs, f"reference_{a.scene}.log"))
    facts = [line for line in out.splitlines() if line.startswith(("World:", "Placed", "Forest growth", "Catalog:", "  Tree_", "  Shrub_", "  Wild_"))]
    for line in facts:
        print("  " + line)
    for k, s in enumerate(stations):
        src = os.path.join(tmp, f"ref_{k}.png")
        if not os.path.exists(src):
            sys.exit(f"the engine wrote no picture for station {s['name']}")
        shutil.move(src, os.path.join(out_dir, s["name"] + ".png"))
    meta_path = os.path.join(out_dir, "reference.json")
    meta = json.load(open(meta_path)) if os.path.exists(meta_path) else {"stations": {}}
    meta.update({
        "engine": EXE,
        "engine_built": time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(os.path.getmtime(EXE))),
        "captured": time.strftime("%Y-%m-%d %H:%M:%S"),
        "args": args,
        "frames": a.frames,
        "scene": a.scene,
        "debug": a.debug,
        "pack_world_code": pack.get("world_code"),
        "engine_output": facts,
    })
    for s in stations:
        meta["stations"][s["name"]] = {"view": s["view"]}
    json.dump(meta, open(meta_path, "w"), indent=1)
    print("reference pictures in", out_dir)


if __name__ == "__main__":
    main()
