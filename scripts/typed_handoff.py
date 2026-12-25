#!/usr/bin/env python3
"""Typed selection handoff core (developing-today/code#22595).

A versioned content type + action is resolved against installed handlers
without wiring the source and destination apps together. Before anything
crosses, the user sees the destination, the allowed fields, and the expiry.
Only a minimal value (or a revision reference) crosses; imported commands
are data, never executed. Decline, cancel, revoke, and retry are explicit;
the source always retains its draft and the destination commits at most
once. With no handler installed, a portable file is offered instead.
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field

MAX_VALUE_BYTES = 4096
MAX_TTL_SECONDS = 3600


@dataclass(frozen=True)
class Handler:
    handler_id: str
    app: str
    content_type: str  # e.g. "id/date-selection"
    type_version: int
    action: str  # e.g. "calendar.prefill"
    allowed_fields: tuple[str, ...]


@dataclass(frozen=True)
class Selection:
    content_type: str
    type_version: int
    action: str
    fields: dict[str, str]  # the full source-side selection
    source_draft: str  # retained by the source, never transferred


def resolve(selection: Selection, handlers: list[Handler]) -> list[Handler]:
    """Handlers matching type, exact version, and action. Zero, one, or many."""
    return [
        h
        for h in handlers
        if h.content_type == selection.content_type
        and h.type_version == selection.type_version
        and h.action == selection.action
    ]


@dataclass
class Handoff:
    selection: Selection
    handler: Handler | None  # None means portable-file fallback
    ttl_seconds: int
    state: str = "preview"  # preview|sent|declined|cancelled|revoked|committed|expired
    attempts: int = 0
    committed_value: dict[str, str] | None = None
    _seen_tokens: set[str] = field(default_factory=set)

    def __post_init__(self) -> None:
        if not 0 < self.ttl_seconds <= MAX_TTL_SECONDS:
            raise ValueError("ttl out of bounds")

    def preview(self) -> dict:
        """What the user is shown before transfer: destination, fields, expiry."""
        if self.handler is None:
            return {
                "destination": "portable-file",
                "allowed_fields": [],
                "expires_in_seconds": self.ttl_seconds,
            }
        return {
            "destination": self.handler.app,
            "allowed_fields": list(self.handler.allowed_fields),
            "expires_in_seconds": self.ttl_seconds,
        }

    def payload(self) -> dict[str, str]:
        """Minimal value: only the handler's allowed fields cross."""
        if self.handler is None:
            return {}
        return {
            k: self.selection.fields[k]
            for k in self.handler.allowed_fields
            if k in self.selection.fields
        }

    def send(self, now: int, issued_at: int) -> dict:
        if self.state not in ("preview", "declined"):
            raise ValueError(f"cannot send from {self.state}")
        if now - issued_at > self.ttl_seconds:
            self.state = "expired"
            raise ValueError("handoff expired before send")
        payload = self.payload()
        if len(json.dumps(payload).encode()) > MAX_VALUE_BYTES:
            raise ValueError("minimal value exceeds bound; use a revision reference")
        self.attempts += 1
        self.state = "sent"
        return payload

    def decline(self) -> None:
        if self.state != "sent":
            raise ValueError("only a sent handoff can be declined")
        self.state = "declined"  # source may retry; draft retained

    def cancel(self) -> None:
        if self.state in ("committed",):
            raise ValueError("a committed handoff cannot be cancelled")
        self.state = "cancelled"

    def revoke(self) -> None:
        if self.state == "committed":
            raise ValueError("a committed handoff cannot be revoked")
        self.state = "revoked"

    def commit(self, token: str) -> dict[str, str]:
        """Destination commits at most once, however often delivery repeats."""
        if self.state == "committed":
            return self.committed_value or {}
        if self.state != "sent":
            raise ValueError(f"cannot commit from {self.state}")
        if token in self._seen_tokens:
            raise ValueError("replayed delivery token")
        self._seen_tokens.add(token)
        value = self.payload()
        # Imported command-like fields are inert data: they are carried as
        # strings for display, and this core exposes no execution path.
        self.committed_value = value
        self.state = "committed"
        return value

    def portable_file(self) -> str:
        """Fallback when no handler is installed: a self-describing file."""
        if self.handler is not None:
            raise ValueError("a handler exists; portable file is the no-handler path")
        return json.dumps(
            {
                "content_type": self.selection.content_type,
                "type_version": self.selection.type_version,
                "action": self.selection.action,
                "fields": self.selection.fields,
            },
            sort_keys=True,
        )


def _self_check() -> None:
    sel = Selection(
        "id/date-selection",
        1,
        "calendar.prefill",
        {"date": "2026-12-25", "note_body": "private"},
        source_draft="draft-1",
    )
    cal = Handler(
        "h1", "calendar", "id/date-selection", 1, "calendar.prefill", ("date",)
    )
    assert resolve(sel, []) == []
    assert resolve(sel, [cal]) == [cal]
    h = Handoff(sel, cal, ttl_seconds=300)
    assert h.preview()["destination"] == "calendar"
    assert h.send(now=10, issued_at=0) == {"date": "2026-12-25"}
    assert h.commit("tok-1") == {"date": "2026-12-25"}
    assert h.commit("tok-2") == {"date": "2026-12-25"}  # at most once
    assert sel.source_draft == "draft-1"
    print("typed_handoff self-check ok")


if __name__ == "__main__":
    _self_check()
