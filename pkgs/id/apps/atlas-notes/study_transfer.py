"""Local Atlas Notes to Study Cards handoff. Only confirmed references survive restart."""

from contextlib import closing
import hashlib
import json
import os
import re
import secrets
import sqlite3
import time
import unicodedata

import citation


TTL = 300
MAX_PENDING = 16
MAX_CARDS = 16  # Leaves room for progress and record fields under the Roc host limit.


def digest(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def reference(record, question, key):
    """Strict Study Cards v2 format. Never serialize the plaintext citation here."""
    selector = record["selector"]
    return {
        "id": key, "front": question, "answer_mode": "reference-only",
        "source_relation": {
            "format": "id.study-source-relation.v1",
            "citation_format": citation.FORMAT,
            "source": record["source"],
            "provenance_id": record["provenance_id"],
            "sha256": record["sha256"],
            "selector": {
                "type": citation.SELECTOR,
                **{name + "_sha256": digest(selector[name])
                   for name in ("exact", "prefix", "suffix") if name in selector},
            },
        },
    }


def reopen(documents, saved):
    """Recover selector bytes from the currently permitted revision only."""
    card = saved["card"]
    relation = card["source_relation"]
    start, end, before, after = saved["positions"]
    for doc in documents:
        if (doc["source"] != relation["source"] or not doc["current"]
                or doc["provenance_id"] != relation["provenance_id"]
                or digest(doc["text"]) != relation["sha256"]):
            continue
        text = unicodedata.normalize("NFC", doc["text"])
        if not (0 <= before <= start < end <= len(text) and 0 <= after <= len(text) - end):
            return None
        selector = {"type": citation.SELECTOR, "exact": text[start:end]}
        if before:
            selector["prefix"] = text[start - before:start]
        if after:
            selector["suffix"] = text[end:end + after]
        record = citation.create(doc, selector)
        if reference(record, card["front"], card["id"]) != card:
            return None
        match = citation.resolve(documents, record)
        if match["kind"] == "matched" and (match["start"], match["end"]) == (start, end):
            return selector
    return None


class Study:
    """One local notebook writer and its single-threaded HTTPServer serialize requests."""

    def __init__(self, path, clock=time.monotonic):
        self.path = path.with_name(path.name + ".study.sqlite3").absolute()
        self.pending = {}
        self.clock = clock

    def invalidate(self, source=None):
        for key, (_, _, saved) in list(self.pending.items()):
            if source is None or saved["card"]["source_relation"]["source"]["source_id"] == source:
                del self.pending[key]

    def _cards(self, reader):
        if not self.path.exists() or self.path.stat().st_size == 0:
            return {}
        with closing(sqlite3.connect(self.path.as_uri() + "?mode=ro", uri=True)) as db:
            return {key: json.loads(value) for key, value in db.execute(
                "SELECT id, value FROM cards WHERE reader=? ORDER BY rowid LIMIT ?",
                (reader, MAX_CARDS),
            )}

    def _commit(self, reader, key, saved):
        if not self.path.exists():
            os.close(os.open(self.path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600))
        with closing(sqlite3.connect(self.path)) as db, db:
            db.execute("CREATE TABLE IF NOT EXISTS cards ("
                       "reader TEXT NOT NULL, id TEXT PRIMARY KEY, value TEXT NOT NULL)")
            db.execute("INSERT INTO cards VALUES (?,?,?)",
                       (reader, key, json.dumps(saved, ensure_ascii=False)))

    def handle(self, payload, notebook):
        op, token = payload.get("op"), payload.get("session")
        fields = {"op", "session"}
        if op == "preview":
            fields.update(("citation", "question"))
        elif op in ("review", "confirm", "cancel", "reveal", "copy", "forget"):
            fields.add("id")
            if not isinstance(payload.get("id"), str) or not re.fullmatch("[0-9a-f]{32}", payload["id"]):
                raise ValueError("invalid card ID")
        elif op != "deck":
            raise ValueError("unknown study operation")
        if set(payload) != fields or not isinstance(token, str):
            raise ValueError("invalid request")

        now = self.clock()
        self.pending = {k: v for k, v in self.pending.items() if now < v[0]}
        scope = notebook.reader(token)
        reader = scope["reader_id"]
        documents = notebook.documents(scope)
        cards = self._cards(reader)
        unavailable = {"kind": "unavailable"}
        if op == "deck":
            return {"v": 2, "cards": [saved["card"] for saved in cards.values()]}

        if op == "preview":
            question = payload["question"]
            if (not isinstance(question, str) or not question.strip()
                    or len(question.encode("utf-8")) > 256 or not question.isprintable()):
                raise ValueError("expected a short question")
            match = citation.resolve(documents, payload["citation"])
            if match["kind"] != "matched":
                return unavailable
            record = match["citation"]
            selector = record["selector"]
            if selector["exact"] in unicodedata.normalize("NFC", question):
                return {"kind": "answer_in_question"}
            if len(cards) >= MAX_CARDS or sum(p[1] == reader for p in self.pending.values()) >= MAX_PENDING:
                return {"kind": "full"}
            key = secrets.token_hex(16)
            positions = [match["start"], match["end"],
                         len(selector.get("prefix", "")), len(selector.get("suffix", ""))]
            saved = {"card": reference(record, question.strip(), key), "positions": positions}
            if notebook.reader(token) != scope:
                return unavailable
            self.pending[key] = (now + TTL, reader, saved)
        else:
            key = payload["id"]

        if op == "forget":
            if key not in cards:
                return unavailable
            with closing(sqlite3.connect(self.path)) as db, db:
                db.execute("DELETE FROM cards WHERE reader=? AND id=?", (reader, key))
            return {"kind": "forgotten"}

        if op in ("reveal", "copy"):
            if key not in cards:
                return unavailable
            selector = reopen(documents, cards[key])
            if selector is None or notebook.reader(token) != scope:
                return unavailable
            if op == "copy":
                card = {**cards[key]["card"], "answer_mode": "retained-copy", "back": selector["exact"]}
                return {"v": 2, "cards": [card]}
            return {"kind": "revealed", "text": selector["exact"]}

        # A lost response can be retried by the same reader after process restart.
        # Return only the stable ID, never another answer or an updated revision.
        if op == "confirm" and key in cards:
            return {"kind": "saved", "id": key}
        pending = self.pending.get(key)
        if pending is None or pending[1] != reader:
            return unavailable
        expires, _, saved = pending
        if op == "cancel":
            del self.pending[key]
            return {"kind": "cancelled"}
        selector = reopen(documents, saved)
        if selector is None or notebook.reader(token) != scope or self.clock() >= expires:
            del self.pending[key]
            return unavailable
        if op == "confirm":
            if len(cards) >= MAX_CARDS:
                return {"kind": "full"}
            self._commit(reader, key, saved)
            del self.pending[key]
            return {"kind": "saved", "id": key}
        return {"kind": "preview", "id": key, "question": saved["card"]["front"],
                "source": saved["card"]["source_relation"]["source"],
                "selector": selector, "expires_in": max(0, int(expires - self.clock()))}
