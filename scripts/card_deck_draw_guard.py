#!/usr/bin/env python3
"""Draw/discard conservation guard for the shared card deck (#26157).

Shoe composition was pinned by lane LX; this core judges a live game
state instead: every card of the deck sits in exactly one zone (draw,
discard, hands, burn), totals conserve, a draw larger than the draw
pile needs a reshuffle, and a reshuffle may take the discard pile
only -- never a hand or the burn pile. Pure stdlib; caller supplies
the deck as a list of card ids and zones as {name: [card ids]}.
"""

from __future__ import annotations
from collections import Counter


def check_draw_state(deck, zones, draw_request=0, reshuffle_source=None):
    findings = []
    deck_counts = Counter(deck)
    seen = Counter()
    for zone in sorted(zones):
        for card in zones[zone]:
            seen[card] += 1
            if card not in deck_counts:
                findings.append(f"unknown-card:{zone}:{card}")
    for card in sorted(seen):
        if card in deck_counts and seen[card] > deck_counts[card]:
            findings.append(f"duplicate-card:{card}:{seen[card]}>{deck_counts[card]}")
    total = sum(len(cards) for cards in zones.values())
    if total != len(deck):
        findings.append(f"conservation-mismatch:{total}!={len(deck)}")
    for card in sorted(deck_counts):
        if seen[card] < deck_counts[card]:
            findings.append(f"missing-card:{card}")
    if draw_request < 0:
        findings.append(f"negative-draw-request:{draw_request}")
    draw_pile = len(zones.get("draw", []))
    if draw_request > draw_pile:
        discard = len(zones.get("discard", []))
        if discard == 0:
            findings.append("draw-from-empty:no-discard-to-reshuffle")
        elif reshuffle_source is None:
            findings.append("reshuffle-required:draw-exceeds-pile")
        elif reshuffle_source != "discard":
            findings.append(f"reshuffle-source-not-discard:{reshuffle_source}")
        elif draw_request > draw_pile + discard:
            findings.append("draw-from-empty:exceeds-draw-plus-discard")
    return sorted(set(findings))


def _self_check():
    deck = ["AS", "KS", "QS"]
    ok = {"draw": ["AS"], "discard": ["KS"], "hand:p1": ["QS"]}
    assert check_draw_state(deck, ok) == []
    assert "duplicate-card:AS:2>1" in check_draw_state(
        deck, {"draw": ["AS", "AS"], "discard": ["KS"]}
    )
    print("card_deck_draw_guard self-check ok")


if __name__ == "__main__":
    _self_check()
