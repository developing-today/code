#!/usr/bin/env python3
"""Deck-variant composition guard for the shared card package (#26157).

Cards gained draw_order/draw_shuffle, is_standard_deck, cut,
draw_top, burn, sort_hand and cards_of_suit; the umbrella stays open
for the differently-dealing games (Canasta, Hanabi, Mexican Train,
Set, Spider Solitaire) and the 32-/48-/Pinochle-deck variants. This
core validates a deck-variant declaration before a game migrates
onto it: exact size, no duplicate physical cards unless the variant
declares duplicates (Pinochle), ranks/suits inside the declared sets,
and burn/sort invariants (burn removes from the top only; sorting is
a permutation). Pure stdlib; cards are (rank, suit) tuples.
"""

from __future__ import annotations

VARIANTS = {
    "standard52": {"size": 52, "duplicates": False},
    "short32": {"size": 32, "duplicates": False},
    "short48": {"size": 48, "duplicates": False},
    "pinochle48": {"size": 48, "duplicates": True},
}


def check_deck(variant, cards, ranks, suits):
    """Returns sorted findings; empty means the deck matches its variant."""
    findings = []
    spec = VARIANTS.get(variant)
    if spec is None:
        return [f"unknown-variant:{variant}"]
    if len(cards) != spec["size"]:
        findings.append(f"wrong-size:{variant}:{len(cards)}!={spec['size']}")
    if not spec["duplicates"] and len(set(cards)) != len(cards):
        findings.append(f"duplicate-cards:{variant}")
    if spec["duplicates"]:
        counts = {}
        for card in cards:
            counts[card] = counts.get(card, 0) + 1
        for card in sorted(counts):
            if counts[card] != 2:
                findings.append(f"pinochle-count:{card}:{counts[card]}!=2")
    for rank, suit in cards:
        if rank not in ranks:
            findings.append(f"rank-outside-variant:{rank}")
        if suit not in suits:
            findings.append(f"suit-outside-variant:{suit}")
    return sorted(set(findings))


def check_burn_sort(deck, burned, remaining, sorted_deck):
    """Burn takes from the top in order; sort is a permutation."""
    findings = []
    if list(deck[: len(burned)]) != list(burned):
        findings.append("burn-not-from-top")
    if list(deck[len(burned) :]) != list(remaining):
        findings.append("remaining-not-deck-tail")
    if sorted(sorted_deck) != sorted(deck):
        findings.append("sort-not-a-permutation")
    return sorted(findings)


def _self_check():
    ranks = ["7", "8", "9", "10", "J", "Q", "K", "A"]
    suits = ["S", "H", "D", "C"]
    deck = [(r, s) for s in suits for r in ranks]
    assert check_deck("short32", deck, ranks, suits) == []
    assert check_deck("short32", deck[:-1], ranks, suits) != []
    assert check_burn_sort(deck, deck[:3], deck[3:], sorted(deck)) == []
    print("card_deck_variant_guard self-check ok")


if __name__ == "__main__":
    _self_check()
