#!/usr/bin/env python3
"""Atlas quotation -> Study Card handoff policy (#24341).

Pure core for the remaining slice: bounded expiring preview with a
unique contextual match, cancel/expire creating no card, explicit
grant, reference-only cards that never persist plaintext (retained
excerpt needs a separate explicit choice), commit-once under a
durable handoff id, provenance bound to the exact source revision,
and access rechecked at reveal so revocation/reader-switch reports
unavailable while preserving question and grade.
"""

from __future__ import annotations

import hashlib

MAX_EXCERPT = 500


class QuoteError(ValueError):
    pass


def _ref(reader, publication, revision, start, end):
    raw = f"{reader}\0{publication}\0{revision}\0{start}\0{end}"
    return "qref:" + hashlib.sha256(raw.encode()).hexdigest()[:32]


class QuoteHandoff:
    def __init__(
        self,
        *,
        reader,
        publication,
        revision,
        text,
        context,
        matches,
        now,
        ttl,
        retain_excerpt=False,
        retain_confirmed=False,
    ):
        if not text or len(text) > MAX_EXCERPT:
            raise QuoteError("excerpt must be short and non-empty")
        if matches != 1:
            raise QuoteError("passage needs a unique contextual match")
        if retain_excerpt and not retain_confirmed:
            raise QuoteError(
                "retaining text needs a separate explicit "
                "choice, explained before committing"
            )
        self.reader, self.publication = reader, publication
        self.revision, self.context = revision, context
        self.expires = now + ttl
        self.state = "preview"
        self._text = text
        self.retain = retain_excerpt
        self.card = None

    def preview(self, now):
        if self.state != "preview" or now > self.expires:
            raise QuoteError("preview expired or closed")
        return {
            "excerpt": self._text,
            "context": self.context,
            "destination": "study-card",
            "expires": self.expires,
            "retains_text": self.retain,
        }

    def cancel(self):
        self.state = "cancelled"
        self._text = None
        return None  # no card, no history

    def grant_and_commit(self, handoff_id, question, now, store):
        """Commit once; retry with same handoff id returns same card."""
        if handoff_id in store:
            return store[handoff_id]
        if self.state != "preview":
            raise QuoteError("handoff not in preview")
        if now > self.expires:
            self.state = "expired"
            self._text = None
            raise QuoteError("preview expired; no card created")
        card = {
            "handoff_id": handoff_id,
            "question": question,
            "grade": None,
            "reader": self.reader,
            "provenance": {"publication": self.publication, "revision": self.revision},
            "mode": "retained" if self.retain else "reference-only",
            "ref": _ref(
                self.reader, self.publication, self.revision, 0, len(self._text)
            ),
        }
        if self.retain:
            card["excerpt"] = self._text
        # reference-only: plaintext is never persisted on the card
        store[handoff_id] = card
        self.card, self.state, self._text = card, "committed", None
        return card


def reveal(card, *, reader, current_revision, revoked=False):
    """Recheck access at reveal; never silently attach newer revision."""
    if card["mode"] == "retained":
        return {
            "available": True,
            "excerpt": card["excerpt"],
            "disclosure": "local retained copy",
        }
    if revoked or reader != card["reader"]:
        return {
            "available": False,
            "reason": "access recheck failed",
            "question": card["question"],
            "grade": card["grade"],
        }
    if current_revision != card["provenance"]["revision"]:
        return {
            "available": False,
            "reason": "source revision changed",
            "question": card["question"],
            "grade": card["grade"],
        }
    return {"available": True, "ref": card["ref"]}


def export_card(card):
    """Reference-only exports carry no answer/excerpt text."""
    out = {
        k: card[k] for k in ("handoff_id", "question", "grade", "mode", "provenance")
    }
    if card["mode"] == "reference-only":
        out["ref"] = card["ref"]
    else:
        out["excerpt"] = card["excerpt"]
    return out


def _self_check():
    h = QuoteHandoff(
        reader="r",
        publication="p",
        revision="v1",
        text="abc",
        context="ctx",
        matches=1,
        now=0,
        ttl=10,
    )
    card = h.grant_and_commit("h1", "q?", 1, {})
    assert "excerpt" not in export_card(card)
    print("atlas_quote_card self-check ok")


if __name__ == "__main__":
    _self_check()
