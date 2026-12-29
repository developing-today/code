#!/usr/bin/env python3
"""OpenCode build-rev alignment checker (code#1362 slice).

#1362 tracks drift between the opencode build revs on three
surfaces: the laptop service, the laptop CLI, and the sandbox CLI.
The live alignment itself is venue-gated, but the decision core is
pure: given each surface's reported rev, say whether the fleet is
aligned, which surfaces are stale relative to the majority rev, and
-- critically -- treat an unknown/unread rev as unverified, never as
aligned.  A single readable surface proves nothing about the rest.
"""

from __future__ import annotations

from collections import Counter

SURFACES = ("laptop-service", "laptop-cli", "sandbox-cli")


def classify(revs: dict[str, str | None]) -> dict:
    """Return the alignment verdict for surface -> rev (None = unread)."""
    unknown = sorted(name for name, rev in revs.items() if not rev)
    known = {name: rev for name, rev in revs.items() if rev}
    if unknown or len(known) < 2:
        return {
            "verdict": "unverified",
            "unknown": unknown,
            "stale": [],
            "majority_rev": None,
        }
    counts = Counter(known.values())
    majority_rev, majority_n = counts.most_common(1)[0]
    if len(counts) == 1:
        return {
            "verdict": "aligned",
            "unknown": [],
            "stale": [],
            "majority_rev": majority_rev,
        }
    # A tie has no majority: report drift without naming a winner.
    tied = sum(1 for n in counts.values() if n == majority_n) > 1
    stale = (
        []
        if tied
        else sorted(name for name, rev in known.items() if rev != majority_rev)
    )
    return {
        "verdict": "drift",
        "unknown": [],
        "stale": stale,
        "majority_rev": None if tied else majority_rev,
    }
