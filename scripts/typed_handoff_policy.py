#!/usr/bin/env python3
"""Typed-selection handoff policy core (#22595).

Pure, host-independent rules for opening a typed selection (e.g. a date
picked in a note) in a second app without wiring the apps together:
resolve a versioned content type + action against installed handlers,
preview destination/allowed fields/expiry before transfer, transfer only
the minimal allowed fields, commit at most once, and support decline,
cancel, revoke and retry. Imported commands are never executed; a
missing handler degrades to a portable file offer.
"""

from __future__ import annotations

import hashlib
import json

MAX_TTL_SECONDS = 3600
FORBIDDEN_FIELDS = {"command", "exec", "shell", "script", "body", "note_body"}


class HandoffError(ValueError):
    pass


def _check_selection(sel):
    if not isinstance(sel, dict):
        raise HandoffError("selection must be an object")
    ctype = sel.get("content_type", "")
    if "/" not in ctype or not ctype.rsplit("/", 1)[-1].isdigit():
        raise HandoffError("content_type must be versioned, e.g. 'date/1'")
    if not sel.get("action"):
        raise HandoffError("action required")
    fields = sel.get("fields")
    if not isinstance(fields, dict) or not fields:
        raise HandoffError("fields must be a non-empty object")
    bad = FORBIDDEN_FIELDS & set(fields)
    if bad:
        raise HandoffError(f"fields may not cross a handoff: {sorted(bad)}")


def resolve_handlers(sel, handlers):
    """Return handlers matching content type+action, in install order."""
    _check_selection(sel)
    out = []
    for h in handlers or []:
        if h.get("content_type") == sel["content_type"] and sel["action"] in h.get(
            "actions", []
        ):
            out.append(h)
    return out


def preview(sel, handler, now, ttl=300):
    """What the user sees before anything crosses: destination, the exact
    allowed fields, and expiry. Only handler-allowed fields are listed."""
    _check_selection(sel)
    if not (0 < ttl <= MAX_TTL_SECONDS):
        raise HandoffError("ttl out of bounds")
    allowed = [f for f in sel["fields"] if f in handler.get("allowed_fields", [])]
    if not allowed:
        raise HandoffError("handler accepts none of the selection fields")
    return {
        "destination": handler["id"],
        "surface": handler.get("surface", "web"),
        "allowed_fields": sorted(allowed),
        "withheld_fields": sorted(set(sel["fields"]) - set(allowed)),
        "expires_at": now + ttl,
    }


class Handoff:
    """One handoff attempt. Source draft is retained throughout; the
    destination commits at most once however often commit is retried."""

    def __init__(self, sel, handler, now, ttl=300):
        self.preview = preview(sel, handler, now, ttl)
        self._payload = {f: sel["fields"][f] for f in self.preview["allowed_fields"]}
        self.source_draft = dict(sel["fields"])
        self.state = "previewed"
        self._committed_digest = None

    def _require(self, *states):
        if self.state not in states:
            raise HandoffError(f"cannot act from state {self.state!r}")

    def confirm(self, now):
        self._require("previewed")
        if now > self.preview["expires_at"]:
            self.state = "expired"
            raise HandoffError("handoff expired before confirm")
        self.state = "confirmed"
        return dict(self._payload)

    def decline(self):
        self._require("previewed", "confirmed")
        self.state = "declined"

    def cancel(self):
        self._require("previewed", "confirmed")
        self.state = "cancelled"

    def revoke(self):
        self._require("confirmed", "committed")
        self.state = "revoked"
        self._payload = {}

    def commit(self, now):
        """Idempotent: first commit returns the payload digest, retries
        return the same digest without re-committing."""
        if self.state == "committed":
            return self._committed_digest
        self._require("confirmed")
        if now > self.preview["expires_at"]:
            self.state = "expired"
            raise HandoffError("handoff expired before commit")
        blob = json.dumps(self._payload, sort_keys=True).encode()
        self._committed_digest = hashlib.sha256(blob).hexdigest()
        self.state = "committed"
        return self._committed_digest


def plan(sel, handlers, now, chosen=None):
    """Zero handlers -> portable file; one -> direct; two+ -> explicit
    choice required (never silently pick)."""
    found = resolve_handlers(sel, handlers)
    if not found:
        return {
            "kind": "portable_file",
            "filename": sel["content_type"].replace("/", "-") + ".json",
            "fields": sorted(sel["fields"]),
        }
    if len(found) > 1 and chosen is None:
        return {"kind": "choose", "handlers": [h["id"] for h in found]}
    handler = (
        next((h for h in found if h["id"] == chosen), found[0]) if chosen else found[0]
    )
    if chosen and handler["id"] != chosen:
        raise HandoffError("chosen handler does not match selection")
    return {"kind": "handoff", "preview": preview(sel, handler, now)}


def _self_check():
    sel = {
        "content_type": "date/1",
        "action": "open-draft",
        "fields": {"date": "2026-12-25", "title": "Dinner", "private_note": "secret"},
    }
    cal = {
        "id": "calendar",
        "surface": "web",
        "content_type": "date/1",
        "actions": ["open-draft"],
        "allowed_fields": ["date", "title"],
    }
    assert plan(sel, [], 0)["kind"] == "portable_file"
    h = Handoff(sel, cal, 100)
    assert h.preview["withheld_fields"] == ["private_note"]
    h.confirm(110)
    assert h.commit(120) == h.commit(130)
    print("typed_handoff_policy self-check ok")


if __name__ == "__main__":
    _self_check()
