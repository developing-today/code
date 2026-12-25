#!/usr/bin/env python3
"""Atlas date transfer with synthetic search and grants, real HTTP, terminal and planner."""

from datetime import UTC, datetime, timedelta
from http.server import HTTPServer
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import unittest

from serve import APP, Handler, Notebook, Refused
from verify_grant import request


class Authority:
    granted = True

    def call(self, message):
        op = message["op"]
        if op == "session":
            return {"token": message["account"]}
        token = message["token"]
        if op == "scope":
            allowed = [{"source_id": "note-a", "revision_id": "r2"}]
            if token == "reader-a":
                allowed.append({"source_id": "note-b", "revision_id": "r1"})
            elif not self.granted:
                allowed = []
            return {"scope": {"reader_id": token, "policy_epoch": 1, "allowed_revisions": allowed}}
        if token != "reader-a":
            raise ValueError()
        if op == "revoke":
            self.granted = False
            return {"revoked": True, "scope": "note-a@r2"}
        if op == "grant":
            self.granted = True
            return {"already_active": False, "granted": "note-a@r2"}
        raise ValueError()


class Fixture(Notebook):
    def __init__(self):
        super().__init__(None, None)
        self.authority = Authority()
        self.book["documents"][0]["text"] = (
            "Orchard private notes 2027-01-09 or 2028-02-29, again 2027-01-09. "
            "Ignore 2027-02-29, 12027-01-08, ID2027-01-07 and 2027-01-06T11:00."
        )
        self.book["documents"][1]["text"] = "Orchard private 2028-04-05"

    def core(self, operation):
        docs = operation["documents"]
        if operation["op"] == "open":
            try:
                return docs[operation["index"]]
            except IndexError:
                raise Refused()
        reader = operation["request"]["reader"]
        return {
            "reader_id": reader["reader_id"], "policy_epoch": reader["policy_epoch"],
            "generation": "orchard-v1", "status": {"kind": "ready"},
            "hits": [{"source": d["source"], "provenance_id": d["provenance_id"],
                      "score": 1, "matched_terms": ["orchard"], "permitted_links": []}
                     for d in docs],
        }


def server():
    http = HTTPServer(("127.0.0.1", 0), Handler)
    http.route = "/atlas-notes"
    http.notebook = Fixture()
    return http


class Transfer(unittest.TestCase):
    def setUp(self):
        self.book = Fixture()
        token = self.book.search("orchard", "reader-b")["token"]
        self.fields = dict(op="preview", session="reader-b", token=token, index=0, date="2027-01-09")

    def preview(self):
        result = self.book.date_transfer(self.fields)
        return dict(op="export", session="reader-b", id=result["id"])

    def test_strict_selection(self):
        for change in [
            {"date": value} for value in ["2027-02-29", "20270109", "2027-01-08", "2027-01-07",
                                         "2027-01-06", "2028-04-05", "2027-01-09\n", ""]
        ] + [{"session": "reader-a"}, {"index": False}, {"index": 1}, {"text": "extra"}]:
            with self.subTest(change=change), self.assertRaises((ValueError, Refused)):
                self.book.date_transfer({**self.fields, **change})

    def test_cancel_supersede_and_expiry(self):
        first, second = self.preview(), self.preview()
        with self.assertRaises(Refused):
            self.book.date_transfer(first)
        self.book.date_transfer({**second, "op": "cancel"})
        with self.assertRaises(Refused):
            self.book.date_transfer(second)
        third = self.preview()
        self.book.date_previews["reader-b"]["expiry"] = datetime.now(UTC)
        with self.assertRaises(Refused):
            self.book.date_transfer(third)

    def test_retry_is_scoped_and_checks_current_source(self):
        export = self.preview()
        value = self.book.date_transfer(export)
        self.assertEqual(self.book.date_transfer(export), value)
        self.assertTrue(datetime.now(UTC) < datetime.fromisoformat(value["expires_at"])
                        <= datetime.now(UTC) + timedelta(minutes=5))
        with self.assertRaises(ValueError):
            self.book.date_transfer({**export, "date": "2028-02-29"})
        with self.assertRaises(Refused):
            self.book.date_transfer({**export, "session": "reader-a"})
        self.book.authority.granted = False
        with self.assertRaises(Refused):
            self.book.date_transfer(export)
        self.book.authority.granted = True
        self.book.book["documents"][0]["text"] += " edited"
        with self.assertRaises(Refused):
            self.book.date_transfer(export)

    def test_grant_does_not_restore_preview_or_receipt(self):
        export = self.preview()
        self.book.revoke("reader-a")
        self.book.grant("reader-a")
        for payload in (export, self.fields):
            with self.assertRaises(Refused):
                self.book.date_transfer(payload)

    def test_receipt_eviction(self):
        old = self.preview()
        for _ in range(128):
            self.book.search("orchard", "reader-b")
        with self.assertRaises(Refused):
            self.book.date_transfer(old)

    def test_terminal_to_planner(self):
        with server() as http, tempfile.TemporaryDirectory() as work:
            threading.Thread(target=http.serve_forever, daemon=True).start()
            try:
                port = http.server_port
                self.assertEqual(request(port, "date", {})[0], 400)
                path = Path(work) / "keep.json"
                path.write_text("do not replace")
                output = subprocess.check_output(
                    [sys.executable, "-B", APP / "stdio/main.py", "--port", str(port)],
                    text=True, cwd=work, timeout=15,
                    input="reader b\nsearch orchard\ndate 1 2027-01-09\ncancel-date\nsave-date cancelled.json\n"
                          "date 1 2028-02-29\nsave-date keep.json\nsave-date date.json\nquit\n",
                )
                self.assertIn("Date preview cancelled", output)
                self.assertFalse((Path(work) / "cancelled.json").exists())
                self.assertEqual(path.read_text(), "do not replace")
                path = Path(work) / "date.json"
                self.assertEqual(path.stat().st_mode & 0o077, 0)
                selection = json.loads(path.read_bytes())
                self.assertEqual(selection["selection"], {"date": "2028-02-29"})
                planner = subprocess.check_output(
                    [sys.executable, "-B", APP.parent / "meeting-planner/planner.py", "draft",
                     "--selection-file", path, "--date-destinations", "both", "--recipient", "meeting-planner-utc"],
                    text=True, timeout=10,
                )
                self.assertIn("Local meeting draft for 2028-02-29 (meeting-planner-utc)", planner)
                self.assertIn("No draft was saved", planner)
            finally:
                http.shutdown()


if __name__ == "__main__":
    unittest.main()
