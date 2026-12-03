"""Make the README's pictures, run files and clip from the showcase runs (showcase/RUNS.md).

    python showcase/make.py

Reads results/show_* (made by tools/run_bench.py and tools/compare.py, as RUNS.md lists) and
writes showcase/stations/*.jpg (desktop | browser | difference x4, from compare.py), showcase/
views/*.jpg, showcase/runs/<run>/ (results.json, compare.json) and, if ffmpeg is on the path,
showcase/path-4m.mp4 from the path frames.
"""

import os
import shutil
import subprocess

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RES = os.path.join(ROOT, "results")
OUT = os.path.join(ROOT, "showcase")
STATIONS = ["floor", "canopy", "ridge", "aerial", "high", "far"]
VIEWS = {("show_views_4m", "view1"): "river-valley", ("show_views_4m", "view2"): "aerial-river",
         ("show_views_4m", "view3"): "overview-4m", ("show_views_16m", "view3"): "overview-16m"}


def jpg(src, dst, width=None, quality=88):
    im = Image.open(src).convert("RGB")
    if width and im.width > width:
        im = im.resize((width, round(im.height * width / im.width)), Image.LANCZOS)
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    im.save(dst, quality=quality, optimize=True, progressive=True)


def main():
    cmp_dir = os.path.join(RES, "show_site_4m", "compare")
    for s in STATIONS:
        jpg(os.path.join(cmp_dir, s + ".png"), os.path.join(OUT, "stations", s + ".jpg"), width=2880, quality=86)
    for (run, view), name in VIEWS.items():
        src = os.path.join(RES, run, view + ".png")
        if os.path.exists(src):
            jpg(src, os.path.join(OUT, "views", name + ".jpg"), quality=90)
    for run in sorted(os.listdir(RES)):
        if not run.startswith("show_"):
            continue
        dst = os.path.join(OUT, "runs", run)
        os.makedirs(dst, exist_ok=True)
        shutil.copyfile(os.path.join(RES, run, "results.json"), os.path.join(dst, "results.json"))
        # compare/compare.json: against the desktop; compare_vs_<run>.json: against another run
        for c in os.listdir(os.path.join(RES, run)):
            p = os.path.join(RES, run, c)
            if c == "compare" and os.path.exists(os.path.join(p, "compare.json")):
                shutil.copyfile(os.path.join(p, "compare.json"), os.path.join(dst, "compare_vs_desktop.json"))
            elif c.startswith("compare_vs_") and c.endswith(".json"):
                shutil.copyfile(p, os.path.join(dst, c))
    frames = os.path.join(RES, "show_views_4m", "path")
    if os.path.isdir(frames) and shutil.which("ffmpeg"):
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-framerate", "60", "-i", os.path.join(frames, "%04d.png"),
                        "-vf", "scale=1280:720:flags=lanczos", "-c:v", "libx264", "-preset", "slow", "-crf", "27",
                        "-pix_fmt", "yuv420p", "-movflags", "+faststart", os.path.join(OUT, "path-4m.mp4")], check=True)
        jpg(os.path.join(frames, "0300.png"), os.path.join(OUT, "path-4m.jpg"), width=1280, quality=86)
    for d, _, fs in os.walk(OUT):
        for f in fs:
            p = os.path.join(d, f)
            print(f"{os.path.relpath(p, ROOT):<48} {os.path.getsize(p) / 1e6:7.2f} MB")


if __name__ == "__main__":
    main()
