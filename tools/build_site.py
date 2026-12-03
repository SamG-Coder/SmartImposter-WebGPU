"""Build the demo site: a folder that any static web server can serve.

    python tools/build_site.py --pack PACK_FOLDER [--out site]

1. builds the harness (tools/build.py: Rust -> wasm32, wasm-bindgen; offline);
2. copies the pages: the demo as index.html, the benchmark page as bench.html, their scripts and
   the built WebAssembly (pkg/);
3. writes the site's pack with `si_sitepack` (sitepack/): the pack's own baked files cut into
   pieces of 32 MiB, each compressed losslessly with brotli, and files.json. Skipped when the
   site already has a pack (delete site/packs to make it again; it takes several minutes).

PACK_FOLDER is a `temperate8` pack with the near technique's meshes (README, "Getting a pack").
The site has no server-side part: GitHub Pages, `python -m http.server`, anything.
"""
import argparse
import os
import shutil
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WWW = os.path.join(ROOT, "harness", "www")


def run(cmd):
    print(" ".join(cmd), flush=True)
    if subprocess.run(cmd, cwd=ROOT).returncode != 0:
        sys.exit(1)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--pack", help="the pack folder to compress (needed the first time)")
    ap.add_argument("--out", default=os.path.join(ROOT, "site"))
    ap.add_argument("--name", default="temperate8")
    a = ap.parse_args()
    run([sys.executable, os.path.join(ROOT, "tools", "build.py")])
    os.makedirs(a.out, exist_ok=True)
    for src, dst in [("demo.html", "index.html"), ("demo.js", "demo.js"), ("loader.js", "loader.js"), ("index.html", "bench.html"), ("main.js", "main.js")]:
        shutil.copyfile(os.path.join(WWW, src), os.path.join(a.out, dst))
    shutil.rmtree(os.path.join(a.out, "pkg"), ignore_errors=True)
    shutil.copytree(os.path.join(ROOT, "harness", "pkg"), os.path.join(a.out, "pkg"))
    open(os.path.join(a.out, ".nojekyll"), "w").close()
    packs = os.path.join(a.out, "packs", a.name)
    if not os.path.exists(os.path.join(packs, "files.json")):
        if not a.pack:
            sys.exit("the site has no pack yet: give --pack <folder of a temperate8 pack with near_NN.bin>")
        run(["cargo", "build", "--release", "--offline", "-p", "si_sitepack"])
        run([os.path.join(ROOT, "target", "release", "si_sitepack"), a.pack, packs])
    total, biggest = 0, (0, "")
    for d, _, fs in os.walk(a.out):
        for f in fs:
            n = os.path.getsize(os.path.join(d, f))
            total += n
            biggest = max(biggest, (n, os.path.relpath(os.path.join(d, f), a.out)))
    print(f"site: {a.out}: {total / 1e6:.1f} MB, largest file {biggest[1]} {biggest[0] / 1e6:.1f} MB")
    if biggest[0] > 100e6:
        sys.exit("a file is over 100 MB: GitHub will refuse it")


if __name__ == "__main__":
    main()
