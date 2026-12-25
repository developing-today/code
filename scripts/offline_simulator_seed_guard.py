#!/usr/bin/env python3
"""Guard: seeded offline simulator/reference-model determinism (#9495)."""

import sys


def validate(rec):
    f = []
    if rec.get("seed") is None:
        f.append("seed not recorded")
    runs = rec.get("runs") or []
    if len(runs) < 2:
        f.append("need >=2 runs to prove determinism")
    hashes = {r.get("trace_hash") for r in runs if r.get("seed") == rec.get("seed")}
    if len(hashes) > 1:
        f.append("same seed produced divergent trace hashes")
    if any(not r.get("trace_hash") for r in runs):
        f.append("run missing trace_hash")
    if rec.get("uses_wall_clock"):
        f.append("simulator uses wall clock")
    if rec.get("uses_network"):
        f.append("simulator uses network")
    if not rec.get("fixture_version"):
        f.append("fixture version not pinned")
    if not rec.get("reference_model_version"):
        f.append("reference model version not pinned")
    if rec.get("divergence") and not rec.get("divergence_named"):
        f.append("divergence not named")
    if not rec.get("scenarios"):
        f.append("no scenarios covered")
    return f


GOOD = {
    "seed": 42,
    "fixture_version": "v3",
    "reference_model_version": "rm1",
    "uses_wall_clock": False,
    "uses_network": False,
    "scenarios": ["claim", "expire"],
    "runs": [{"seed": 42, "trace_hash": "abc"}, {"seed": 42, "trace_hash": "abc"}],
}

if __name__ == "__main__":
    assert validate(GOOD) == [], validate(GOOD)
    print("offline_simulator_seed_guard self-check OK")
