#!/usr/bin/env python3
"""Oracle: Reader B sees and opens note-a@r2, and cannot see/open note-b@r1."""

import argparse
import http.client
import json
import os
from pathlib import Path
import subprocess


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


def verify(binary, access_binary):
    environment = {**os.environ, "ID_ATLAS_NOTES_ACCESS": str(access_binary)}
    with subprocess.Popen(
        [str(binary), "--port", "0", "--access-binary", str(access_binary)],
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

            status, reader = request(
                port, "search", {"query": "orchard", "session": reader_session["session"]}
            )
            assert status == 200
            assert [hit["source"] for hit in reader["response"]["hits"]] == [
                {"source_id": "note-a", "revision_id": "r2"}
            ]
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
            print("PASS ID sessions, owner publication, grant-scoped search/open, and unshared denial")
        finally:
            app.terminate()
            app.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--access-binary", required=True, type=Path)
    args = parser.parse_args()
    verify(args.binary.resolve(), args.access_binary.resolve())
