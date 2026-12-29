#!/usr/bin/env python3
"""Multi-deck shoe composition guard for the shared card package (#26157).

Deck-variant composition (earlier slice) checks one deck; a shoe is
several decks dealt as one. An assembled shoe must contain each
standard card exactly ``decks`` times, exactly the declared number of
jokers, and a cut card that keeps penetration within the declared
bound -- a duplicated/missing card or an over-deep cut silently
changes the odds. Pure stdlib; caller supplies the assembled shoe.
Cards are strings like "AS", "10H", "JOKER".
"""

from __future__ import annotations

from collections import Counter

_RANKS = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"]
_SUITS = ["S", "H", "D", "C"]
_STANDARD = {f"{r}{s}" for r in _RANKS for s in _SUITS}


def check_shoe(
    cards,
    decks,
    jokers_per_deck=0,
    burn_cards=0,
    cut_from_back=None,
    max_penetration=0.85,
):
    """Return sorted findings for an assembled shoe."""
    findings = []
    if not isinstance(decks, int) or decks < 1:
        return [f"invalid-decks:{decks}"]
    if not isinstance(jokers_per_deck, int) or jokers_per_deck < 0:
        findings.append(f"invalid-jokers-per-deck:{jokers_per_deck}")
        jokers_per_deck = 0
    counts = Counter(str(c).strip().upper() for c in cards)
    for card, n in sorted(counts.items()):
        if card == "JOKER":
            continue
        if card not in _STANDARD:
            findings.append(f"unknown-card:{card}")
        elif n > decks:
            findings.append(f"multiplicity-exceeded:{card}:{n}>{decks}")
        elif n < decks:
            findings.append(f"missing-copies:{card}:{n}<{decks}")
    for card in sorted(_STANDARD - set(counts)):
        findings.append(f"missing-copies:{card}:0<{decks}")
    expected_jokers = decks * jokers_per_deck
    if counts.get("JOKER", 0) != expected_jokers:
        findings.append(f"joker-count:{counts.get('JOKER', 0)}!={expected_jokers}")
    total = decks * 52 + expected_jokers
    if len(cards) != total:
        findings.append(f"shoe-size:{len(cards)}!={total}")
    if not isinstance(burn_cards, int) or burn_cards < 0 or burn_cards >= total:
        findings.append(f"invalid-burn:{burn_cards}")
    if cut_from_back is not None:
        if (
            not isinstance(cut_from_back, int)
            or cut_from_back < 0
            or cut_from_back >= total
        ):
            findings.append(f"invalid-cut:{cut_from_back}")
        else:
            penetration = (total - cut_from_back) / total
            if penetration > max_penetration:
                findings.append(
                    f"penetration-exceeded:{penetration:.3f}>{max_penetration}"
                )
    return sorted(findings)


def _self_check():
    shoe = sorted(_STANDARD) * 2
    assert check_shoe(shoe, 2, cut_from_back=52) == []
    assert any(
        f.startswith("multiplicity-exceeded:AS") for f in check_shoe(shoe + ["AS"], 2)
    )
    assert any(
        f.startswith("penetration-exceeded")
        for f in check_shoe(shoe, 2, cut_from_back=1)
    )
    print("card_shoe_composition_guard self-check ok")


if __name__ == "__main__":
    _self_check()
