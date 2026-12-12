#!/usr/bin/env python3
"""Serve the local Atlas Notes app with session-bound reader access."""

import argparse
import collections
import contextlib
from datetime import UTC, date, datetime, timedelta
from http.server import BaseHTTPRequestHandler, HTTPServer
import http.client
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import signal
import sqlite3
import subprocess
import sys
import tempfile
import threading
import tomllib

APP = Path(__file__).resolve().parent
sys.path.insert(0, str(APP))
import basic_html
import citation
from study_transfer import Study
from provider import SessionAtlas, running_atlas


class Refused(Exception):
    """The selected result can no longer be opened."""


class SessionAuthority:
    """Keep ID sessions and grants alive in one local Rust authority process."""

    def __init__(self, binary, state_path, local):
        self.process = subprocess.Popen(
            [binary, "--notebook" if local else "--state", str(state_path)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            text=True, bufsize=1,
        )
        self.lock = threading.Lock()

    def call(self, request):
        with self.lock:
            if self.process.poll() is not None:
                raise ValueError("ID session authority stopped")
            self.process.stdin.write(json.dumps(request) + "\n")
            self.process.stdin.flush()
            response = json.loads(self.process.stdout.readline())
        if "error" in response:
            raise ValueError(response["error"])
        return response

    def close(self):
        if self.process.poll() is None:
            self.process.stdin.close()
            self.process.wait(timeout=5)


class Notebook:
    def __init__(self, binary, policy_path, access_binary=None, state_path=None, local=False):
        self.binary = binary
        self.policy_path = policy_path
        self.local = local
        self.study = Study(state_path) if local else None
        self.authority = SessionAuthority(access_binary, state_path, local) if access_binary else None
        if local:
            self.book = {"generation": "local-v1", "documents": [], "reader": None}
            # Confirm the state was loaded and the writer lock acquired
            # before announcing a listening URL.
            self.authority.call({"op": "ready"})
        else:
            self.book = json.loads((APP / "notebook.json").read_text())
        self.published = local or self.authority is None
        self.fixture_reader = self.book["reader"]
        self.initial_reader = self.reader()
        self.atlas = None
        self.session_atlas = None
        self.receipts = collections.OrderedDict()
        self.date_previews = {}

    def drop_projection(self):
        if self.session_atlas is not None:
            self.session_atlas.close()

    def create_session(self, account):
        if self.authority is None:
            if account == "reader-a":
                return "fixture-session"
            raise ValueError("the fixture app has only its synthetic reader")
        return self.authority.call({"op": "session", "account": account})["token"]

    def publish(self, session_token, source=None, text=None):
        if self.authority is None:
            raise ValueError("the fixture notes are already available")
        if self.local:
            if source not in ("note-a", "note-b") or not isinstance(text, str):
                raise ValueError("choose a source and enter note text")
            result = self.authority.call({
                "op": "write", "token": session_token, "source": source, "text": text,
            })
            self.receipts.clear()
            self.date_previews.clear()
            self.study.invalidate(source)
        else:
            if source is not None or text is not None:
                raise ValueError("local notebook required")
            result = self.authority.call({"op": "publish", "token": session_token})
        self.published = True
        self.drop_projection()
        return result

    def grant(self, session_token):
        if self.authority is None:
            raise ValueError("the fixture app has no live grants")
        result = self.authority.call({"op": "grant", "token": session_token})
        if not result["already_active"]:
            self.drop_projection()
        return result

    def revoke(self, session_token):
        if self.authority is None:
            raise ValueError("the fixture app has no live grants")
        result = self.authority.call({"op": "revoke", "token": session_token})
        if result["revoked"]:
            if self.study:
                self.study.invalidate()
            # The demo authority's epoch counts live grants. A subsequent
            # regrant can restore the same scope, but never an old receipt.
            self.receipts.clear()
            self.date_previews.clear()
            self.drop_projection()
        return result

    def reader(self, session_token=None):
        if self.authority is not None and session_token is not None:
            result = self.authority.call({"op": "scope", "token": session_token})
            if self.local:
                self.book["documents"] = result["documents"]
            return result["scope"]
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
        if not self.published:
            return []
        allowed = reader["allowed_revisions"]
        return sorted(
            (
                d
                for d in self.book["documents"]
                if d["current"]
                and (
                    {"source_id": d["source"]["source_id"], "revision_id": d["source"]["revision_id"]}
                    in allowed
                )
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

    def search(self, query, session_token=None):
        if self.authority is not None and session_token is None:
            raise Refused()
        reader = self.reader(session_token)
        generation = self.book["generation"]
        documents = self.documents(reader)
        limit = 10
        request = {
            "reader": reader,
            "generation": generation,
            "limit": limit,
            "query": query,
        }
        ranking = None
        if self.session_atlas is not None or self.atlas is not None:
            try:
                if self.session_atlas is not None:
                    ranking = self.session_atlas.search(query, reader, generation, documents)
                else:
                    if reader != self.initial_reader:
                        raise ValueError("projection changed")
                    ranking = self.atlas.search(query)
                visible = {doc["provenance_id"]: doc for doc in documents}
                if len(set(ranking)) != len(ranking) or any(
                    s not in visible for s in ranking
                ):
                    raise ValueError("unknown result identity")
                documents = [visible[s] for s in ranking]
                # One ranked chunk can expand into many ID publications.
                # Validate them all before truncating in Atlas order.
                request["limit"] = len(documents)
            except (
                OSError, ValueError, KeyError, TypeError, RuntimeError,
                subprocess.SubprocessError, sqlite3.Error, http.client.HTTPException,
            ):
                self.drop_projection()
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
        if ranking is not None:
            positions = {s: i for i, s in enumerate(ranking)}
            response["hits"].sort(key=lambda hit: positions[hit["provenance_id"]])
            del response["hits"][limit:]
        if self.reader(session_token) != reader:
            raise Refused()
        token = secrets.token_urlsafe(32)
        self.receipts[token] = (session_token, reader, response)
        if len(self.receipts) > 128:
            self.receipts.popitem(last=False)
        return {"response": response, "token": token}

    def open(self, token, index, session_token=None):
        if token not in self.receipts:
            raise Refused()
        saved_session_token, saved_reader, response = self.receipts[token]
        if saved_session_token != session_token:
            raise Refused()
        reader = self.reader(session_token)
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
        if self.reader(session_token) != reader:
            raise Refused()
        return opened

    def date_transfer(self, payload):
        """Review one date and re-open its exact publication before making a copy."""
        if not isinstance(payload, dict) or not isinstance(payload.get("session"), str):
            raise ValueError("reader session required")
        session = payload["session"]
        op = payload.get("op")
        now = datetime.now(UTC)
        self.date_previews = {
            key: item for key, item in self.date_previews.items() if item["expiry"] > now
        }
        if op == "preview":
            if (set(payload) != {"op", "session", "token", "index", "date"}
                    or not isinstance(payload["token"], str)
                    or type(payload["index"]) is not int or payload["index"] < 0
                    or not isinstance(payload["date"], str)):
                raise ValueError("select a result and date")
            chosen = payload["date"]
            if date.fromisoformat(chosen).isoformat() != chosen:
                raise ValueError("choose YYYY-MM-DD")
            opened = self.open(payload["token"], payload["index"], session)
            if not re.search(r"(?<![\w-])" + re.escape(chosen) + r"(?![\w-])", opened["text"]):
                raise Refused()
            record = citation.create(opened, {"type": "TextQuoteSelector", "exact": chosen})
            # Bound memory like search receipts. A new review replaces this session's old one.
            self.date_previews.pop(session, None)
            if len(self.date_previews) >= 128:
                del self.date_previews[next(iter(self.date_previews))]
            expiry = (now + timedelta(minutes=5)).replace(microsecond=0)
            key = secrets.token_hex(16)
            self.date_previews[session] = {
                "id": key, "token": payload["token"], "index": payload["index"],
                "record": record, "expiry": expiry,
            }
            return {"id": key, "date": chosen, "expires_at": expiry.isoformat()}
        if op not in ("cancel", "export") or set(payload) != {"op", "session", "id"}:
            raise ValueError("unknown operation")
        preview = self.date_previews.get(session)
        if not preview or preview["id"] != payload["id"]:
            raise Refused()
        if op == "cancel":
            del self.date_previews[session]
            return {"kind": "cancelled"}
        record = preview["record"]
        opened = self.open(preview["token"], preview["index"], session)
        if (citation.create(opened, record["selector"]) != record
                or datetime.now(UTC) >= preview["expiry"]):
            raise Refused()
        # Retry produces the same portable file. Never include the receipt or citation.
        return {
            "version": 1,
            "content_type": "application/vnd.id.calendar-date+json",
            "action": "meeting.create-draft",
            "selection": {"date": record["selector"]["exact"]},
            "expires_at": preview["expiry"].isoformat(),
        }

    def quote(self, payload):
        session = payload["session"]
        if "selector" in payload:
            opened = self.open(payload["token"], payload["index"], session)
            record = citation.create(opened, payload["selector"])
        else:
            record = payload["citation"]
        reader = self.reader(session)
        result = citation.resolve(self.documents(reader), record)
        if self.reader(session) != reader:
            raise Refused()
        return result


class Handler(BaseHTTPRequestHandler):
    def reply(self, code, body, mime="application/json", attachment=False):
        if attachment:
            body = (json.dumps(body, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
        elif mime == "application/json":
            body = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", mime)
        if attachment:
            self.send_header("Content-Disposition", 'attachment; filename="atlas-note.json"')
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
        if self.path == route + "/basic":
            return self.reply(200, basic_html.choose(self.path, self.server.form_nonce), "text/html; charset=utf-8")
        files = {
            route: ("web/index.html", "text/html; charset=utf-8"),
            route + "/ui.js": ("web/ui.js", "application/javascript; charset=utf-8"),
        }
        if self.path not in files:
            return self.reply(404, {})
        path, mime = files[self.path]
        self.reply(200, (APP / path).read_bytes(), mime)

    def basic_form(self):
        mime = "text/html; charset=utf-8"
        if self.headers.get_content_type() != "application/x-www-form-urlencoded":
            return self.reply(415, basic_html.page("<p>Unsupported form encoding.</p>"), mime)
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if not 0 < length <= 4096:
                return self.reply(413, basic_html.page("<p>Form is too large.</p>"), mime)
            code, body = basic_html.submit(
                self.rfile.read(length), self.path, self.server.form_nonce, self.server.notebook
            )
        except Refused:
            code, body = 409, basic_html.page("<p>Revision unavailable. Search again.</p>"
                                              + basic_html.search_again(self.path))
        except (UnicodeError, ValueError):
            code, body = 400, basic_html.page("<p>Invalid form or reader session.</p>"
                                              + basic_html.search_again(self.path))
        except (OSError, KeyError, TypeError, subprocess.SubprocessError):
            code, body = 503, basic_html.page("<p>Search unavailable.</p>" + basic_html.search_again(self.path))
        self.reply(code, body, mime)

    def do_POST(self):
        if not self.local():
            return self.reply(403, {})
        if self.path == self.server.route + "/basic":
            return self.basic_form()
        if self.headers.get_content_type() != "application/json":
            return self.reply(403, {})
        base = "/api" + self.server.route
        if self.path not in {
            base + "/session", base + "/publish", base + "/grant", base + "/revoke",
            base + "/search", base + "/open", base + "/export", base + "/cite", base + "/resolve", base + "/study",
            base + "/date",
        }:
            return self.reply(404, {})
        try:
            length = int(self.headers.get("Content-Length", "0"))
            limit = 12288 if self.path.endswith("/study") else 8192 if self.path.endswith(("/cite", "/resolve")) else 4096
            if not 0 < length <= limit:
                return self.reply(413, {})
            payload = json.loads(self.rfile.read(length))
            if self.path.endswith("/session"):
                if (
                    not isinstance(payload, dict)
                    or set(payload) != {"account"}
                    or payload["account"] not in {"reader-a", "reader-b"}
                ):
                    return self.reply(400, {})
                result = {
                    "session": self.server.notebook.create_session(payload["account"]),
                    "local_notebook": self.server.notebook.local,
                }
            elif self.path.endswith("/date"):
                result = self.server.notebook.date_transfer(payload)
            elif self.path.endswith("/study"):
                notebook = self.server.notebook
                if not notebook.study or not isinstance(payload, dict):
                    return self.reply(400, {})
                result = notebook.study.handle(payload, notebook)
            elif self.path.endswith("/publish"):
                fields = {"session", "source", "text"} if self.server.notebook.local else {"session"}
                if (
                    not isinstance(payload, dict)
                    or set(payload) != fields
                    or not isinstance(payload["session"], str)
                ):
                    return self.reply(400, {})
                result = self.server.notebook.publish(
                    payload["session"], payload.get("source"), payload.get("text")
                )
            elif self.path.endswith("/grant") or self.path.endswith("/revoke"):
                if (
                    not isinstance(payload, dict)
                    or set(payload) != {"session"}
                    or not isinstance(payload["session"], str)
                ):
                    return self.reply(400, {})
                operation = self.server.notebook.grant if self.path.endswith("/grant") else self.server.notebook.revoke
                result = operation(payload["session"])
            elif self.path.endswith(("/cite", "/resolve")):
                mint = self.path.endswith("/cite")
                fields = {"session", "token", "index", "selector"} if mint else {"session", "citation"}
                if (not isinstance(payload, dict) or set(payload) != fields
                        or not isinstance(payload["session"], str)
                        or (mint and (not isinstance(payload["token"], str)
                                     or type(payload["index"]) is not int or payload["index"] < 0))):
                    return self.reply(400, {})
                result = self.server.notebook.quote(payload)
            elif self.path.endswith("/search"):
                if (
                    not isinstance(payload, dict)
                    or set(payload) not in ({"query"}, {"query", "session"})
                    or not isinstance(payload["query"], str)
                    or not 0 < len(payload["query"].strip()) <= 256
                    or (self.server.notebook.authority and not isinstance(payload.get("session"), str))
                ):
                    return self.reply(400, {})
                result = self.server.notebook.search(
                    payload["query"].strip(), payload.get("session")
                )
            else:
                if (
                    not isinstance(payload, dict)
                    or set(payload) not in ({"token", "index"}, {"token", "index", "session"})
                    or not isinstance(payload["token"], str)
                    or type(payload["index"]) is not int
                    or payload["index"] < 0
                ):
                    return self.reply(400, {})
                result = self.server.notebook.open(
                    payload["token"], payload["index"], payload.get("session")
                )
                if self.path.endswith("/export"):
                    record = {"format": "id.atlas-note.v1", "source": result["source"],
                              "provenance_id": result["provenance_id"], "text": result["text"]}
                    return self.reply(200, record, attachment=True)
        except Refused:
            return self.reply(
                409, {"error": "Result is stale or unavailable. Search again."}
            )
        except (ValueError, RecursionError):
            return self.reply(400, {"error": "Invalid request or policy."})
        except (OSError, KeyError, TypeError, sqlite3.Error, subprocess.SubprocessError):
            return self.reply(503, {"error": "Provider or policy unavailable."})
        self.reply(200, result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=18690)
    parser.add_argument(
        "--access-binary",
        default=os.environ.get("ID_ATLAS_NOTES_ACCESS"),
        help="ID session/grant authority executable (default: launcher sibling)",
    )
    parser.add_argument(
        "--policy", type=Path, help="Operator-managed fixture reader JSON"
    )
    parser.add_argument(
        "--state", type=Path,
        help="Persistent local ID grant snapshot (default: XDG state directory)",
    )
    parser.add_argument(
        "--notebook", type=Path,
        help="Opt in to a local two-note snapshot with demo accounts instead of samples",
    )
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument(
        "--atlas-binary",
        type=Path,
        help="Path to atlas-search (default: locate it on PATH)",
    )
    modes.add_argument(
        "--session-atlas-binary", type=Path,
        help="Use real Atlas FTS over the current ID session's permitted notes",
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
    access_binary = None if args.fixture or args.atlas_binary else args.access_binary
    if args.session_atlas_binary and (not access_binary or args.policy is not None):
        parser.error("--session-atlas-binary requires ID sessions and excludes --policy")
    if args.notebook and (not access_binary or args.state or args.policy):
        parser.error("--notebook requires ID sessions and excludes --state and --policy")
    if args.state is not None and access_binary is None:
        parser.error("--state requires the real ID session/grant authority")
    atlas = (
        args.atlas_binary
        if args.atlas_binary
        else None
        if args.fixture or access_binary
        else shutil.which("atlas-search")
    )
    if not args.fixture and not access_binary and not atlas:
        parser.error(
            "atlas-search was not found; supply --atlas-binary PATH or select --fixture"
        )
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    manifest = tomllib.loads((APP / "app.toml").read_text())
    state_path = args.notebook or args.state
    if access_binary and state_path is None:
        state_root = Path(os.environ.get("XDG_STATE_HOME", Path.home() / ".local" / "state"))
        state_path = state_root / "atlas-notes" / "grants.json"
    notebook = Notebook(binary, args.policy, access_binary, state_path, bool(args.notebook))
    with tempfile.TemporaryDirectory() as temp, contextlib.ExitStack() as stack:
        if notebook.authority:
            stack.callback(notebook.authority.close)
        if args.session_atlas_binary:
            notebook.session_atlas = SessionAtlas(args.session_atlas_binary, Path(temp))
            stack.callback(notebook.session_atlas.close)
        elif atlas and notebook.authority is None:
            notebook.atlas = stack.enter_context(
                running_atlas(
                    atlas, Path(temp), notebook.documents(notebook.initial_reader)
                )
            )
        with HTTPServer(("127.0.0.1", args.port), Handler) as server:
            server.form_nonce = secrets.token_urlsafe(32)
            server.notebook = notebook
            server.route = manifest["interfaces"]["web"]["route"]
            backend = (
                "ID sessions with isolated Atlas HTTP/FTS"
                if notebook.session_atlas
                else "ID sessions and grant-derived reader scope"
                if notebook.authority
                else "real Atlas HTTP/FTS" if notebook.atlas else "ID local exact fixture"
            )
            print(
                f"{manifest['app']['name']} ({backend}) http://127.0.0.1:{server.server_port}{server.route}",
                flush=True,
            )
            server.serve_forever()


if __name__ == "__main__":
    main()
