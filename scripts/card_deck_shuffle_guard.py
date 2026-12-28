#!/usr/bin/env python3
"""Seeded-shuffle audit guard for the shared card deck (#26157).

Draw conservation and shoe composition were pinned by earlier lanes;
this core judges the shuffle itself: a shuffle in a deterministic
context must record its seed, the result must be a permutation of the
deck, a replay from the same seed must reproduce it exactly, an
identity "shuffle" of more than one card is named, and a cut must
land strictly inside the deck. Pure stdlib; caller supplies the deck
and shuffled order as lists of card ids.
"""

from __future__ import annotations
from collections import Counter


def check_shuffle(deck, shuffled, seed=None, deterministic=True, cut=None, replay=None):
    findings = []
    deck_counts = Counter(deck)
    seen = Counter(shuffled)
    for card in sorted(seen):
        if card not in deck_counts:
            findings.append(f"unknown-card:{card}")
        elif seen[card] > deck_counts[card]:
            findings.append(f"duplicate-card:{card}:{seen[card]}>{deck_counts[card]}")
    for card in sorted(deck_counts):
        if seen[card] < deck_counts[card]:
            findings.append(f"missing-card:{card}")
    if deterministic and seed is None:
        findings.append("unseeded-shuffle:deterministic-context")
    if seed is not None and (
        isinstance(seed, bool) or not isinstance(seed, int) or seed < 0
    ):
        findings.append(f"invalid-seed:{seed!r}")
    if len(deck) > 1 and list(shuffled) == list(deck):
        findings.append("identity-shuffle:not-shuffled")
    if replay is not None and list(replay) != list(shuffled):
        findings.append("shuffle-replay-mismatch:same-seed-diverged")
    if cut is not None:
        if (
            isinstance(cut, bool)
            or not isinstance(cut, int)
            or cut < 0
            or cut > len(deck)
        ):
            findings.append(f"cut-out-of-bounds:{cut!r}")
        elif cut == 0 or cut == len(deck):
            findings.append(f"cut-no-op:{cut}")
    return sorted(set(findings))


def _self_check():
    deck = ["AS", "KS", "QS", "JS"]
    ok = ["QS", "AS", "JS", "KS"]
    assert check_shuffle(deck, ok, seed=7, replay=list(ok), cut=2) == []
    assert "unseeded-shuffle:deterministic-context" in check_shuffle(deck, ok)
    print("card_deck_shuffle_guard self-check ok")


if __name__ == "__main__":
    _self_check()
