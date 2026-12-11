#!/usr/bin/env python3
"""Exercise real HTTP policy changes. Run with the installed app launcher."""

import argparse
import http.client
import json
import os
import socket
from pathlib import Path
import subprocess
import tempfile

APP = Path(__file__).resolve().parent


def post(port, operation, request):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
    try:
        conn.request(
            "POST",
            "/api/atlas-notes/" + operation,
            json.dumps(request),
            {"Content-Type": "application/json"},
        )
        response = conn.getresponse()
        return response.status, json.loads(response.read())
    finally:
        conn.close()


def verify(binary, atlas):
    with tempfile.TemporaryDirectory() as tmp:
        policy = Path(tmp) / "policy.json"
        reader = json.loads((APP / "notebook.json").read_text())["reader"]
        policy.write_text(json.dumps(reader))
        cmd = [binary, "--port", "0", "--policy", str(policy)]
        cmd += ["--atlas-binary", atlas] if atlas else ["--fixture"]
        runtime = Path(tmp) / "runtime"
        runtime.mkdir()
        descendants = []
        with subprocess.Popen(
            cmd,
            stdout=subprocess.PIPE,
            text=True,
            env={**os.environ, "TMPDIR": str(runtime)},
        ) as child:
            try:
                startup = child.stdout.readline()
                if not startup:
                    raise RuntimeError("app exited before providing its URL")
                print(startup.strip(), flush=True)
                port = int(startup.split("127.0.0.1:")[1].split("/")[0])
                child_list = Path(f"/proc/{child.pid}/task/{child.pid}/children")
                if atlas and child_list.is_file():
                    descendants = child_list.read_text().split()
                    assert len(descendants) == 1, (
                        "expected exactly the isolated Atlas child"
                    )
                status, page = post(port, "search", {"query": "orchard"})
                assert (
                    status == 200 and page["response"]["status"]["kind"] == "ready"
                ), page
                hits = page["response"]["hits"]
                assert [h["source"]["source_id"] for h in hits] == [
                    "note-a",
                    "note-b",
                ], hits
                assert [h["source"]["revision_id"] for h in hits] == ["r2", "r1"]
                assert [e["edge_id"] for e in hits[0]["permitted_links"]] == ["a-to-b"]
                selection = {"token": page["token"], "index": 0}
                ok, opened = post(port, "open", selection)
                assert ok == 200 and opened["source"] == hits[0]["source"]
                forbidden, _ = post(port, "open", {**selection, "reader": reader})
                assert forbidden == 400
                forged, _ = post(port, "open", {"token": "unissued", "index": 0})
                assert forged == 409
                empty, zero = post(port, "search", {"query": "quasarzz"})
                assert empty == 200 and zero["response"]["hits"] == []
                reader["policy_epoch"] += 1
                reader["allowed_revisions"] = [
                    s for s in reader["allowed_revisions"] if s["source_id"] != "note-a"
                ]
                updated = policy.with_suffix(".new")
                updated.write_text(json.dumps(reader))
                updated.replace(policy)
                denied, stale = post(port, "open", selection)
                assert denied == 409 and "text" not in stale, (denied, stale)
                _, fresh = post(port, "search", {"query": "orchard"})
                if atlas:
                    assert fresh["response"]["status"]["kind"] == "unavailable"
                else:
                    assert [
                        h["source"]["source_id"] for h in fresh["response"]["hits"]
                    ] == ["note-b"]
                print(
                    "PASS exact open, permitted link, empty search, forged receipt, client authority rejection, and revocation"
                )
            finally:
                child.terminate()
                child.wait(timeout=12)
        for pid in descendants:
            assert not Path(f"/proc/{pid}").exists(), "orphaned Atlas service"
        assert not any(runtime.iterdir()), (
            "temporary corpus or service config survived shutdown"
        )
        with socket.socket() as probe:
            probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            probe.bind(("127.0.0.1", port))
        print(
            "PASS clean shutdown: listener released, temporary corpus removed, no surviving Atlas child"
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True)
    parser.add_argument("--atlas-binary")
    args = parser.parse_args()
    verify(args.binary, args.atlas_binary)
