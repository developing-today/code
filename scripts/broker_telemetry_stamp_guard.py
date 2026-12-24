#!/usr/bin/env python3
"""Broker telemetry-stamp completeness guard (#16904).

The queue broker's claim/complete path recorded no telemetry stamps
(provider/model/variant/session all null), making adoption unmeasurable.
This guard names each missing or empty stamp field, unstamped rows
counted in an adoption denominator, and adoption claims made while
stamps are incomplete.
"""

STAMP_FIELDS = ("provider", "model", "variant", "session")


def evaluate(snap):
    findings = []
    stamps = snap.get("stamps") or {}
    missing = []
    for field in STAMP_FIELDS:
        value = stamps.get(field)
        if value is None:
            findings.append(f"stamp-missing-{field}")
            missing.append(field)
        elif isinstance(value, str) and not value.strip():
            findings.append(f"stamp-empty-{field}")
            missing.append(field)
    if missing and snap.get("denominator_includes_unstamped"):
        findings.append("unstamped-in-denominator")
    if missing and snap.get("adoption_claimed"):
        findings.append("adoption-claimed-without-stamps")
    return findings


def _self_check():
    ok = {"stamps": {"provider": "p", "model": "m", "variant": "v", "session": "s"}}
    assert evaluate(ok) == []
    assert "stamp-missing-model" in evaluate({"stamps": {"provider": "p"}})
    print("broker_telemetry_stamp_guard self-check OK")


if __name__ == "__main__":
    _self_check()
