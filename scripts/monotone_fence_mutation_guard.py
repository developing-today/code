#!/usr/bin/env python3
"""Guard: monotone fence generation, conditional local mutations (#9487).

Fence generations are strictly monotone and never reused; every local
lifecycle mutation is conditional on presenting the current fence, so a
stale claimant cannot mutate after takeover. Takeover increments the
fence, an expired lease cannot mutate, and a refused mutation is named,
not silently dropped.
"""

import sys


def validate(rec):
    f = []
    if not (rec.get("fence", 0) > rec.get("previous_fence", 0)):
        f.append("fence generation did not strictly increase")
    if rec.get("fence_reused"):
        f.append("fence generation reused")
    if not rec.get("mutation_conditional_on_fence"):
        f.append("local mutation not conditional on current fence")
    if rec.get("presented_fence") != rec.get("fence") and rec.get("mutated"):
        f.append("stale claimant mutated after takeover")
    if rec.get("takeover") and not rec.get("takeover_incremented_fence"):
        f.append("takeover did not increment the fence")
    if rec.get("lease_expired") and rec.get("mutated"):
        f.append("expired lease mutated local lifecycle")
    if rec.get("refused") and not rec.get("refusal_named"):
        f.append("fence refusal not named to the caller")
    if rec.get("mutated") and not rec.get("mutation_recorded_with_fence"):
        f.append("mutation not recorded with its fence generation")
    return f


GOOD = {
    "fence": 9,
    "previous_fence": 8,
    "fence_reused": False,
    "mutation_conditional_on_fence": True,
    "presented_fence": 9,
    "mutated": True,
    "takeover": True,
    "takeover_incremented_fence": True,
    "lease_expired": False,
    "refused": False,
    "refusal_named": True,
    "mutation_recorded_with_fence": True,
}

if __name__ == "__main__":
    assert validate(GOOD) == [], validate(GOOD)
    print("monotone_fence_mutation_guard self-check OK")
