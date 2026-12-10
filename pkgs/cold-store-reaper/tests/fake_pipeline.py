"""A local stand-in for the libsql HTTP pipeline API (tests only).

Serves `POST /<name>/v2/pipeline` on 127.0.0.1 by running each
statement against a real SQLite file, so the paged export's escaping
and paging are checked against SQLite itself. No network beyond the
loopback interface.

Knobs, set on the returned server object:
- `token`: the bearer token every request must carry (else 401).
- `fail`: a callable(request_number) -> HTTP status or None. A status
  makes that request fail with it instead of running.
- `requests`: how many pipeline requests arrived.
"""

import base64
import json
import sqlite3
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


def _arg(value):
    kind = value["type"]
    if kind == "null":
        return None
    if kind == "integer":
        return int(value["value"])
    if kind == "float":
        return float(value["value"])
    if kind == "text":
        return value["value"]
    if kind == "blob":
        return base64.b64decode(value["base64"])
    raise ValueError(kind)


def _cell(value):
    if value is None:
        return {"type": "null"}
    if isinstance(value, int):
        return {"type": "integer", "value": str(value)}
    if isinstance(value, float):
        return {"type": "float", "value": value}
    if isinstance(value, bytes):
        return {"type": "blob", "base64": base64.b64encode(value).decode()}
    return {"type": "text", "value": value}


def start(databases, token):
    """Serve `databases` ({name: sqlite path}); returns the server.

    Call `server.shutdown()` and `server.server_close()` when done.
    `server.base` is the URL prefix; a database's base is
    `server.base + "/" + name`.
    """
    lock = threading.Lock()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def do_POST(self):
            server = self.server
            with lock:
                server.requests += 1
                number = server.requests
            length = int(self.headers.get("Content-Length") or 0)
            body = self.rfile.read(length)
            if self.headers.get("Authorization") != f"Bearer {server.token}":
                return self._send(401, {"error": "unauthorized"})
            status = server.fail(number) if server.fail else None
            if status:
                return self._send(status, {"error": "injected"})
            parts = self.path.strip("/").split("/")
            if (
                len(parts) != 3
                or parts[1:] != ["v2", "pipeline"]
                or parts[0] not in databases
            ):
                return self._send(404, {"error": "not found"})
            results = []
            conn = sqlite3.connect(databases[parts[0]])
            try:
                for req in json.loads(body)["requests"]:
                    if req["type"] == "close":
                        results.append({"type": "ok", "response": {"type": "close"}})
                        continue
                    stmt = req["stmt"]
                    try:
                        cur = conn.execute(
                            stmt["sql"], [_arg(a) for a in stmt.get("args", [])]
                        )
                        cols = [
                            {"name": d[0], "decltype": None}
                            for d in cur.description or []
                        ]
                        rows = [[_cell(v) for v in row] for row in cur.fetchall()]
                    except sqlite3.Error as exc:
                        results.append(
                            {"type": "error", "error": {"message": str(exc)}}
                        )
                        continue
                    results.append(
                        {
                            "type": "ok",
                            "response": {
                                "type": "execute",
                                "result": {
                                    "cols": cols,
                                    "rows": rows,
                                    "affected_row_count": 0,
                                },
                            },
                        }
                    )
            finally:
                conn.close()
            self._send(200, {"baton": None, "base_url": None, "results": results})

        def _send(self, status, payload):
            data = json.dumps(payload).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads = True
    server.token = token
    server.fail = None
    server.requests = 0
    server.base = f"http://127.0.0.1:{server.server_address[1]}"
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server
