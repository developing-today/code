#!/usr/bin/env python3
"""T1/T2/T3 latency + batch measurement-record gate (issue #15423).

The design record's table rows must be measured, never estimated,
via one remotely dispatched job, and the measurement waits if the
laptop is unreachable.  This core judges a measurement record and
renders the table rows: every tier needs enough timed samples and
batch observations from a named dispatched run; an estimated value,
a missing tier, or an unreachable laptop yields no rows at all
rather than a fabricated number.
"""

from __future__ import annotations
import math

TIERS = ("T1", "T2", "T3")
MIN_SAMPLES = 10
MIN_BATCH_SIZES = 2


def _pct(sorted_vals, q):
    if not sorted_vals:
        return None
    idx = min(len(sorted_vals) - 1, math.ceil(q * len(sorted_vals)) - 1)
    return sorted_vals[max(0, idx)]


def evaluate(record):
    """Return {verdict: measured|wait|rejected, reasons, rows}."""
    if not isinstance(record, dict) or not record:
        return {"verdict": "rejected", "reasons": ["no measurement record"], "rows": {}}
    if record.get("laptop_reachable") is not True:
        return {
            "verdict": "wait",
            "reasons": ["laptop unreachable: measurement waits, no estimates"],
            "rows": {},
        }
    reasons = []
    if record.get("estimated") is True:
        reasons.append("record is estimated, not measured")
    if not record.get("dispatched_run"):
        reasons.append("no dispatched run linked as evidence")
    tiers = record.get("tiers") or {}
    rows = {}
    for tier in TIERS:
        data = tiers.get(tier) or {}
        samples = data.get("latency_ms") or []
        batches = data.get("batch") or {}
        if len(samples) < MIN_SAMPLES:
            reasons.append(f"{tier}: {len(samples)} latency samples < {MIN_SAMPLES}")
            continue
        if any((not isinstance(s, (int, float))) or s <= 0 for s in samples):
            reasons.append(f"{tier}: non-positive latency sample")
            continue
        if len(batches) < MIN_BATCH_SIZES:
            reasons.append(f"{tier}: batch behaviour needs >= {MIN_BATCH_SIZES} sizes")
            continue
        srt = sorted(samples)
        rows[tier] = {
            "n": len(samples),
            "p50_ms": _pct(srt, 0.50),
            "p95_ms": _pct(srt, 0.95),
            "batch_sizes": sorted(int(k) for k in batches),
        }
    if reasons:
        return {"verdict": "rejected", "reasons": reasons, "rows": {}}
    return {
        "verdict": "measured",
        "reasons": [f"measured via dispatched run {record['dispatched_run']}"],
        "rows": rows,
    }


def _good(**over):
    tier = {"latency_ms": [10 + i for i in range(12)], "batch": {"1": 12.0, "8": 40.0}}
    rec = {
        "laptop_reachable": True,
        "estimated": False,
        "dispatched_run": "51600000000",
        "tiers": {t: dict(tier) for t in TIERS},
    }
    rec.update(over)
    return rec


def self_check():
    v = evaluate(_good())
    assert v["verdict"] == "measured" and set(v["rows"]) == set(TIERS)
    assert evaluate(_good(laptop_reachable=False))["verdict"] == "wait"
    assert evaluate(_good(estimated=True))["verdict"] == "rejected"
    print("fleet_tier_latency_measurement self-check ok")


if __name__ == "__main__":
    self_check()
