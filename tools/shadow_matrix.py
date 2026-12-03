"""Run the shadow experiments one after another (each takes and releases the GPU lock itself)
and compare each with the desktop.

    python tools/shadow_matrix.py --scene 4m [--only name1,name2] [--picture] [--path]

Per experiment: a run of the sun-visibility view (debug 5) at every station, compared by
tools/compare.py (whole picture) and tools/shadow_compare.py (by class) against
reference/<pack>/<scene>/debug5. With --picture the lit picture too, against the reference
pictures. Results in results/sx_<scene>_<name>/.
"""
import argparse
import os
import subprocess
import sys

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# name -> the technique's address options (after technique=shadows)
EXPERIMENTS = {
    "grid8": "",
    "grid8_1frame": "acc=0",
    "grid8_ns1": "ns=1",
    "grid8_f3": "f3=1",
    "grid8_pos0": "pos=0",
    "grid8_nohmax": "hmax=0",
    "grid8_cellmax": "hmax=1",
    "grid8_nohbyte": "hbyte=0",
    "grid8_starttop": "start=-1",
    "grid8_terr": "terr=1",
    "grid8_1frame_ns1": "acc=0&ns=1",
    "grid4": "cell=4",
    "grid16": "cell=16",
    "grid32": "cell=32",
    "grid8_gpu": "build=gpu",
    "grid8_gpu_win": "build=gpu&window=3000",
    "bvh4": "sv=bvh",
    "bvh1": "sv=bvh&leaf=1",
    "bvh16": "sv=bvh&leaf=16",
    "proj1": "proj=1",
    "proj2": "proj=2",
    "csm4k": "sv=csm",
    "csm2k": "sv=csm&csmsize=2048",
    "csm8k": "sv=csm&csmsize=8192",
    "dist250": "dist=250",
    "dist500": "dist=500",
    "dist1000": "dist=1000",
    "dist2000": "dist=2000",
    "miss3": "miss=3",
    "skipself": "self=1",
    "env": "sv=env",
}


def run(cmd):
    print(" ".join(cmd), flush=True)
    return subprocess.run(cmd, cwd=WEB).returncode


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--scene", default="4m")
    ap.add_argument("--only", default="")
    ap.add_argument("--picture", action="store_true")
    ap.add_argument("--path", action="store_true")
    ap.add_argument("--classes", default="", help="the class run to compare by (default results/sh_class_<scene>)")
    a = ap.parse_args()
    names = [n for n in a.only.split(",") if n] or list(EXPERIMENTS)
    cls = a.classes or os.path.join("results", f"sh_class_{a.scene}")
    py = sys.executable
    if not os.path.isdir(os.path.join(WEB, cls)):
        run([py, "tools/run_bench.py", "--technique", "shadows&sv=none", "--scene", a.scene, "--run", os.path.basename(cls), "--no-path", "--frames", "4", "--debug", "1"])
    for n in names:
        opts = EXPERIMENTS[n]
        tech = "shadows" + (f"&{opts}" if opts else "")
        r = f"sx_{a.scene}_{n}"
        if run([py, "tools/run_bench.py", "--technique", tech, "--scene", a.scene, "--run", r, "--no-path", "--debug", "5"]) != 0:
            continue
        run([py, "tools/compare.py", f"results/{r}", "--reference", f"reference/temperate8/{a.scene}/debug5", "--quiet"])
        run([py, "tools/shadow_compare.py", f"results/{r}", "--classes", cls, "--quiet"])
        if a.picture:
            rp = f"sxp_{a.scene}_{n}"
            if run([py, "tools/run_bench.py", "--technique", tech, "--scene", a.scene, "--run", rp] + ([] if a.path else ["--no-path"])) == 0:
                run([py, "tools/compare.py", f"results/{rp}", "--quiet"])


if __name__ == "__main__":
    main()
