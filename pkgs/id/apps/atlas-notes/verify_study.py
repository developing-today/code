#!/usr/bin/env python3
"""Run verify_study.py to exercise the transfer without network or a test clock delay."""

import json
from pathlib import Path
import sqlite3
import tempfile
import unittest

import citation
from study_transfer import Study, MAX_CARDS, MAX_PENDING, TTL


class Notebook:
    def __init__(self):
        self.doc = {"source": {"source_id": "note-a", "revision_id": "r1"},
                    "current": True, "provenance_id": "pub-local-note-a-r1",
                    "text": "Café adjacent to Cafe\u0301 secret🍏"}
        self.allow = True

    def reader(self, token):
        return {"reader_id": token, "granted": self.allow}

    def documents(self, scope):
        return [self.doc] if scope["granted"] else []


class Transfer(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "local.json"
        self.now = 0
        self.study = Study(self.path, lambda: self.now)
        self.notebook = Notebook()
        self.selector = {"type": citation.SELECTOR, "exact": "Cafe\u0301",
                         "prefix": "adjacent to ", "suffix": " secret🍏"}
        self.record = citation.create(self.notebook.doc, self.selector)
        self.start = dict(citation=self.record, question="What is next to the first one?")

    def call(self, op, session="b", **fields):
        return self.study.handle({"op": op, "session": session, **fields}, self.notebook)

    def preview(self):
        return self.call("preview", **self.start)["id"]

    def test_decline_expiry_and_ambiguity(self):
        key = self.preview()
        self.assertEqual(self.call("cancel", id=key), {"kind": "cancelled"})
        self.assertEqual(self.call("confirm", id=key), {"kind": "unavailable"})
        key = self.preview()
        self.now = TTL
        self.assertEqual(self.call("confirm", id=key), {"kind": "unavailable"})
        self.record["selector"] = {"exact": "Café", "type": citation.SELECTOR}
        self.assertEqual(self.call("preview", **self.start), {"kind": "unavailable"})
        self.assertFalse(self.study.path.exists())

    def test_restart_after_lost_ack_and_no_plaintext(self):
        key = self.preview()
        for op in ("review", "confirm", "cancel"):
            self.assertEqual(self.call(op, "a", id=key), {"kind": "unavailable"})
        self.assertEqual(self.call("review", id=key)["selector"]["exact"], "Café")
        receipt = self.call("confirm", id=key)
        self.assertEqual(receipt, {"kind": "saved", "id": key})
        self.assertEqual(self.study.path.stat().st_mode & 0o077, 0)
        self.study = Study(self.path)
        for _ in range(128):
            self.assertEqual(self.call("confirm", id=key), receipt)
        card, = self.call("deck")["cards"]
        self.assertNotIn("back", card)
        self.assertEqual(card["answer_mode"], "reference-only")
        self.assertEqual(self.call("deck", "a")["cards"], [])
        self.assertEqual(self.call("reveal", "a", id=key), {"kind": "unavailable"})
        self.assertEqual(self.call("forget", "a", id=key), {"kind": "unavailable"})
        self.assertEqual(self.call("reveal", id=key)["text"], "Café")
        self.assertEqual(self.call("copy", id=key)["cards"][0]["back"], "Café")
        self.assertEqual(self.call("deck")["cards"], [card])
        for text in ("Café", "Cafe\u0301", "adjacent", "secret"):
            self.assertNotIn(text.encode(), self.study.path.read_bytes())
        self.notebook.allow = False
        for op in ("reveal", "copy"):
            self.assertEqual(self.call(op, id=key), {"kind": "unavailable"})
        self.assertEqual(self.call("deck")["cards"], [card])
        self.notebook.allow = True
        self.notebook.doc["provenance_id"] = "other-publication"
        self.assertEqual(self.call("reveal", id=key), {"kind": "unavailable"})
        self.notebook.doc["provenance_id"] = self.record["provenance_id"]
        self.notebook.doc["source"] = {"source_id": "note-a", "revision_id": "r2"}
        self.assertEqual(self.call("reveal", id=key), {"kind": "unavailable"})

    def test_access_loss_and_mutated_selector_refused(self):
        key = self.preview()
        self.notebook.allow = False
        self.assertEqual(self.call("confirm", id=key), {"kind": "unavailable"})
        self.notebook.allow = True
        self.assertEqual(self.call("confirm", id=key), {"kind": "unavailable"})
        self.assertFalse(self.study.path.exists())
        key = self.preview()
        self.call("confirm", id=key)
        db = sqlite3.connect(self.study.path)
        with db:
            saved = json.loads(db.execute("SELECT value FROM cards").fetchone()[0])
            saved["positions"] = [0, 4, 0, 0]
            db.execute("UPDATE cards SET value=?", (json.dumps(saved),))
        db.close()
        self.assertEqual(self.call("reveal", id=key), {"kind": "unavailable"})

    def test_limits_and_reader_isolation(self):
        self.assertEqual(self.call("preview", citation=self.record, question="Cafe\u0301?")["kind"],
                         "answer_in_question")
        for question in ("   ", "🍏" * 65, "line\nbreak"):
            with self.assertRaises(ValueError):
                self.call("preview", citation=self.record, question=question)
        self.start["question"] = "🍏" * 64
        keys = [self.preview() for _ in range(MAX_PENDING)]
        self.assertEqual(self.call("preview", **self.start)["kind"], "full")
        self.assertEqual(self.call("preview", "a", **self.start)["kind"], "preview")
        for key in keys:
            self.assertEqual(self.call("confirm", id=key)["kind"], "saved")
        self.assertEqual(self.call("preview", **self.start)["kind"], "full")
        self.assertEqual(len(self.call("deck")["cards"]), MAX_CARDS)
        self.assertEqual(self.call("forget", id=keys[0])["kind"], "forgotten")
        self.assertEqual(self.call("confirm", id=keys[0])["kind"], "unavailable")
        self.assertEqual(self.call("confirm", id=self.preview())["kind"], "saved")
        self.assertEqual(len(self.call("deck")["cards"]), MAX_CARDS)


if __name__ == "__main__":
    unittest.main()
