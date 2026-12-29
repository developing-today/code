#!/usr/bin/env python3
"""Oracle: grant revocation denies stale receipts and survives Atlas Notes restart.

Command line: verify_grant.py --binary PATH --access-binary PATH --receipt PATH.
"""

import argparse
import contextlib
import http.client
import json
import os
from pathlib import Path
import pty
import re
import select
import sqlite3
import subprocess
import tempfile
import time


def request(port, action, body):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    try:
        conn.request(
            "POST",
            "/api/atlas-notes/" + action,
            json.dumps(body),
            {"Content-Type": "application/json"},
        )
        response = conn.getresponse()
        return response.status, json.loads(response.read())
    finally:
        conn.close()


def verify(binary, access_binary, session_atlas=None):
    environment = {**os.environ, "ID_ATLAS_NOTES_ACCESS": str(access_binary)}
    state_directory = tempfile.TemporaryDirectory(prefix="atlas-notes-grant-")
    runtime = Path(state_directory.name)
    environment["TMPDIR"] = str(runtime)

    def projection(*expected):
        databases = list(runtime.rglob("notebook.db"))
        if not expected:
            assert databases == []
            return
        path, = databases
        with contextlib.closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
            assert list(db.execute("SELECT id FROM sessions ORDER BY id")) == [(x,) for x in expected]
            assert db.execute("SELECT count(*) FROM chunks_fts").fetchone()[0] == len(expected)
        return path

    with subprocess.Popen(
        [
            str(binary), "--port", "0", "--access-binary", str(access_binary),
            "--state", str(runtime / "grants.json"),
            *(["--session-atlas-binary", str(session_atlas)] if session_atlas else []),
        ],
        stdout=subprocess.PIPE,
        text=True,
        env=environment,
    ) as app:
        try:
            startup = app.stdout.readline()
            if not startup:
                raise RuntimeError("Atlas Notes exited before providing its URL")
            port = int(startup.split("127.0.0.1:")[1].split("/")[0])
            _, owner_session = request(port, "session", {"account": "reader-a"})
            _, reader_session = request(port, "session", {"account": "reader-b"})
            assert request(port, "publish", {"session": reader_session["session"]})[0] == 400
            assert request(port, "grant", {"session": reader_session["session"]})[0] == 400
            assert request(port, "revoke", {"session": reader_session["session"]})[0] == 400
            status, ungranted = request(
                port, "search", {"query": "orchard", "session": reader_session["session"]}
            )
            assert status == 200 and ungranted["response"]["hits"] == []
            projection()
            status, granted = request(port, "grant", {"session": owner_session["session"]})
            assert status == 200 and granted["granted"] == "note-a@r2" and not granted["already_active"]
            status, published = request(port, "publish", {"session": owner_session["session"]})
            assert status == 200 and published["published"] == ["note-a@r2", "note-b@r1"]

            status, owner = request(
                port, "search", {"query": "orchard", "session": owner_session["session"]}
            )
            assert status == 200
            assert [hit["source"] for hit in owner["response"]["hits"]] == [
                {"source_id": "note-a", "revision_id": "r2"},
                {"source_id": "note-b", "revision_id": "r1"},
            ]

            if session_atlas:
                before = projection("pub-a2", "pub-b1")
                status, unchanged = request(port, "grant", {"session": owner_session["session"]})
                assert status == 200 and unchanged["already_active"]
                status, winter = request(
                    port, "search", {"query": "pruning", "session": owner_session["session"]}
                )
                assert status == 200 and [h["provenance_id"] for h in winter["response"]["hits"]] == ["pub-b1"]
                assert projection("pub-a2", "pub-b1") == before

            status, reader = request(
                port, "search", {"query": "orchard", "session": reader_session["session"]}
            )
            assert status == 200
            assert [hit["source"] for hit in reader["response"]["hits"]] == [
                {"source_id": "note-a", "revision_id": "r2"}
            ]
            if session_atlas:
                projection("pub-a2")
                assert not before.exists()
            status, opened = request(
                port,
                "open",
                {"token": reader["token"], "index": 0, "session": reader_session["session"]},
            )
            assert status == 200 and opened["source"] == reader["response"]["hits"][0]["source"]
            assert opened["text"] == "The orchard ledger records spring grafts."

            denied, _ = request(
                port,
                "open",
                {"token": owner["token"], "index": 1, "session": reader_session["session"]},
            )
            assert denied == 409, "Reader B must not open Reader A's unshared search receipt"
            if session_atlas:
                assert request(port, "revoke", {"session": owner_session["session"]})[0] == 200
                projection()
                stale = {"token": reader["token"], "index": 0, "session": reader_session["session"]}
                for action in ("open", "export"):
                    assert request(port, action, stale)[0] == 409
                search = {"query": "orchard", "session": reader_session["session"]}
                status, empty = request(port, "search", search)
                assert status == 200 and empty["response"]["hits"] == [] and empty["token"]
                projection()
                assert request(port, "grant", {"session": owner_session["session"]})[0] == 200
                status, again = request(port, "search", search)
                assert status == 200 and len(again["response"]["hits"]) == 1
                for action in ("open", "export"):
                    assert request(port, action, stale)[0] == 409
                    assert request(port, action, {**stale, "token": again["token"]})[0] == 200
                projection("pub-a2")
                print("PASS real Atlas FTS projection reuse, reader rotation, revoke, and regrant")
            print("PASS ID sessions, owner publication, grant-scoped search/open, and unshared denial")
        finally:
            app.terminate()
            app.wait(timeout=10)
            state_directory.cleanup()


