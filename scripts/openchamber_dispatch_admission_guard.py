#!/usr/bin/env python3
"""Guard for #1187: OpenChamber dispatch v1.1 admission invariants.

A dispatch decision record must show: only executor:openchamber tasks are
claimed; admission checks location capacity AND a fresh pool quota read
(>=85% of window = no new heavy work); no slot/headroom hands the task back
parked as executor-saturated with an issue note (never a silent backlog);
Frontier escalation carries recorded evidence; a quota wall parks blocked
with the wall named and never falls back to PAYG; the session binding
(session id, location, pool/route, started-at) is recorded on the task.
"""

from __future__ import annotations

HEAVY_POOL_CEILING_PCT = 85


def check(record: dict) -> list[str]:
    findings: list[str] = []
    decision = record.get("decision")
    if decision == "admit":
        if record.get("executor") != "openchamber":
            findings.append("admitted task without executor:openchamber marker")
        if not record.get("location_has_capacity"):
            findings.append("admitted with location at capacity")
        if not record.get("quota_read_fresh"):
            findings.append("admitted without a fresh pool quota read")
        pct = record.get("pool_window_pct")
        if pct is None:
            findings.append("admitted with unknown pool window usage")
        elif pct >= HEAVY_POOL_CEILING_PCT and record.get("heavy"):
            findings.append("heavy work admitted at >=85% of pool window")
        binding = record.get("binding") or {}
        for field in ("session_id", "location", "pool_route", "started_at"):
            if not binding.get(field):
                findings.append(f"binding missing {field}")
    elif decision == "hand_back":
        if record.get("park_reason") != "executor-saturated":
            findings.append("hand-back not parked as executor-saturated")
        if not record.get("issue_noted"):
            findings.append("hand-back not noted on the issue (silent backlog)")
    elif decision == "wall_park":
        if not record.get("wall_named"):
            findings.append("quota wall park does not name the wall")
        if record.get("payg_fallback"):
            findings.append("quota wall fell back to PAYG")
    else:
        findings.append(f"unknown dispatch decision: {decision!r}")
    if record.get("tier") == "frontier" and not record.get("escalation_evidence"):
        findings.append("Frontier escalation without recorded evidence")
    return findings


def _self_check() -> None:
    ok = {
        "decision": "admit",
        "executor": "openchamber",
        "location_has_capacity": True,
        "quota_read_fresh": True,
        "pool_window_pct": 40,
        "heavy": True,
        "tier": "workhorse",
        "binding": {
            "session_id": "s1",
            "location": "amd-6",
            "pool_route": "opencode-route/workhorse",
            "started_at": "2026-12-24T21:00:00Z",
        },
    }
    assert check(ok) == [], check(ok)
    assert (
        check(
            {
                "decision": "hand_back",
                "park_reason": "executor-saturated",
                "issue_noted": True,
            }
        )
        == []
    )
    print("openchamber_dispatch_admission_guard self-check ok")


if __name__ == "__main__":
    _self_check()
