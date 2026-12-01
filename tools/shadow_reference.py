"""Extra desktop reference pictures for the shadow experiments (web/RESULTS-shadows.md).

    python tools/shadow_reference.py --scene 1m --debug 5 --lod 0 --name debug5_imp
        the sun-shadow term with the mesh distance at 0: every plant an impostor, so the shadow
        term is the impostor march's alone (what the web technique ports)
    python tools/shadow_reference.py --scene 1m --debug 1 --name debug1
        the LOD view: which pixels are terrain (grey), impostors (red), meshes (green)
    python tools/shadow_reference.py --scene 1m --debug 5 --frames 16 --name debug5_f16
        fewer accumulated frames: how much of a difference is the reference's own noise

Pictures go to reference/<pack>/<scene>/<name>/<station>.png. Runs the engine exactly as
tools/reference.py does (in the staging folder, under the GPU lock); only the views' sixth
number (the mesh distance) and seventh (the debug view) are set here.
"""
import argparse
import json
import os
import shutil
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import reference  # noqa: E402

WEB = reference.WEB


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--stage", default=os.environ.get("SI_WEB_STAGE") or os.path.join(WEB, "stage"))
    ap.add_argument("--pack", default=os.path.join(os.environ.get("SI_WEB_PACKS") or os.path.join(WEB, "packs"), "temperate8"))
    ap.add_argument("--scene", default="1m")
    ap.add_argument("--frames", type=int, default=64)
    ap.add_argument("--stations", default="")
    ap.add_argument("--debug", type=int, default=5)
    ap.add_argument("--lod", type=float, default=-1.0, help="mesh distance in metres (-1: the engine's default, 50)")
    ap.add_argument("--name", required=True, help="folder under reference/<pack>/<scene>/")
    a = ap.parse_args()

    pack_dir = os.path.abspath(a.pack)
    pack = json.load(open(os.path.join(pack_dir, "pack.json")))
    scene = next((s for s in pack["scenes"] if s["name"] == a.scene), None)
    if scene is None:
        sys.exit(f"no scene {a.scene} in {pack_dir}")
    only = [s for s in a.stations.split(",") if s]
    stations = [s for s in pack["stations"] if not only or s["name"] in only]
    w, h = pack["camera"]["resolution"]
    out_dir = os.path.join(WEB, "reference", pack["name"], a.scene, a.name)
    os.makedirs(out_dir, exist_ok=True)
    tmp = os.path.join(WEB, "results", "_ref_tmp")
    shutil.rmtree(tmp, ignore_errors=True)
    os.makedirs(tmp)
    views = ";".join(",".join(f"{v:g}" for v in s["view"]) + f",{a.lod:g},{a.debug}" for s in stations)
    args = ["--size", f"{w}x{h}", "--species", pack.get("species_filter") or reference.SPECIES, "--frames", str(a.frames),
            "--views", views, "--shot", os.path.join(tmp, "ref.png")] + scene["desktop_args"] + reference.EXTRA
    reference.run_engine(os.path.abspath(a.stage), args, f"desktop shadow reference {a.scene} {a.name}", os.path.join(WEB, "results", "logs", f"shadow_reference_{a.scene}_{a.name}.log"))
    for k, s in enumerate(stations):
        src = os.path.join(tmp, f"ref_{k}.png")
        if not os.path.exists(src):
            sys.exit(f"the engine wrote no picture for station {s['name']}")
        shutil.move(src, os.path.join(out_dir, s["name"] + ".png"))
    json.dump({"engine": reference.EXE, "captured": time.strftime("%Y-%m-%d %H:%M:%S"), "args": args, "frames": a.frames, "scene": a.scene,
               "debug": a.debug, "mesh_distance": a.lod, "stations": {s["name"]: {"view": s["view"]} for s in stations}},
              open(os.path.join(out_dir, "reference.json"), "w"), indent=1)
    print("reference pictures in", out_dir)


if __name__ == "__main__":
    main()
