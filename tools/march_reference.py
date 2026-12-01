"""Desktop pictures to compare the "march" technique with like for like.

    python tools/march_reference.py NAME --scene 4m [--lod 0] [--debug 3] [--dlss off] [--frames 256]
                                    [--stations a,b] [--extra "--ss 1"]

The same engine, staging folder, forest and stations as tools/reference.py (whose run_engine this
uses: the GPU lock, never two engines at once, never in the shared assets), with three things a
march comparison needs and reference.py does not offer:

  --lod M     the distance to which the engine draws meshes (its --views sixth number). 0 turns
              every plant into its impostor, which is what the march draws.
  --debug N   one quantity instead of the picture: 2 shading normal, 3 albedo, 5 sun visibility,
              10 diffuse light.
  --dlss off  the engine's own mean of its frames while the camera is still (its default,
              DLSS Ray Reconstruction from a 1280 x 720 render, keeps its own history instead).

Pictures go to results/march_ref/<scene>/NAME/<station>.png with reference.json beside them.
"""
import argparse
import json
import os
import shutil
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import reference  # noqa: E402

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("name")
    ap.add_argument("--scene", default="4m")
    ap.add_argument("--stage", default=os.environ.get("SI_WEB_STAGE") or os.path.join(WEB, "stage"))
    ap.add_argument("--pack", default=os.path.join(os.environ.get("SI_WEB_PACKS") or os.path.join(WEB, "packs"), "temperate8"))
    ap.add_argument("--lod", type=float, default=-1.0, help="mesh distance in metres (-1: the engine's 50)")
    ap.add_argument("--debug", type=int, default=0)
    ap.add_argument("--dlss", default="", help="off, dlaa, quality ... (default: the engine's, quality)")
    ap.add_argument("--frames", type=int, default=64)
    ap.add_argument("--stations", default="")
    ap.add_argument("--extra", default="", help="more engine arguments, space separated")
    a = ap.parse_args()

    pack = json.load(open(os.path.join(os.path.abspath(a.pack), "pack.json")))
    scene = next(s for s in pack["scenes"] if s["name"] == a.scene)
    only = [s for s in a.stations.split(",") if s]
    stations = [s for s in pack["stations"] if not only or s["name"] in only]
    w, h = pack["camera"]["resolution"]
    out_dir = os.path.join(WEB, "results", "march_ref", a.scene, a.name)
    os.makedirs(out_dir, exist_ok=True)
    tmp = os.path.join(WEB, "results", "_march_ref_tmp")
    shutil.rmtree(tmp, ignore_errors=True)
    os.makedirs(tmp)
    # a view: x, height above the ground, z, yaw, pitch, mesh distance, debug view (-1: unchanged)
    views = ";".join(",".join(f"{v:g}" for v in s["view"]) + f",{a.lod:g},{a.debug if a.debug else -1}" for s in stations)
    args = ["--size", f"{w}x{h}", "--species", pack.get("species_filter") or reference.SPECIES, "--frames", str(a.frames),
            "--views", views, "--shot", os.path.join(tmp, "ref.png")] + scene["desktop_args"] + reference.EXTRA
    if a.dlss:
        args += ["--dlss", a.dlss]
    args += [x for x in a.extra.split(" ") if x]
    # (another session's engine may be running: wait for it rather than give up)
    waited = time.time()
    while reference.gpulock.desktop_engine_running():
        if time.time() - waited > 1800:
            sys.exit("another copy of the desktop engine has been running for half an hour")
        time.sleep(5.0)
    out = reference.run_engine(os.path.abspath(a.stage), args, f"desktop march reference {a.scene} {a.name}", os.path.join(WEB, "results", "logs", f"march_ref_{a.scene}_{a.name}.log"))
    facts = [line for line in out.splitlines() if line.startswith(("World:", "Placed", "Forest growth", "Catalog:"))]
    for line in facts:
        print("  " + line)
    for k, s in enumerate(stations):
        src = os.path.join(tmp, f"ref_{k}.png")
        if not os.path.exists(src):
            sys.exit(f"the engine wrote no picture for station {s['name']}")
        shutil.move(src, os.path.join(out_dir, s["name"] + ".png"))
    json.dump({"engine": reference.EXE, "captured": time.strftime("%Y-%m-%d %H:%M:%S"), "args": args, "frames": a.frames, "scene": a.scene,
               "lod": a.lod, "debug": a.debug, "dlss": a.dlss or "default (quality)", "engine_output": facts}, open(os.path.join(out_dir, "reference.json"), "w"), indent=1)
    print("pictures in", out_dir)


if __name__ == "__main__":
    main()
