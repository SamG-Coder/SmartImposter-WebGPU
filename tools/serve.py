"""The harness's local web server.

    python tools/serve.py [--port 8377] [--packs DIR] [--results DIR] [--site DIR]

    /                  -> the benchmark page (harness/www/index.html; also /bench.html)
    /demo.html         -> the demo page
    /pkg/...           -> the built wasm and its glue (web/harness/pkg)
    /packs/<name>/...  -> packs (web/packs, or --packs / SI_WEB_PACKS: a pack built in another
                          session's worktree can be used as it is)
    POST /save/<path>  -> writes the body to <results>/<path> (result files and captures)

With --site DIR it serves a built site folder (tools/build_site.py) as it is instead, as any
static server would, and still takes POST /save. Only listens on 127.0.0.1. Nothing is cached by the browser (no-store), so a rebuilt harness is
always the one that runs.
"""
import argparse
import http.server
import os
import posixpath
import threading
import urllib.parse

WEB = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def make_handler(packs, results, on_save=None, site=None):
    roots = {"pkg": os.path.join(WEB, "harness", "pkg"), "packs": packs}
    www = os.path.join(WEB, "harness", "www")
    if site:
        roots, www = {}, site

    class Handler(http.server.SimpleHTTPRequestHandler):
        protocol_version = "HTTP/1.1"
        extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map, ".wasm": "application/wasm", ".js": "text/javascript", ".mtree": "application/octet-stream", ".bin": "application/octet-stream"}

        def translate_path(self, path):
            path = posixpath.normpath(urllib.parse.unquote(path.split("?", 1)[0].split("#", 1)[0]))
            parts = [p for p in path.split("/") if p and p not in (".", "..")]
            if parts and parts[0] in roots:
                return os.path.join(roots[parts[0]], *parts[1:])
            if parts == ["bench.html"] and not site:
                return os.path.join(www, "index.html")
            return os.path.join(www, *parts)

        def end_headers(self):
            self.send_header("Cache-Control", "no-store")
            super().end_headers()

        def do_POST(self):
            path = urllib.parse.unquote(self.path.split("?", 1)[0])
            if not path.startswith("/save/"):
                self.send_error(404)
                return
            parts = [p for p in path[len("/save/"):].split("/") if p and p not in (".", "..")]
            n = int(self.headers.get("Content-Length", "0"))
            body = self.rfile.read(n)
            dst = os.path.join(results, *parts)
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            with open(dst, "wb") as f:
                f.write(body)
            self.send_response(200)
            self.send_header("Content-Length", "0")
            self.end_headers()
            if on_save:
                on_save("/".join(parts), dst)

        def log_message(self, fmt, *args):
            if os.environ.get("SI_SERVE_LOG"):
                super().log_message(fmt, *args)

    return Handler


def start(port=0, packs=None, results=None, on_save=None, site=None):
    """Start the server on a thread; returns (server, port)."""
    packs = packs or os.environ.get("SI_WEB_PACKS") or os.path.join(WEB, "packs")
    results = results or os.path.join(WEB, "results")
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", port), make_handler(packs, results, on_save, site))
    srv.daemon_threads = True
    srv.handle_error = lambda request, client_address: None  # (a browser closing mid-request is not news)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv, srv.server_address[1]


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--port", type=int, default=8377)
    ap.add_argument("--packs", default=None)
    ap.add_argument("--results", default=None)
    ap.add_argument("--site", default=None, help="serve this built site folder instead")
    a = ap.parse_args()
    srv, port = start(a.port, a.packs, a.results, site=a.site)
    if a.site:
        print(f"http://127.0.0.1:{port}/  (the demo; bench.html the benchmark)   (Ctrl+C stops)")
    else:
        print(f"http://127.0.0.1:{port}/?pack=temperate8&scene=1m&technique=baseline   (demo: /demo.html)   (Ctrl+C stops)")
    try:
        threading.Event().wait()
    except KeyboardInterrupt:
        pass
