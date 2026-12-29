#!/usr/bin/env python3
"""Static Performance Rank ceilings and petname-trust safety shields (#21481).

Pure-core slice of IDEA-0546: statically measured worlds, embedded apps and
user-supplied asset blobs are graded against explicit ceilings, and a local
client decides -- before connect/render -- whether to render, degrade,
substitute a fallback, or block, based on the rank and the petname trust
tier of the peer that supplied the content. Host/client wiring is the
umbrella's remaining scope; this module is the shared decision core.
"""

from __future__ import annotations

RANKS = ("excellent", "good", "medium", "poor", "very_poor")
TRUST_TIERS = ("unknown", "friend", "trusted", "self")

# Ceiling per metric, best rank first. A measurement at or under the ceiling
# earns that rank for the metric; over the last ceiling is very_poor.
CEILINGS = {
    "wasm_memory_mib": (16, 32, 64, 128),
    "tick_fuel_millions": (1, 4, 16, 64),
    "blob_download_mib": (1, 4, 16, 64),
    "media_complexity": (10, 25, 50, 100),
}


def _rank_index(rank):
    if rank not in RANKS:
        raise ValueError(f"unknown rank: {rank!r}")
    return RANKS.index(rank)


def rank_for(metrics):
    """Worst per-metric rank. All metrics required; unknown keys rejected."""
    if not isinstance(metrics, dict):
        raise ValueError("metrics must be a mapping")
    unknown = sorted(set(metrics) - set(CEILINGS))
    if unknown:
        raise ValueError(f"unknown metrics: {unknown}")
    missing = sorted(set(CEILINGS) - set(metrics))
    if missing:
        raise ValueError(f"missing metrics: {missing}")
    worst = 0
    for name, ceilings in CEILINGS.items():
        value = metrics[name]
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            raise ValueError(f"{name} must be a number")
        if value < 0:
            raise ValueError(f"{name} must not be negative")
        index = len(ceilings)
        for i, ceiling in enumerate(ceilings):
            if value <= ceiling:
                index = i
                break
        worst = max(worst, index)
    return RANKS[worst]


def shield_decision(rank, trust_tier, min_rank="medium"):
    """Return (action, reason); action in render/degrade/substitute/block.

    Self content always renders. Trusted peers render at or above the
    client's minimum rank and degrade below it. Friends degrade below the
    minimum. Unknown peers are substituted below medium and blocked at
    very_poor, regardless of the client's minimum.
    """
    rank_i = _rank_index(rank)
    min_i = _rank_index(min_rank)
    if trust_tier not in TRUST_TIERS:
        raise ValueError(f"unknown trust tier: {trust_tier!r}")
    if trust_tier == "self":
        return ("render", "own content")
    if trust_tier == "unknown":
        if rank == "very_poor":
            return ("block", "unknown peer, very_poor rank")
        if rank_i > RANKS.index("medium"):
            return ("substitute", "unknown peer below medium rank")
        if rank_i > min_i:
            return ("substitute", "unknown peer below client minimum rank")
        return ("render", "unknown peer meets minimum rank")
    if rank_i <= min_i:
        return ("render", f"{trust_tier} peer meets minimum rank")
    return ("degrade", f"{trust_tier} peer below minimum rank; auto-degrade")
