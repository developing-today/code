#!/usr/bin/env python3
"""Guard queue telemetry rollup publication (#16904).

Stamped claim/complete events only become adoption evidence when the
broker serves the cross-task events list and the rollup publishes an
honest share over a complete window. An empty window is unmeasurable,
not adopted; per-pool/per-effort cells require stamped completions;
and already-null historical events cannot be backfilled into stamps.
"""

import math


def _is_count(value):
    return isinstance(value, int) and not isinstance(value, bool) and value >= 0


def evaluate(state):
    """Keys: events_list_available, total_completions,
    stamped_completions, adoption_share_reported, per_pool_cells,
    per_effort_cells, backfill_claimed_for_null_events,
    window_complete."""
    total = state.get("total_completions")
    stamped = state.get("stamped_completions")
    pool_cells = state.get("per_pool_cells")
    effort_cells = state.get("per_effort_cells")
    if (
        not all(_is_count(v) for v in (total, stamped, pool_cells, effort_cells))
        or stamped > total
    ):
        return ["malformed-rollup-counts"]

    findings = []
    share = state.get("adoption_share_reported")
    if not state.get("events_list_available"):
        findings.append("cross-task-events-list-unavailable")
    if total == 0 and share is not None:
        findings.append("empty-window-reported-as-adopted")
    if total > 0:
        expected = stamped / total
        if (
            isinstance(share, bool)
            or not isinstance(share, (int, float))
            or not math.isfinite(share)
            or abs(share - expected) > 1e-9
        ):
            findings.append("adoption-share-mismatch")
        if share is not None and not state.get("window_complete"):
            findings.append("partial-window-adoption-share")
    if stamped > 0 and (pool_cells == 0 or effort_cells == 0):
        findings.append("stamped-completions-without-rollup-cells")
    if stamped == 0 and (pool_cells > 0 or effort_cells > 0):
        findings.append("rollup-cells-without-stamped-completions")
    if state.get("backfill_claimed_for_null_events"):
        findings.append("null-events-backfill-claimed")
    return findings


def _self_check():
    base = {
        "events_list_available": True,
        "total_completions": 4,
        "stamped_completions": 3,
        "adoption_share_reported": 0.75,
        "per_pool_cells": 2,
        "per_effort_cells": 2,
        "backfill_claimed_for_null_events": False,
        "window_complete": True,
    }
    assert evaluate(base) == []
    assert "adoption-share-mismatch" in evaluate(
        {**base, "adoption_share_reported": 1.0}
    )
    print("queue_telemetry_rollup_guard self-check ok")


if __name__ == "__main__":
    _self_check()
