"""Stable scrolling stack (Drew 2027-01-02, #37553).

Results never reload/jump under the user. The client keeps a larger
background list (with provenance: which venue/signal pulled each item in);
the visible window is anchored at the bottom of the viewport. When a
streaming batch (e.g. Atlas at result ~40-50) reranks items upward:

- items the user has already seen keep their slot (frozen) while scrolling;
- a seen item promoted far up is *duplicated* at its new position
  (``duplicate_of`` set) so it is findable in either place;
- unseen items move freely, animated up the stack (FLIP plan returned);
- the anchor (highest-seen / majority-visible item) does not move: the
  user only ever scrolls down, previously-seen items drop below the
  visible window naturally.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Iterable, Mapping


@dataclass
class StackItem:
    id: str
    score: float = 0.0
    provenance: list[str] = field(default_factory=list)  # venues/signals
    seen: bool = False
    duplicate_of: str | None = None

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "score": self.score,
            "provenance": self.provenance,
            "seen": self.seen,
            "duplicate_of": self.duplicate_of,
        }


class StableStack:
    """Background result list + scroll-stable merge of streaming batches."""

    def __init__(self, *, promote_gap: int = 5) -> None:
        self.items: list[StackItem] = []  # background list, rank order
        self.promote_gap = promote_gap  # slots jumped to earn a duplicate
        self.anchor_id: str | None = None  # highest-seen visible item
        self.highest_seen = -1  # index into items

    # -- viewing ---------------------------------------------------------
    def mark_seen(self, start: int, end: int) -> None:
        """Visible window [start, end): mark seen, anchor on its majority."""
        for i in range(max(0, start), min(end, len(self.items))):
            self.items[i].seen = True
            self.highest_seen = max(self.highest_seen, i)
        if self.items and start < len(self.items):
            mid = min((start + end) // 2, len(self.items) - 1)
            self.anchor_id = self.items[mid].id  # majority of visible portion

    # -- merging ---------------------------------------------------------
    def merge(self, batch: Iterable[Mapping[str, Any]]) -> dict[str, Any]:
        """Merge a reranked batch; return animation plan, never a reload.

        ``batch`` is the new full ranking (id/score/provenance). Seen items
        keep slots; promoted seen items duplicate upward; unseen items
        animate to their new slots. Anchor offset adjustment compensates slot delta so
        inserts above the anchor never push what the user is reading.
        """
        new = [
            StackItem(
                str(b["id"]), float(b.get("score", 0.0)), list(b.get("provenance", []))
            )
            for b in batch
        ]
        old_pos = {it.id: i for i, it in enumerate(self.items) if not it.duplicate_of}
        seen_ids = {it.id for it in self.items if it.seen}
        merged: list[StackItem] = []
        moves: list[dict[str, Any]] = []
        for rank, item in enumerate(new):
            if (
                item.id in seen_ids
                and old_pos.get(item.id, rank) - rank >= self.promote_gap
            ):
                merged.append(
                    StackItem(
                        item.id, item.score, item.provenance, duplicate_of=item.id
                    )
                )
                moves.append(
                    {
                        "id": item.id,
                        "from": old_pos[item.id],
                        "to": rank,
                        "kind": "duplicate-promote",
                    }
                )
                continue
            if item.id in seen_ids:
                item.seen = True
            merged.append(item)
            if item.id in old_pos and old_pos[item.id] != rank:
                moves.append(
                    {
                        "id": item.id,
                        "from": old_pos[item.id],
                        "to": rank,
                        "kind": "animate-up"
                        if rank < old_pos[item.id]
                        else "animate-down",
                    }
                )
        # Seen originals of duplicated promotions + seen absent from ranking:
        # reinsert at old slot (relative order frozen, never vanish mid-scroll).
        present = {it.id for it in merged if not it.duplicate_of}
        for it in self.items:
            if it.seen and not it.duplicate_of and it.id not in present:
                merged.append(it)  # drops below visible; scroll-down reaches it
        # Anchor compensation: scroll offset shifts by anchor's slot delta so
        # the majority-visible item stays put on screen; user scrolls down only.
        adjust = 0
        if self.anchor_id:
            new_anchor = next(
                (
                    i
                    for i, it in enumerate(merged)
                    if it.id == self.anchor_id and not it.duplicate_of
                ),
                None,
            )
            if new_anchor is not None and self.anchor_id in old_pos:
                adjust = new_anchor - old_pos[self.anchor_id]
        # Seen items absent from the new ranking stay (never vanish mid-scroll).
        self.items = merged
        return {
            "reload": False,
            "anchor_id": self.anchor_id,
            "anchor_offset_adjust": adjust,
            "moves": moves,
            "items": [it.to_dict() for it in self.items],
        }
