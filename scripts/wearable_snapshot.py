#!/usr/bin/env python3
"""Wearable presenter snapshot core (developing-today/code#22596).

The minimum read-only snapshot a watch tile/complication may hold for one
explicitly pinned checklist item. The ambient/locked face shows only a
generic label; private content never enters the snapshot. A stale tile
can never mutate anything, and a retained tile from a revoked reader can
at most open an authorization check. Updates are budgeted by count and
payload size, with a phone-only fallback always preserved.
"""

from __future__ import annotations

import json
from dataclasses import dataclass

GENERIC_LABEL = "Checklist"
MAX_PAYLOAD_BYTES = 512
MAX_UPDATES_PER_HOUR = 12
MAX_STALE_SECONDS = 900


@dataclass(frozen=True)
class PinnedItem:
    item_id: str  # canonical ID URI, shared with phone and text host
    title: str  # private: phone-side only, never in the snapshot
    done: bool


@dataclass
class Snapshot:
    item_id: str
    done: bool
    issued_at: int
    reader_revoked: bool = False
    removed: bool = False

    def payload(self) -> bytes:
        return json.dumps(
            {"item": self.item_id, "done": self.done, "at": self.issued_at},
            sort_keys=True,
        ).encode()

    def face(self, *, locked: bool, now: int, compact: bool = True) -> dict:
        """What the tile face may show. Locked/ambient: generic label only."""
        stale = now - self.issued_at > MAX_STALE_SECONDS
        if locked or self.removed or self.reader_revoked:
            return {"label": GENERIC_LABEL, "state": None, "stale": stale}
        label = GENERIC_LABEL if compact else f"{GENERIC_LABEL} item"
        return {
            "label": label,
            "state": "done" if self.done else "open",
            "stale": stale,
        }

    def tap(self, *, now: int) -> str:
        """A tap opens; it never mutates. Revoked/removed: auth check only."""
        if self.removed or self.reader_revoked:
            return "authorization-check"
        if now - self.issued_at > MAX_STALE_SECONDS:
            return "open-on-phone"  # stale tile: phone revalidates first
        return "open-item"

    def mutate(self, *_args: object) -> None:
        raise PermissionError("wearable snapshot is read-only; mutate on the phone")


def make_snapshot(item: PinnedItem, *, now: int) -> Snapshot:
    snap = Snapshot(item_id=item.item_id, done=item.done, issued_at=now)
    if len(snap.payload()) > MAX_PAYLOAD_BYTES:
        raise ValueError("snapshot payload exceeds wearable budget")
    return snap


@dataclass
class UpdateBudget:
    """Fixed-scenario accounting: updates per hour and bytes per update."""

    updates: int = 0
    bytes_sent: int = 0
    window_started_at: int = 0

    def offer(self, snap: Snapshot, *, now: int) -> bool:
        if now - self.window_started_at >= 3600:
            self.updates = 0
            self.bytes_sent = 0
            self.window_started_at = now
        if self.updates >= MAX_UPDATES_PER_HOUR:
            return False  # phone-only fallback carries the change
        self.updates += 1
        self.bytes_sent += len(snap.payload())
        return True


def _self_check() -> None:
    item = PinnedItem("id://checklist/42", "private title", done=False)
    snap = make_snapshot(item, now=1000)
    assert b"private" not in snap.payload()
    assert snap.face(locked=True, now=1000)["label"] == GENERIC_LABEL
    assert snap.face(locked=True, now=1000)["state"] is None
    assert snap.tap(now=1000) == "open-item"
    assert snap.tap(now=1000 + MAX_STALE_SECONDS + 1) == "open-on-phone"
    revoked = Snapshot(item.item_id, False, 1000, reader_revoked=True)
    assert revoked.tap(now=1000) == "authorization-check"
    budget = UpdateBudget(window_started_at=0)
    assert all(budget.offer(snap, now=10) for _ in range(MAX_UPDATES_PER_HOUR))
    assert budget.offer(snap, now=10) is False
    print("wearable_snapshot self-check ok")


if __name__ == "__main__":
    _self_check()
