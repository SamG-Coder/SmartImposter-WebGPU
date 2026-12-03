"""The harness benchmark with the pack sent compressed, as a web server would send it.

    python assets-study/bench_enc.py --encoding br|zst|none [--rate MBIT] [run_bench.py options]

Runs `tools/run_bench.py` unchanged, with three things added around it and no shared file edited:

* the server (`tools/serve.py`'s handler, subclassed): a request for a pack file that has a
  `<file>.br` / `<file>.zst` beside it (`assets-study encode-pack`) is answered with that file and
  `Content-Encoding: br` / `zstd`, so the browser's own network stack decodes it and the page
  receives the same bytes as from the plain pack. It sends whatever the browser accepts: the
  `Accept-Encoding` it receives is recorded. `--rate` limits the server to that many megabits a
  second over all requests (a stand-in for a real link; loopback is otherwise ~1 GB/s).
* the page: `main.js` is served with a few lines added at the start of the benchmark: after the
  pack is loaded it draws one frame of the first station, waits for the GPU and posts
  `load.json` (time from navigation to that first picture, and the browser's own resource timing
  of every pack file: bytes on the wire and decoded). The file on disk is not changed.
* memory: every 100 ms the browser's processes (found by the run's throwaway profile folder) are
  sampled with psutil; the peak private bytes per process type and of all of them together go
  to `memory.json`.

Everything lands in results/<run>/ beside run_bench.py's own results.
"""
import argparse
import json
import os
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
WEB = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(WEB, "tools"))
import psutil  # noqa: E402
import run_bench  # noqa: E402
import serve  # noqa: E402

ENC = {"br": ("br", "br"), "zst": ("zst", "zstd")}

# Added to the page at the start of runBench (after `const { h, pack, scene } = ctx;`).
PROBE = """
  {
    const s0 = pack.stations[0];
    draw(ctx, s0.cam);
    await h.work_done();
    const firstPicture = performance.now();
    const res = performance.getEntriesByType("resource").filter((e) => e.name.includes("/packs/")).map((e) => ({
      file: e.name.split("/").pop(), transfer: e.transferSize, encoded: e.encodedBodySize, decoded: e.decodedBodySize,
      start: e.startTime, end: e.responseEnd }));
    const nav = performance.getEntriesByType("navigation")[0];
    await save("load.json", JSON.stringify({ first_picture_ms: firstPicture, nav_start_to_response_ms: nav ? nav.responseEnd : null,
      js_heap: performance.memory ? { used: performance.memory.usedJSHeapSize, total: performance.memory.totalJSHeapSize } : null,
      resources: res }, null, 1));
  }
"""
ANCHOR = "const { h, pack, scene } = ctx;"


class Link:
    """A shared token bucket: all requests together at most `rate` bytes a second."""

    def __init__(self, mbit):
        self.rate = mbit * 1e6 / 8 if mbit else 0
        self.lock = threading.Lock()
        self.t = time.perf_counter()

    def take(self, n):
        if not self.rate:
            return
        with self.lock:
            now = time.perf_counter()
            self.t = max(self.t, now) + n / self.rate
            wait = self.t - now
        if wait > 0:
            time.sleep(wait)


