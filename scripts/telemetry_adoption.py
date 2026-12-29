#!/usr/bin/env python3
"""Fleet telemetry adoption gate (code#4919 slice).

#4919: workers complete tasks without pool/model/effort/cost fields,
so cost and routing evidence silently has holes.  This pure core
scores a batch of completion records: a record counts as adopted
only when ALL four fields are present and non-empty (a record with
pool+model but no cost still breaks cost accounting), the adoption
rate is computed over the whole batch, and the gate verdict names
the missing-field breakdown so the fix targets the worst field
first.  An empty batch is unverified, never a pass.
"""

from __future__ import annotations

FIELDS = ("pool", "model", "effort", "cost")
DEFAULT_THRESHOLD = 0.95


def classify(records: list[dict], threshold: float = DEFAULT_THRESHOLD) -> dict:
    if not 0.0 < threshold <= 1.0:
        raise ValueError("threshold must be in (0, 1]")
    if not records:
        return {"verdict": "unverified", "rate": None, "missing": {}, "incomplete": []}
    missing = {field: 0 for field in FIELDS}
    incomplete: list[str] = []
    for i, record in enumerate(records):
        absent = [f for f in FIELDS if record.get(f) in (None, "")]
        for field in absent:
            missing[field] += 1
        if absent:
            incomplete.append(str(record.get("task", i)))
    rate = (len(records) - len(incomplete)) / len(records)
    return {
        "verdict": "adopted" if rate >= threshold else "below-threshold",
        "rate": rate,
        "missing": {f: n for f, n in missing.items() if n},
        "incomplete": incomplete,
    }
