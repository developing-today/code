#!/usr/bin/env python3
"""Usage: verify_authored.py ID_BINARY ACCESS_BINARY. Temporary synthetic notes only."""

from pathlib import Path
import subprocess
import sys
import tempfile

from verify_grant import request, stop_service


def verify(binary, access):
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "local.json"
        command = [binary, "--port", "0", "--access-binary", access, "--notebook", path]
        service = subprocess.Popen(command, stdout=subprocess.PIPE, text=True)
        try:
            line = service.stdout.readline()
            port = int(line.split("127.0.0.1:")[1].split("/")[0])

            def call(op, payload, code=200):
                status, data = request(port, op, payload)
                assert status == code, (op, status, data)
                return data

            owner = call("session", {"account": "reader-a"})["session"]
            reader = call("session", {"account": "reader-b"})["session"]
            assert not path.exists()
            # A competing writer must fail before opening another service.
            assert subprocess.run(
                [access, "--notebook", path], stdin=subprocess.DEVNULL,
                stderr=subprocess.PIPE, timeout=5,
            ).returncode != 0
            note = {"session": owner, "source": "note-a", "text": "Orchard 一"}
            call("publish", {**note, "session": reader}, 400)
            call("publish", {**note, "source": "note-c"}, 400)
            call("publish", {**note, "text": "界" * 342}, 400)
            call("publish", {"session": owner}, 400)
            call("grant", {"session": owner}, 400)
            assert not path.exists()
            assert call("publish", note)["published"] == ["note-a@r1"]
            assert path.stat().st_mode & 0o077 == 0
            assert call("grant", {"session": owner})["granted"] == "note-a@r1"
            call("publish", {**note, "source": "note-b"})
            search = {"query": "orchard", "session": reader}
            page = call("search", search)
            assert [h["provenance_id"] for h in page["response"]["hits"]] == ["pub-local-note-a-r1"]
            selection = {"token": page["token"], "index": 0, "session": reader}
            assert call("open", selection)["text"] == note["text"]
            assert call("publish", {**note, "text": "Orchard 二"})["published"] == ["note-a@r2"]
            assert not call("search", search)["response"]["hits"]
            assert call("grant", {"session": owner})["granted"] == "note-a@r2"
            for op in ("open", "export"):
                call(op, selection, 409)
            assert call("search", search)["response"]["hits"][0]["source"]["revision_id"] == "r2"
            assert call("revoke", {"session": owner})["revoked"]
            assert not call("search", search)["response"]["hits"]
            print("PASS authored ID notebook: owner, lock, bounds, exact grant, replacement, revoke")
        finally:
            stop_service(service)
        # Neither mode may reinterpret or overwrite the other mode's state.
        saved = path.read_bytes()
        assert subprocess.run(
            [access, "--state", path], stdin=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=5,
        ).returncode != 0
        assert path.read_bytes() == saved


if __name__ == "__main__":
    verify(*sys.argv[1:])