def patch(encoding, link, log):
    base_make = serve.make_handler

    def make_handler(packs, results, on_save=None):
        Base = base_make(packs, results, on_save)

        class Handler(Base):
            def send_head(self):
                path = self.translate_path(self.path)
                url = self.path.split("?", 1)[0]
                with log["lock"]:
                    log["accept"].setdefault(self.headers.get("Accept-Encoding", ""), 0)
                    log["accept"][self.headers.get("Accept-Encoding", "")] += 1
                if url.endswith("/main.js"):
                    src = open(path, encoding="utf8").read()
                    assert ANCHOR in src, "main.js changed: the probe's anchor is gone"
                    body = src.replace(ANCHOR, ANCHOR + PROBE, 1).encode()
                    self.send_response(200)
                    self.send_header("Content-Type", "text/javascript")
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    import io
                    return io.BytesIO(body)
                if encoding in ENC and url.startswith("/packs/"):
                    ext, name = ENC[encoding]
                    enc_path = path + "." + ext
                    if os.path.isfile(enc_path):
                        f = open(enc_path, "rb")
                        size = os.fstat(f.fileno()).st_size
                        self.send_response(200)
                        self.send_header("Content-Type", "application/octet-stream")
                        self.send_header("Content-Encoding", name)
                        self.send_header("Content-Length", str(size))
                        self.end_headers()
                        with log["lock"]:
                            log["files"][os.path.basename(path)] = {"sent": size, "encoding": name, "plain": os.path.getsize(path)}
                        return f
                f = super().send_head()
                if f is not None and url.startswith("/packs/"):
                    with log["lock"]:
                        log["files"][os.path.basename(path)] = {"sent": os.path.getsize(path), "encoding": "identity", "plain": os.path.getsize(path)}
                return f

            def copyfile(self, source, outputfile):
                while True:
                    buf = source.read(256 * 1024)
                    if not buf:
                        break
                    link.take(len(buf))
                    outputfile.write(buf)
                    with log["lock"]:
                        log["bytes_sent"] += len(buf)

        return Handler

    serve.make_handler = make_handler


def sample_memory(profile, stop, out):
    peaks = {}
    total_peak = 0
    while not stop.is_set():
        total = 0
        kinds = {}
        for p in psutil.process_iter(["cmdline"]):
            try:
                cmd = " ".join(p.info["cmdline"] or [])
                if profile not in cmd:
                    continue
                kind = "browser"
                for part in cmd.split():
                    if part.startswith("--type="):
                        kind = part[7:]
                        if kind == "utility" and "--utility-sub-type=" in cmd:
                            kind = cmd.split("--utility-sub-type=")[1].split()[0]
                mem = p.memory_info()
                b = getattr(mem, "private", mem.rss)
                kinds[kind] = kinds.get(kind, 0) + b
                total += b
            except (psutil.NoSuchProcess, psutil.AccessDenied):
                pass
        for k, v in kinds.items():
            peaks[k] = max(peaks.get(k, 0), v)
        total_peak = max(total_peak, total)
        time.sleep(0.1)
    out.update({"peak_private_bytes_total": total_peak, "peak_private_bytes_by_process_type": peaks})


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--encoding", choices=["br", "zst", "none"], default="br")
    ap.add_argument("--rate", type=float, default=0.0, help="megabits a second for all requests together (0 = as fast as loopback goes)")
    a, rest = ap.parse_known_args()
    log = {"lock": threading.Lock(), "accept": {}, "files": {}, "bytes_sent": 0}
    patch(a.encoding, Link(a.rate), log)
    run = next((rest[i + 1] for i, x in enumerate(rest) if x == "--run"), None)
    if not run:
        sys.exit("give --run NAME")
    profile = os.path.join(WEB, "results", "_profile")
    stop = threading.Event()
    mem = {}
    th = threading.Thread(target=sample_memory, args=(profile, stop, mem), daemon=True)
    th.start()
    sys.argv = ["run_bench.py"] + rest
    t0 = time.time()
    try:
        run_bench.main()
    finally:
        stop.set()
        th.join()
        out = os.path.join(WEB, "results", run)
        os.makedirs(out, exist_ok=True)
        json.dump({"encoding": a.encoding, "rate_mbit": a.rate, "accept_encoding_seen": log["accept"], "bytes_sent_total": log["bytes_sent"],
                   "files": log["files"], "wall_s": time.time() - t0, **mem}, open(os.path.join(out, "transfer.json"), "w"), indent=1)
        print(f"sent {log['bytes_sent'] / 1e6:.1f} MB; Accept-Encoding seen: {log['accept']}; peak browser private bytes {mem.get('peak_private_bytes_total', 0) / 1e6:.0f} MB")


if __name__ == "__main__":
    main()
