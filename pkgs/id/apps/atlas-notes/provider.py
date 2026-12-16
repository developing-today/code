"""Run a real Atlas FTS service over a physically reader-scoped synthetic index."""

import contextlib
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import secrets
import sqlite3
import subprocess
import tempfile
import time

SCHEMA = """
CREATE TABLE sessions (id TEXT PRIMARY KEY,title TEXT,client TEXT,created_at TEXT);
CREATE TABLE messages (id TEXT PRIMARY KEY,session_id TEXT,role TEXT,text TEXT);
CREATE TABLE chunks (id INTEGER PRIMARY KEY,message_id TEXT,chunk_idx INTEGER,text TEXT,content_hash TEXT UNIQUE,sensitivity TEXT);
CREATE TABLE session_labels (session_id TEXT PRIMARY KEY,client TEXT,kind TEXT,topics TEXT,projects TEXT,sensitivity TEXT,confidence TEXT,scheme TEXT);
CREATE VIRTUAL TABLE chunks_fts USING fts5(text);
"""


def index_documents(path, documents):
    """Index visible text once, retaining each publication in the reader's projection."""
    representatives = {}
    occurrences = {}
    with contextlib.closing(sqlite3.connect(path)) as db:
        db.executescript(SCHEMA)
        # The representative is a transport detail. Choose it independently
        # of ingestion order, after the caller has applied reader policy.
        for doc in sorted(documents, key=lambda d: (
            d["source"]["source_id"], d["source"]["revision_id"], d["provenance_id"]
        )):
            sid = doc["provenance_id"]
            text = doc["text"]
            db.execute(
                "INSERT INTO sessions VALUES (?,?,?,?)", (sid, sid, "id", "2026-01-01")
            )
            db.execute(
                "INSERT INTO messages VALUES (?,?,?,?)", (sid, sid, "user", text)
            )
            db.execute(
                "INSERT INTO session_labels VALUES (?,?,?,?,?,?,?,?)",
                (sid, "id", "note", "[]", "[]", "shareable", "high", "1.0"),
            )
            # Exact text is the local grouping key. Keep this fixture's
            # SHA-256 convention, without salting or changing Atlas identity.
            representative = representatives.setdefault(text, sid)
            occurrences.setdefault(representative, []).append(sid)
            if sid != representative:
                continue
            cid = len(representatives)
            digest = hashlib.sha256(text.encode("utf-8")).hexdigest()
            db.execute(
                "INSERT INTO chunks VALUES (?,?,0,?,?,?)",
                (cid, sid, text, digest, "shareable"),
            )
            db.execute("INSERT INTO chunks_fts (rowid,text) VALUES (?,?)", (cid, text))
        db.commit()
    return occurrences


class Atlas:
    def __init__(self, port, token, occurrences):
        self.occurrences = occurrences
        self.port = port
        self.token = token

    def request(self, method, path, body=None):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
        try:
            conn.request(
                method,
                path,
                json.dumps(body) if body is not None else None,
                {
                    "Content-Type": "application/json",
                    "Authorization": "Bearer " + self.token,
                },
            )
            response = conn.getresponse()
            if response.status != 200:
                raise OSError("Atlas request failed")
            return json.loads(response.read(1024 * 1024))
        finally:
            conn.close()

    def search(self, query):
        page = self.request(
            "POST",
            "/v1/search",
            {
                "query": query,
                "mode": "fts",
                "k": 10,
                "pool": 10,
                "ceiling": "shareable",
                "group_by_session": False,
            },
        )
        if (
            page["status"] != "done"
            or page["effective_ceiling"] not in ("public", "shareable")
            or page.get("next_cursor")
            or page.get("effective_corpora")
        ):
            raise ValueError("unexpected Atlas result scope or incomplete page")
        return [
            publication
            for row in page["results"]
            for publication in self.occurrences[row["session_id"]]
        ]


@contextlib.contextmanager
def running_atlas(binary, directory, documents):
    database = directory / "notebook.db"
    occurrences = index_documents(database, documents)
    token = secrets.token_urlsafe(32)
    config = directory / "atlas.json"
    with open(
        config, "x", opener=lambda path, flags: os.open(path, flags, 0o600)
    ) as handle:
        json.dump(
            {
                "clients": [
                    {"name": "notebook", "token": token, "ceiling_cap": "shareable"}
                ]
            },
            handle,
        )
    env = {"HOME": str(directory), "PATH": os.environ.get("PATH", "")}
    command = [
        str(Path(binary).resolve()),
        "serve",
        "--config",
        str(config),
        "--local-db",
        str(database),
        "--listen",
        "127.0.0.1:0",
    ]
    # Atlas binds its own ephemeral port and announces the bound address.
    # Reading the child-owned startup log avoids handing a token to another
    # process between a probe bind and Atlas taking over that address.
    log = directory / "startup.log"
    with log.open("wb") as diagnostics:
        child = subprocess.Popen(command, env=env, stderr=diagnostics)
    try:
        for _ in range(150):
            if child.poll() is not None:
                tail = log.read_text(errors="replace")[-512:]
                raise RuntimeError(
                    f"isolated Atlas process exited before serving: {tail}"
                )
            match = re.search(
                r"^atlas-search: serving on http://127\.0\.0\.1:(\d+) ",
                log.read_text(errors="replace"),
                re.MULTILINE,
            )
            if match:
                client = Atlas(int(match[1]), token, occurrences)
                client.request("GET", "/health")
                break
            time.sleep(0.1)
        else:
            raise RuntimeError("isolated Atlas did not become ready")
        yield client
    finally:
        child.terminate()
        try:
            child.wait(timeout=5)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait()


class SessionAtlas:
    """One physical reader projection, owned by the serial HTTPServer."""

    def __init__(self, binary, directory):
        self.binary = binary
        self.directory = directory
        self.stack = contextlib.ExitStack()
        self.key = None
        self.client = None

    def close(self):
        self.key = self.client = None
        self.stack.close()

    def search(self, query, reader, generation, documents):
        # Include exact visible content and permissions, even for an unchanged epoch.
        key = json.dumps([reader, generation, documents], sort_keys=True)
        if self.key != key:
            self.close()
            if not documents:
                return []
            with contextlib.ExitStack() as pending:
                work = pending.enter_context(tempfile.TemporaryDirectory(dir=self.directory))
                client = pending.enter_context(
                    running_atlas(self.binary, Path(work), documents)
                )
                self.stack = pending.pop_all()
                self.client = client
                self.key = key
        return self.client.search(query)
