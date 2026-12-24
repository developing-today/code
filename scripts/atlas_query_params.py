#!/usr/bin/env python3
"""Atlas query-time parameter surface (code#5774 slice).

#5774's principle: anything not baked into storage is settable per
query, with identical parameter names on the CLI and in the raw
query format.  This pure core resolves one parameter vector:
unknown knobs are rejected (a typo must not silently use defaults),
an explicit weight of 0 removes that signal for the query (the
user's call, distinct from the automatic classifier's floor),
``--raw`` is the planner/spell/expansion-off preset, and the full
resolved vector plus its versioned default-set name is what gets
logged so a benchmark run is reproducible.
"""

from __future__ import annotations

KNOBS = {
    "per_shard_top_k": 20,
    "global_top_k": 10,
    "weight_dense": 1.0,
    "weight_bm25": 1.0,
    "weight_splade": 1.0,
    "jaccard_depth": 50,
    "jaccard_threshold": 0.3,
    "rrf_k": 60,
    "expand_n": 0,
}
SIGNALS = ("dense", "bm25", "splade")
STAGES = ("planner", "spell")


def resolve(
    overrides: dict | None = None,
    *,
    raw: bool = False,
    default_set: str = "defaults-v1",
) -> dict:
    overrides = dict(overrides or {})
    unknown = sorted(set(overrides) - set(KNOBS) - set(STAGES))
    if unknown:
        raise ValueError(f"unknown query knobs: {unknown}")
    if not default_set:
        raise ValueError("default set must be versioned and named")
    vector = dict(KNOBS)
    for key, value in overrides.items():
        if key in KNOBS:
            vector[key] = value
    for key in ("per_shard_top_k", "global_top_k", "jaccard_depth", "rrf_k"):
        if (
            isinstance(vector[key], bool)
            or not isinstance(vector[key], int)
            or vector[key] <= 0
        ):
            raise ValueError(f"{key} must be a positive integer")
    if vector["expand_n"] < 0:
        raise ValueError("expand_n must not be negative")
    for signal in SIGNALS:
        if vector[f"weight_{signal}"] < 0:
            raise ValueError(f"weight_{signal} must not be negative")
    stages = {stage: overrides.get(stage, "on") for stage in STAGES}
    for stage, value in stages.items():
        if value not in ("on", "off", "deprioritized"):
            raise ValueError(f"{stage} must be on/off/deprioritized")
    if raw:
        # --raw: planner off, spell off, query verbatim, no expansion.
        stages = {stage: "off" for stage in STAGES}
        vector["expand_n"] = 0
    return {
        "default_set": default_set,
        "vector": vector,
        "stages": stages,
        # Explicit 0 is honoured: that signal is out for this query.
        "active_signals": [s for s in SIGNALS if vector[f"weight_{s}"] > 0],
    }