def read_prompt(master, timeout=20):
    data = bytearray()
    deadline = time.monotonic() + timeout
    while not data.endswith(b"> "):
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([master], [], [], remaining)[0]:
            raise TimeoutError(f"No terminal prompt after {bytes(data)!r}")
        chunk = os.read(master, 4096)
        if not chunk:
            raise RuntimeError(f"Terminal exited before its prompt: {bytes(data)!r}")
        data.extend(chunk)
    return data.decode().replace("\r\n", "\n")


class Terminal:
    def __init__(self, binary, port):
        self.master, slave = pty.openpty()
        self.process = subprocess.Popen(
            [str(binary), "text", "--port", str(port)],
            stdin=slave,
            stdout=slave,
            stderr=slave,
            env=os.environ.copy(),
        )
        os.close(slave)
        self.startup = read_prompt(self.master)

    def command(self, value):
        os.write(self.master, (value + "\n").encode())
        return read_prompt(self.master)

    def close(self):
        if self.process.poll() is None:
            try:
                os.write(self.master, b"quit\n")
                read_prompt(self.master)
                self.process.wait(timeout=10)
            except (OSError, TimeoutError, subprocess.TimeoutExpired):
                self.process.kill()
                self.process.wait(timeout=10)
        os.close(self.master)


def start_service(binary, access_binary, state_path, port=0, session_atlas=None):
    process = subprocess.Popen(
        [
            str(binary), "--port", str(port), "--access-binary", str(access_binary),
            "--state", str(state_path),
            *(["--session-atlas-binary", str(session_atlas)] if session_atlas else []),
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    ready, _, _ = select.select([process.stdout], [], [], 20)
    if not ready:
        process.terminate()
        process.wait(timeout=10)
        raise TimeoutError("Atlas Notes did not publish its local URL")
    line = process.stdout.readline()
    match = re.search(r"http://127\.0\.0\.1:(\d+)/atlas-notes", line)
    if not match:
        process.terminate()
        process.wait(timeout=10)
        raise RuntimeError(f"Atlas Notes did not start: {line.rstrip()}")
    return process, int(match.group(1))


def stop_service(process):
    if process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=10)


def verify_terminal_revocation(binary, access_binary, receipt_path, session_atlas=None):
    receipt_path.parent.mkdir(parents=True, exist_ok=True)
    terminals = []
    service = None
    with tempfile.TemporaryDirectory(prefix="atlas-notes-terminal-revocation-") as temporary:
        state_path = Path(temporary) / "grants.json"
        try:
            service, port = start_service(binary, access_binary, state_path, session_atlas=session_atlas)
            owner = Terminal(binary, port)
            reader = Terminal(binary, port)
            terminals.extend((owner, reader))
            assert "ID session: Reader A" in owner.startup
            assert "ID session: Reader A" in reader.startup
            assert "Reader B" in reader.command("reader b")
            assert "Created note-a@r2 and note-b@r1" in owner.command("publish")
            before_grant = reader.command("search orchard")
            assert "No matches." in before_grant
            grant = owner.command("grant")
            assert "Granted Reader B access to note-a@r2" in grant

            before = reader.command("search orchard")
            assert "1. note-a @ r2" in before and "note-b @ r1" not in before
            opened = reader.command("open 1")
            assert "Opened: note-a @ r2" in opened
            assert "The orchard ledger records spring grafts." in opened

            revoked = owner.command("revoke")
            assert "Revoked Reader B's note-a@r2 grant" in revoked
            stale = reader.command("open 1")
            assert "open refused (HTTP 409)" in stale and "search again" in stale.lower()
            after_revoke = reader.command("search orchard")
            assert "No matches." in after_revoke
            assert "note-a @ r2" not in after_revoke and "note-b @ r1" not in after_revoke

            stop_service(service)
            service, _ = start_service(binary, access_binary, state_path, port, session_atlas)
            assert "Reader A" in owner.command("reader a")
            assert "Created note-a@r2 and note-b@r1" in owner.command("publish")
            owner_after_restart = owner.command("search orchard")
            assert "1. note-a @ r2" in owner_after_restart
            assert "2. note-b @ r1" in owner_after_restart

            assert "Reader B" in reader.command("reader b")
            reader_after_restart = reader.command("search orchard")
            assert "No matches." in reader_after_restart
            assert "note-a @ r2" not in reader_after_restart
            assert "note-b @ r1" not in reader_after_restart

            record = {
                "host": "terminal",
                "provider": "atlas-fts" if session_atlas else "id-reference",
                "pre_grant_search": [],
                "grant": "Reader A granted Reader B read access to note-a@r2",
                "pre_revoke_search": ["note-a@r2"],
                "pre_revoke_open": "allowed",
                "revoke": "Reader A revoked Reader B grant through current ID session",
                "stale_receipt_open": "denied with HTTP 409",
                "post_revoke_search": [],
                "restart": "same persistent GrantSet state file",
                "reader_a_after_restart": ["note-a@r2", "note-b@r1"],
                "reader_b_after_restart": [],
                "oracle": "revoked note-a@r2 and unshared note-b@r1 remain invisible to Reader B",
            }
            receipt_path.write_text(json.dumps(record, indent=2) + "\n")
            print("Terminal receipt: grant, search, open, revoke, stale denial, restart denial; note-b@r1 remained hidden from Reader B.")
        finally:
            for terminal in terminals:
                terminal.close()
            if service is not None:
                stop_service(service)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--access-binary", required=True, type=Path)
    parser.add_argument("--session-atlas-binary", type=Path)
    parser.add_argument("--receipt", required=True, type=Path)
    args = parser.parse_args()
    if not args.binary.is_file() or not args.access_binary.is_file():
        parser.error("--binary and --access-binary must name executable files")
    verify(args.binary.resolve(), args.access_binary.resolve())
    if args.session_atlas_binary:
        verify(args.binary.resolve(), args.access_binary.resolve(), args.session_atlas_binary.resolve())
    verify_terminal_revocation(
        args.binary.resolve(), args.access_binary.resolve(), args.receipt.resolve(), args.session_atlas_binary
    )
