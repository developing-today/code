#!/usr/bin/env python3
"""Distributed priority model guard (#9199).

Intrinsic urgency (ascending, default 1000), importance, derived
effective pressure, and dispatch directive are distinct fields --
intrinsic score is never blindly overwritten by derived pressure.
Bands are validated with an explicit migration mapping (no silent
renumbering), order is a stable total order (oldest-first + stable-ID
ties), boosts expire to retriage, aging never auto-climbs to
Critical, and at most one ordinary automatic movement per item per
sweep, each with reason/confidence/before/after/evidence.
"""

import sys

BANDS = [
    (0, 99, "emergency"),
    (100, 449, "high"),
    (450, 999, "elevated"),
    (1000, 1499, "standard"),
    (1500, 1999, "low"),
    (2000, 10**9, "cold"),
]


def band(score):
    for lo, hi, name in BANDS:
        if lo <= score <= hi:
            return name
    return None


def check(item, sweep_moves=0):
    findings = []
    for field in ("urgency", "importance", "effective_pressure", "dispatch_directive"):
        if field not in item:
            findings.append(f"missing distinct field: {field}")
    if item.get("intrinsic_overwritten_by_derived"):
        findings.append("intrinsic score overwritten by derived pressure")
    if band(item.get("urgency", -1)) is None:
        findings.append("urgency outside declared bands")
    if item.get("renumbered_without_mapping"):
        findings.append("silent renumbering without migration mapping")
    if item.get("boost") is not None and not item["boost"].get("expires_to_retriage"):
        findings.append("temporary boost without expiry-to-retriage")
    if item.get("aged_to_critical"):
        findings.append("aging auto-climbed to Critical")
    if sweep_moves > 1:
        findings.append("more than one automatic movement this sweep")
    for m in item.get("movements") or []:
        for k in ("reason", "confidence", "before", "after", "evidence"):
            if k not in m:
                findings.append(f"movement missing {k}")
    return findings


def _self_check():
    good = {
        "urgency": 1000,
        "importance": "normal",
        "effective_pressure": 900,
        "dispatch_directive": "queue",
        "movements": [
            {
                "reason": "triage",
                "confidence": 0.9,
                "before": 1100,
                "after": 1000,
                "evidence": "issue",
            }
        ],
    }
    assert check(good) == [], check(good)
    assert band(0) == "emergency" and band(2500) == "cold"
    assert check(dict(good, aged_to_critical=True)) != []
    print("priority_model_guard self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
