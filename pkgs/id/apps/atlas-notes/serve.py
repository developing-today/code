#!/usr/bin/env python3
"""Serve the single-reader synthetic Atlas Notes app on loopback."""

import argparse
import collections
import contextlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
import tomllib

APP = Path(__file__).resolve().parent
sys.path.insert(0, str(APP))
from provider import running_atlas


class Refused(Exception):
    """The selected result can no longer be opened."""


class Notebook:
    def __init__(self, binary, policy_path):
        self.binary = binary
        self.book = json.loads((APP / "notebook.json").read_text())
        self.policy_path = policy_path
        self.fixture_reader = self.book["reader"]
        self.initial_reader = self.reader()
        self.atlas = None
        self.receipts = collections.OrderedDict()

    def reader(self):
        if self.policy_path is None:
            return self.fixture_reader
        # Only a local operator may change this file. It can narrow fixture access.
        update = json.loads(self.policy_path.read_text())
        reader = self.fixture_reader
        allowed = [
            s for s in reader["allowed_revisions"] if s in update["allowed_revisions"]
        ]
        epoch = update["policy_epoch"]
        if type(epoch) is not int or epoch < reader["policy_epoch"]:
            raise ValueError("invalid policy epoch")
        return {
            **reader,
            "policy_epoch": epoch,
            "allowed_revisions": allowed,
            "allowed_edges": [
                e for e in reader["allowed_edges"] if e in update["allowed_edges"]
            ],
        }

    def documents(self, reader):
        return sorted(
            (
                d
                for d in self.book["documents"]
                if d["current"] and d["source"] in reader["allowed_revisions"]
            ),
            key=lambda d: (d["source"]["source_id"], d["source"]["revision_id"]),
        )

    def core(self, operation):
        process = subprocess.run(
            [self.binary, "--contract"],
            input=json.dumps(operation),
            capture_output=True,
            text=True,
            timeout=8,
        )
        if process.returncode:
            raise Refused()
        return json.loads(process.stdout)

    def search(self, query):
        reader = self.reader()
        generation = self.book["generation"]
        documents = self.documents(reader)
        request = {
            "reader": reader,
            "generation": generation,
            "limit": 10,
            "query": query,
        }
        if self.atlas is not None:
            try:
                # The service's FTS statistics and pagination come from one physical
                # visible snapshot. A changed policy requires a fresh projection.
                if reader != self.initial_reader:
                    raise ValueError("projection changed")
                ranking = self.atlas.search(query)
                visible = {doc["provenance_id"]: doc for doc in documents}
                if len(set(ranking)) != len(ranking) or any(
                    s not in visible for s in ranking
                ):
                    raise ValueError("unknown result identity")
                documents = [visible[s] for s in ranking]
            except (OSError, ValueError, KeyError, TypeError):
                return {
                    "response": {
                        "status": {
                            "kind": "unavailable",
                            "provider": "atlas",
                            "reason": "Reader-scoped Atlas is unavailable; retry or restart after a policy change.",
                        },
                        "reader_id": reader["reader_id"],
                        "policy_epoch": reader["policy_epoch"],
                        "generation": generation,
                        "hits": [],
                    },
                    "token": "",
                }
        response = self.core(
            {"op": "search", "documents": documents, "request": request}
        )
        if self.atlas is not None:
            positions = {s: i for i, s in enumerate(ranking)}
            response["hits"].sort(key=lambda hit: positions[hit["provenance_id"]])
        if self.reader() != reader:
            raise Refused()
        token = secrets.token_urlsafe(32)
        self.receipts[token] = (reader, response)
        if len(self.receipts) > 128:
            self.receipts.popitem(last=False)
        return {"response": response, "token": token}

    def open(self, token, index):
        if token not in self.receipts:
            raise Refused()
        saved_reader, response = self.receipts[token]
        reader = self.reader()
        if saved_reader != reader:
            raise Refused()
        opened = self.core(
            {
                "op": "open",
                "reader": reader,
                "generation": self.book["generation"],
                "documents": self.documents(reader),
                "response": response,
                "index": index,
            }
        )
        if self.reader() != reader:
            raise Refused()
        return opened


