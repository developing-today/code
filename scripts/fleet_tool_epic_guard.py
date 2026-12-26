#!/usr/bin/env python3
"""Guard for #8990: fleet tool — one door for coordination/mirroring/backups.

Every child carries epic/fleet-tool and is a native sub-issue; every
coordination route goes through the one fleet door with a named
fallback and degraded mode; mirror, local replica, and backup legs
must each be present before the epic can claim one-door coverage.
"""

from __future__ import annotations

LABEL = "epic/fleet-tool"
REQUIRED_LEGS = ("github_mirror", "local_replica", "backup", "label_demirror")


def audit(record: dict) -> list[str]:
    findings: list[str] = []
    for c in record.get("children") or []:
        n = c.get("number", "?")
        if LABEL not in (c.get("labels") or []):
            findings.append(f"#{n}: missing {LABEL} label")
        if not c.get("sub_issue") and not c.get("link_exception"):
            findings.append(f"#{n}: not a native sub-issue and no exception noted")
    for route in record.get("routes") or []:
        name = route.get("name", "?")
        if not route.get("through_fleet_door"):
            findings.append(f"route {name}: bypasses the one fleet door")
        if not route.get("fallback"):
            findings.append(f"route {name}: no named fallback")
        if not route.get("degraded_mode"):
            findings.append(f"route {name}: no degraded mode declared")
    legs = record.get("legs") or {}
    for leg in REQUIRED_LEGS:
        if not legs.get(leg):
            findings.append(f"leg {leg}: missing — one-door coverage incomplete")
    new = record.get("new_issue")
    if new is not None:
        if LABEL not in (new.get("labels") or []):
            findings.append(f"new issue: {LABEL} label not applied at filing")
        if not new.get("sub_issue"):
            findings.append("new issue: not added as sub-issue of #8990 at filing")
    return findings


def _self_check() -> None:
    good = {
        "children": [{"number": 8583, "labels": [LABEL], "sub_issue": True}],
        "routes": [
            {
                "name": "queue",
                "through_fleet_door": True,
                "fallback": "github-mirror",
                "degraded_mode": "read-only",
            }
        ],
        "legs": {leg: True for leg in REQUIRED_LEGS},
    }
    assert audit(good) == [], audit(good)
    print("fleet_tool_epic_guard self-check OK")


if __name__ == "__main__":
    _self_check()
