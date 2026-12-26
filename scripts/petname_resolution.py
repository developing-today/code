#!/usr/bin/env python3
"""Petname resolution pure core (#21508, IDEA-0561/0562).

UTS #39-style confusable skeletons for petnames, ordered
multi-upstream priority chains with optional k-of-n quorum, and
local pinning of (query_name, upstream_id, world_id, publisher_key)
so an upstream target flip halts auto-entry with a capability-delta
diff instead of silently entering the flipped target. The host
wires this to id-core petname.rs and leased id.ns.binding/v1
records; the skeleton table here is a bounded subset.
"""

from __future__ import annotations

import unicodedata
from dataclasses import dataclass

# Bounded confusable subset (UTS #39 skeleton): lookalikes fold to a
# canonical representative so "chess" and a Cyrillic-lookalike twin
# share one skeleton and cannot both be registered as distinct.
_CONFUSABLES = {
    "а": "a",
    "е": "e",
    "о": "o",
    "р": "p",
    "с": "c",
    "у": "y",
    "х": "x",
    "А": "a",
    "В": "b",
    "Е": "e",
    "К": "k",
    "М": "m",
    "Н": "h",
    "О": "o",
    "Р": "p",
    "С": "c",
    "Т": "t",
    "Х": "x",
    "ο": "o",
    "α": "a",
    "ν": "v",
    "ρ": "p",
    "τ": "t",
    "0": "o",
    "1": "l",
    "rn": "m",
}
# Default-ignorable code points are stripped from skeletons.
_IGNORABLE = {"\u00ad", "\u200b", "\u200c", "\u200d", "\ufeff"}


def skeleton(name: str) -> str:
    """Confusable skeleton: NFKC, casefold, strip ignorables, fold
    known lookalikes (including the multi-char rn->m)."""
    folded = unicodedata.normalize("NFKC", name).casefold()
    out, i = [], 0
    while i < len(folded):
        pair = folded[i : i + 2]
        if pair in _CONFUSABLES:
            out.append(_CONFUSABLES[pair])
            i += 2
            continue
        ch = folded[i]
        if ch not in _IGNORABLE:
            out.append(_CONFUSABLES.get(ch, ch))
        i += 1
    return "".join(out)


def skeletons_collide(a: str, b: str) -> bool:
    return skeleton(a) == skeleton(b)


@dataclass(frozen=True)
class Candidate:
    upstream_id: str
    world_id: str
    publisher_key: bytes
    capabilities: frozenset[str]


@dataclass(frozen=True)
class Pin:
    query_name: str
    upstream_id: str
    world_id: str
    publisher_key: bytes
    capabilities: frozenset[str]


@dataclass(frozen=True)
class Resolution:
    status: str  # "enter" | "halted-target-flip" | "not-found" | "quorum-unmet"
    candidate: Candidate | None = None
    cap_added: frozenset[str] = frozenset()
    cap_removed: frozenset[str] = frozenset()


def resolve(
    query_name: str,
    upstreams: list[list[Candidate]],
    pin: Pin | None = None,
    quorum: int | None = None,
) -> Resolution:
    """Ordered priority chain: the first upstream with any candidate
    wins (later upstreams are not consulted), unless a k-of-n quorum
    is set, in which case at least k upstreams must agree on the
    same (world_id, publisher_key). A pinned name whose winning
    candidate differs in world or publisher halts with the
    capability delta instead of entering."""
    nonempty = [u for u in upstreams if u]
    if not nonempty:
        return Resolution("not-found")
    if quorum is not None:
        if quorum < 1:
            raise ValueError("quorum must be at least 1")
        votes: dict[tuple[str, bytes], list[Candidate]] = {}
        for upstream in nonempty:
            for cand in upstream:
                votes.setdefault((cand.world_id, cand.publisher_key), []).append(cand)
        winners = [c for c in votes.values() if len(c) >= quorum]
        if not winners:
            return Resolution("quorum-unmet")
        # Highest-priority upstream's candidate among quorum winners.
        winner_keys = {(c[0].world_id, c[0].publisher_key) for c in winners}
        chosen = next(
            c
            for u in nonempty
            for c in u
            if (c.world_id, c.publisher_key) in winner_keys
        )
    else:
        chosen = nonempty[0][0]
    if pin is not None and skeleton(pin.query_name) == skeleton(query_name):
        if (chosen.world_id, chosen.publisher_key) != (pin.world_id, pin.publisher_key):
            return Resolution(
                "halted-target-flip",
                chosen,
                cap_added=chosen.capabilities - pin.capabilities,
                cap_removed=pin.capabilities - chosen.capabilities,
            )
    return Resolution("enter", chosen)


def _self_check() -> None:
    assert skeletons_collide("chess", "сhess")  # Cyrillic с
    cand = Candidate("up1", "world-a", b"key", frozenset({"play"}))
    assert resolve("chess", [[cand]]).status == "enter"
    print("petname_resolution self-check ok")


if __name__ == "__main__":
    _self_check()