class Handler(BaseHTTPRequestHandler):
    def reply(self, code, body, mime="application/json"):
        if mime == "application/json":
            body = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header(
            "Content-Security-Policy",
            "default-src 'none'; script-src 'self'; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
        )
        self.end_headers()
        self.wfile.write(body)

    def local(self):
        port = self.server.server_port
        hosts = {f"127.0.0.1:{port}", f"localhost:{port}"}
        origin = self.headers.get("Origin")
        return self.headers.get("Host") in hosts and (
            origin is None or origin in {"http://" + h for h in hosts}
        )

    def do_GET(self):
        if not self.local():
            return self.reply(403, {})
        route = self.server.route
        files = {
            route: ("web/index.html", "text/html; charset=utf-8"),
            route + "/ui.js": ("web/ui.js", "application/javascript; charset=utf-8"),
        }
        if self.path not in files:
            return self.reply(404, {})
        path, mime = files[self.path]
        self.reply(200, (APP / path).read_bytes(), mime)

    def do_POST(self):
        if not self.local() or self.headers.get_content_type() != "application/json":
            return self.reply(403, {})
        base = "/api" + self.server.route
        if self.path not in {base + "/search", base + "/open"}:
            return self.reply(404, {})
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if not 0 < length <= 4096:
                return self.reply(413, {})
            payload = json.loads(self.rfile.read(length))
            if self.path.endswith("/search"):
                if (
                    not isinstance(payload, dict)
                    or set(payload) != {"query"}
                    or not isinstance(payload["query"], str)
                    or not 0 < len(payload["query"].strip()) <= 256
                ):
                    return self.reply(400, {})
                result = self.server.notebook.search(payload["query"].strip())
            else:
                if (
                    not isinstance(payload, dict)
                    or set(payload) != {"token", "index"}
                    or not isinstance(payload["token"], str)
                    or type(payload["index"]) is not int
                    or payload["index"] < 0
                ):
                    return self.reply(400, {})
                result = self.server.notebook.open(payload["token"], payload["index"])
        except Refused:
            return self.reply(
                409, {"error": "Result is stale or unavailable. Search again."}
            )
        except (ValueError, UnicodeError, json.JSONDecodeError):
            return self.reply(400, {"error": "Invalid request or policy."})
        except (OSError, KeyError, TypeError, subprocess.SubprocessError):
            return self.reply(503, {"error": "Provider or policy unavailable."})
        self.reply(200, result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=18690)
    parser.add_argument(
        "--policy", type=Path, help="Operator-managed fixture reader JSON"
    )
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument(
        "--atlas-binary",
        type=Path,
        help="Path to atlas-search (default: locate it on PATH)",
    )
    modes.add_argument(
        "--fixture",
        action="store_true",
        help="Use the Rust exact reference without an Atlas service",
    )
    args = parser.parse_args()
    binary = os.environ.get("ID_ATLAS_NOTES_CONTRACT") or shutil.which("id-atlas-notes")
    if not binary:
        parser.error(
            "launch with id-atlas-notes or set ID_ATLAS_NOTES_CONTRACT to its path"
        )
    atlas = args.atlas_binary or (
        None if args.fixture else shutil.which("atlas-search")
    )
    if not args.fixture and not atlas:
        parser.error(
            "atlas-search was not found; supply --atlas-binary PATH or select --fixture"
        )
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    manifest = tomllib.loads((APP / "app.toml").read_text())
    notebook = Notebook(binary, args.policy)
    with tempfile.TemporaryDirectory() as temp, contextlib.ExitStack() as stack:
        if atlas:
            notebook.atlas = stack.enter_context(
                running_atlas(
                    atlas, Path(temp), notebook.documents(notebook.initial_reader)
                )
            )
        with HTTPServer(("127.0.0.1", args.port), Handler) as server:
            server.notebook = notebook
            server.route = manifest["interfaces"]["web"]["route"]
            backend = (
                "real Atlas HTTP/FTS" if notebook.atlas else "ID local exact fixture"
            )
            print(
                f"{manifest['app']['name']} ({backend}) http://127.0.0.1:{server.server_port}{server.route}",
                flush=True,
            )
            server.serve_forever()


if __name__ == "__main__":
    main()
