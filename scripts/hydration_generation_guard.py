#!/usr/bin/env python3
"""Immutable hydration generation with atomic publication guard core for #9460 (lane LZ, effort/m tranche 17).

Bounded slice only: validates a declared design/record shape. Live wiring,
adoption and deployment remain with the umbrella issue.
"""


def audit(d):
    f = []
    if not d.get("staged_before_publish"):
        f.append("artifacts/manifest must be staged before publication")
    if not d.get("validation_before_pointer"):
        f.append("current pointer moves only after validation passes")
    if not d.get("atomic_pointer_update"):
        f.append("current pointer update must be atomic (single rename/swap)")
    if d.get("mutates_published_generation"):
        f.append("a published generation is immutable; never mutate in place")
    if not d.get("manifest_hashes"):
        f.append("manifest must carry content hashes")
    if not d.get("previous_generation_retained"):
        f.append("previous generation retained for rollback")
    if d.get("failed_validation_publishes"):
        f.append("failed validation must not publish")
    if not d.get("generation_id_monotonic"):
        f.append("generation ids must be monotonic")
    return f


def good():
    return {
        "staged_before_publish": True,
        "validation_before_pointer": True,
        "atomic_pointer_update": True,
        "manifest_hashes": True,
        "previous_generation_retained": True,
        "generation_id_monotonic": True,
    }


def self_check():
    assert audit(good()) == []
    assert audit({})


if __name__ == "__main__":
    self_check()
    print("hydration_generation_guard self-check OK")
