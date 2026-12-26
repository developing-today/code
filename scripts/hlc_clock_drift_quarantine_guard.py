#!/usr/bin/env python3
"""Guard for #22897: HLC max_offset clock-drift quarantine on incoming
ID sync envelopes. An envelope whose HLC physical component exceeds
local physical time by more than max_offset must be rejected or
quarantined, never allowed to advance local timestamps."""

from __future__ import annotations


def check_envelopes(envelopes: list[dict]) -> list[str]:
    findings: list[str] = []
    for env in envelopes:
        peer = env.get("peer")
        physical = env.get("hlc_physical_ms")
        local = env.get("local_physical_ms")
        max_offset = env.get("max_offset_ms")
        disposition = env.get("disposition")
        if not isinstance(max_offset, (int, float)) or max_offset <= 0:
            findings.append(f"peer {peer!r} max_offset unset or unbounded")
            continue
        if physical is None or local is None:
            findings.append(f"peer {peer!r} envelope timing unknown")
            continue
        drift = physical - local
        if drift > max_offset and disposition not in ("quarantined", "rejected"):
            findings.append(
                f"peer {peer!r} drift {drift}ms over max_offset "
                f"{max_offset}ms was {disposition!r}, not quarantined"
            )
        if drift > max_offset and env.get("advanced_local_clock"):
            findings.append(f"peer {peer!r} over-offset envelope advanced local clock")
        if disposition not in ("accepted", "quarantined", "rejected"):
            findings.append(f"peer {peer!r} unknown disposition {disposition!r}")
    return findings


def _self_check() -> None:
    good = [
        {
            "peer": "a",
            "hlc_physical_ms": 1000,
            "local_physical_ms": 990,
            "max_offset_ms": 5000,
            "disposition": "accepted",
        },
        {
            "peer": "b",
            "hlc_physical_ms": 999999,
            "local_physical_ms": 990,
            "max_offset_ms": 5000,
            "disposition": "quarantined",
        },
    ]
    assert check_envelopes(good) == [], check_envelopes(good)
    bad = [dict(good[1], disposition="accepted")]
    assert check_envelopes(bad), "accepted over-offset envelope flagged"


if __name__ == "__main__":
    _self_check()
    print("hlc_clock_drift_quarantine_guard self-check ok")
