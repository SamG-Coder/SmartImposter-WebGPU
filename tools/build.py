"""Build the harness: Rust -> wasm32, then wasm-bindgen's JavaScript glue into harness/pkg.

    python tools/build.py            # release
    python tools/build.py --export   # also the native export tool

Everything is built with `--offline` from the local crate cache: nothing is downloaded. (wasm-pack
is not used: it would fetch wasm-opt.) Needs the wasm32-unknown-unknown target and a wasm-bindgen
command of the version in harness/Cargo.toml (0.2.130).
"""
import os
import subprocess
import sys

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def run(cmd):
    print(" ".join(cmd), flush=True)
    r = subprocess.run(cmd, cwd=WEB)
    if r.returncode != 0:
        sys.exit(r.returncode)


def main():
    run(["cargo", "build", "--release", "--offline", "--target", "wasm32-unknown-unknown", "-p", "si_web_harness"])
    wasm = os.path.join(WEB, "target", "wasm32-unknown-unknown", "release", "si_web_harness.wasm")
    run(["wasm-bindgen", "--target", "web", "--no-typescript", "--out-dir", os.path.join(WEB, "harness", "pkg"), wasm])
    print(f"harness/pkg/si_web_harness_bg.wasm: {os.path.getsize(os.path.join(WEB, 'harness', 'pkg', 'si_web_harness_bg.wasm')) / 1e6:.2f} MB")
    if "--export" in sys.argv:
        run(["cargo", "build", "--release", "--offline", "-p", "si_web_export"])


if __name__ == "__main__":
    main()
