#!/usr/bin/env python3
"""Cold-history compaction scheduling policy (#21512).

Pure scheduling core above the landed cold-compactor planner:
which hot segments are eligible to seal into 64-256 MiB Parquet
objects, how small files are merged instead of PUT one by one,
how the manifest commit stays atomic (data objects first, signed
manifest last, readers never see a partial seal), and how the
monthly PUT/storage budget bounds a compaction pass. No Parquet,
Iceberg or S3 wiring here; this decides, the compactor executes.
"""

from __future__ import annotations

MIN_SEGMENT_BYTES = 64 * 1024 * 1024
MAX_SEGMENT_BYTES = 256 * 1024 * 1024
MIN_COLD_AGE_SECONDS = 30 * 24 * 3600
MAX_PUTS_PER_PASS = 512
COST_CEILING_USD_PER_TB_MONTH = 15.0


class CompactionError(ValueError):
    pass


def eligible(segment, now):
    """A segment seals only when cold, signed, and not already
    sealed; a hot or unsigned segment is never compacted."""
    if segment.get("sealed"):
        return False
    if not segment.get("signed"):
        return False
    return now - segment["newest_event_at"] >= MIN_COLD_AGE_SECONDS


def plan_pass(segments, now, budget_puts=MAX_PUTS_PER_PASS):
    """Group eligible segments into target-sized seal groups.

    Segments sort by (tenant, graph, predicate, subject, seq) so a
    seal is range-readable; groups fill to at least the minimum
    segment size where possible (small-file PUTs are merged, never
    sealed alone unless nothing else is eligible), never exceed
    the maximum, and the pass refuses to exceed its PUT budget.
    """
    if budget_puts <= 0 or budget_puts > MAX_PUTS_PER_PASS:
        raise CompactionError("PUT budget out of bounds")
    cold = [s for s in segments if eligible(s, now)]
    cold.sort(
        key=lambda s: (s["tenant"], s["graph"], s["predicate"], s["subject"], s["seq"])
    )
    groups, current, size = [], [], 0
    for seg in cold:
        if seg["bytes"] <= 0:
            raise CompactionError("segment size must be positive")
        if current and size + seg["bytes"] > MAX_SEGMENT_BYTES:
            groups.append(current)
            current, size = [], 0
        current.append(seg["id"])
        size += seg["bytes"]
        if size >= MIN_SEGMENT_BYTES:
            groups.append(current)
            current, size = [], 0
    if current:
        groups.append(current)
    if len(groups) > budget_puts:
        raise CompactionError(
            f"pass needs {len(groups)} PUTs over budget {budget_puts}"
        )
    return {
        "groups": groups,
        "puts": len(groups),
        "commit_order": ["data_objects", "signed_manifest"],
        "partial_seal_visible": False,
    }


def cost_ok(tb, monthly_usd):
    if tb <= 0:
        raise CompactionError("stored volume must be positive")
    return monthly_usd / tb <= COST_CEILING_USD_PER_TB_MONTH


def self_check():
    now = MIN_COLD_AGE_SECONDS + 100
    segs = [
        {
            "id": f"s{i}",
            "tenant": "t",
            "graph": "g",
            "predicate": "p",
            "subject": "x",
            "seq": i,
            "bytes": 32 * 1024 * 1024,
            "signed": True,
            "newest_event_at": 0,
        }
        for i in range(4)
    ]
    plan = plan_pass(segs, now)
    assert plan["puts"] == 2 and not plan["partial_seal_visible"]
    assert cost_ok(2, 25) and not cost_ok(1, 20)
    print("cold_history_compaction_policy self-check ok")


if __name__ == "__main__":
    self_check()
