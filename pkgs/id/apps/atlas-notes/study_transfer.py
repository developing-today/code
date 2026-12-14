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
MAX_DAY = 365000
INTERVALS = (1, 1, 2, 4, 7, 14)  # study/core/App.roc, box 0 is a miss.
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


def review_for(key, saved):
    # Cards saved before grading was supported are due immediately.
    return saved.get("review", {"card_id": key, "box": 0, "due_day": 0, "interval": 0})


def progress(day, cards):
    return {"v": 1, "day": day,
            "reviews": [review_for(key, saved) for key, saved in cards.items()]}


class Study:
    """One local notebook writer and its single-threaded HTTPServer serialize requests."""

    def __init__(self, path, clock=time.monotonic):
        self.path = path.with_name(path.name + ".study.sqlite3").absolute()
        self.pending = {}
        self.reveals = {}  # At most one live attempt per card, no quotation text.
        self.clock = clock

    def invalidate(self, source=None):
        self.reveals.clear()
        for key, (_, _, saved) in list(self.pending.items()):
            if source is None or saved["card"]["source_relation"]["source"]["source_id"] == source:
                del self.pending[key]

    def _state(self, reader):
        if not self.path.exists() or self.path.stat().st_size == 0:
            return 0, {}
        with closing(sqlite3.connect(self.path.as_uri() + "?mode=ro", uri=True)) as db:
            # Read pre-grading notebooks without writing a migration.
            day = 0
            if db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='days'").fetchone():
                row = db.execute("SELECT day FROM days WHERE reader=?", (reader,)).fetchone()
                day = row[0] if row else 0
            return day, {key: json.loads(value) for key, value in db.execute(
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

    def _grade(self, payload, notebook, scope, documents, day, saved):
        key, token = payload["id"], payload["session"]
        attempt, mark = payload["attempt"], payload["mark"]
        receipt = {"attempt_sha256": digest(attempt), "mark": mark}
        if saved.get("receipt") == receipt:
            # A retry may retrieve its own result, never another answer.
            return {"kind": "graded", **saved["review"]}
        pending = self.reveals.get(key)
        unavailable = {"kind": "unavailable"}
        if not pending or pending[:3] != (attempt, token, day):
            return unavailable
        del self.reveals[key]
        review = review_for(key, saved)
        if (review["due_day"] > day or reopen(documents, saved) is None
                or notebook.reader(token) != scope or self.clock() >= pending[3]):
            return unavailable
        box = min(5, review["box"] + 1) if mark == "remember" else 0
        interval = INTERVALS[box]
        review = {"card_id": key, "box": box, "interval": interval,
                  "due_day": min(MAX_DAY, day + interval)}
        value = json.dumps({**saved, "review": review, "receipt": receipt}, ensure_ascii=False)
        with closing(sqlite3.connect(self.path)) as db, db:
            change = db.execute("UPDATE cards SET value=? WHERE reader=? AND id=?",
                                (value, scope["reader_id"], key))
            if change.rowcount != 1:
                return unavailable
        return {"kind": "graded", **review}

    def handle(self, payload, notebook):
        op, token = payload.get("op"), payload.get("session")
        fields = {"op", "session"}
        if op == "preview":
            fields.update(("citation", "question"))
        elif op == "day":
            fields.add("day")
            if type(payload.get("day")) is not int or not 0 <= payload["day"] <= MAX_DAY:
                raise ValueError("invalid study day")
        elif op in ("review", "confirm", "cancel", "reveal", "copy", "forget", "grade"):
            if op == "grade":
                fields.update(("attempt", "mark"))
                if (payload.get("mark") not in ("remember", "miss")
                        or not isinstance(payload.get("attempt"), str)
                        or not re.fullmatch("[0-9a-f]{32}", payload["attempt"])):
                    raise ValueError("invalid grade")
            fields.add("id")
            if not isinstance(payload.get("id"), str) or not re.fullmatch("[0-9a-f]{32}", payload["id"]):
                raise ValueError("invalid card ID")
        elif op not in ("deck", "progress", "cards"):
            raise ValueError("unknown study operation")
        if set(payload) != fields or not isinstance(token, str):
            raise ValueError("invalid request")

        now = self.clock()
        self.pending = {k: v for k, v in self.pending.items() if now < v[0]}
        scope = notebook.reader(token)
        reader = scope["reader_id"]
        documents = notebook.documents(scope)
        day, cards = self._state(reader)
        unavailable = {"kind": "unavailable"}
        if op == "day":
            if not cards or payload["day"] not in (day, day + 1):
                return unavailable
            if payload["day"] != day:
                day = payload["day"]
                with closing(sqlite3.connect(self.path)) as db, db:
                    db.execute("CREATE TABLE IF NOT EXISTS days (reader TEXT PRIMARY KEY, day INTEGER NOT NULL)")
                    db.execute("INSERT OR REPLACE INTO days VALUES (?, ?)", (reader, day))
                for key in cards:
                    self.reveals.pop(key, None)
        if op in ("cards", "day"):
            return {"kind": "cards", "day": day, "cards": [
                {"id": key, "front": saved["card"]["front"], "review": review_for(key, saved)}
                for key, saved in cards.items()
            ]}
        if op == "progress":
            return progress(day, cards)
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

        if op == "grade":
            if key not in cards:
                return unavailable
            return self._grade(payload, notebook, scope, documents, day, cards[key])

        if op == "forget":
            if key not in cards:
                return unavailable
            with closing(sqlite3.connect(self.path)) as db, db:
                db.execute("DELETE FROM cards WHERE reader=? AND id=?", (reader, key))
            self.reveals.pop(key, None)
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
            response = {"kind": "revealed", "text": selector["exact"]}
            if review_for(key, cards[key])["due_day"] <= day and day < MAX_DAY:
                attempt = secrets.token_hex(16)
                self.reveals[key] = (attempt, token, day, now + TTL)
                response.update(attempt=attempt, expires_in=TTL)
            return response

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
            saved["review"] = {**review_for(key, saved), "due_day": day}
            self._commit(reader, key, saved)
            del self.pending[key]
            return {"kind": "saved", "id": key}
        return {"kind": "preview", "id": key, "question": saved["card"]["front"],
                "source": saved["card"]["source_relation"]["source"],
                "selector": selector, "expires_in": max(0, int(expires - self.clock()))}
