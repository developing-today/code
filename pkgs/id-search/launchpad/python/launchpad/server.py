"""Stdlib-only stub for pause/Enter server query + catalog delta.
Run: PYTHONPATH=python python3 -m launchpad.server  (serves web/ + /api/*)
Prod: same contract behind the real search service; ETag/cursor on delta."""

import json
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlparse, parse_qs
from .index import LocalIndex

ROOT = Path(__file__).resolve().parents[2]
DATA = json.loads((ROOT / "data/sample.json").read_text())
INDEX = LocalIndex()
INDEX.add_all(DATA["docs"])


class H(SimpleHTTPRequestHandler):
    def __init__(self, *a, **k):
        super().__init__(*a, directory=str(ROOT), **k)

    def _json(self, obj):
        body = json.dumps(obj).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        u = urlparse(self.path)
        if u.path == "/api/search":
            q = parse_qs(u.query).get("q", [""])[0]
            rows = INDEX.search(q, seed_ids=["app:atlas"])
            for r in rows:
                r["provenance"] = "server"
            return self._json({"query": q, "results": rows})
        if u.path == "/api/catalog/delta":
            return self._json({"cursor": "sample-1", "docs": DATA["docs"]})
        if u.path == "/":
            self.path = "/web/index.html"
        return super().do_GET()


if __name__ == "__main__":
    print("http://127.0.0.1:8765/web/")
    ThreadingHTTPServer(("127.0.0.1", 8765), H).serve_forever()
