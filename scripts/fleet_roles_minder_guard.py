#!/usr/bin/env python3
"""Fleet roles: exactly one minder that kicks, hourly dropped-thread catcher, blocked-claim validator, dual advocate versions.

Bounded guard slice for developing-today/code#8826 (lane PA,
2026-12-24). validate(record) returns named findings; an empty list
means the record satisfies every invariant stated on the issue.
The umbrella issue stays open for its live remainder.
"""

import sys


def _ok_0(v):
    return v == 1


def _ok_1(v):
    return v is True


def _ok_2(v):
    return isinstance(v, (int, float)) and 0 < v <= 1


def _ok_3(v):
    return isinstance(v, (int, float)) and v >= 2


def _ok_4(v):
    return v is True


def _ok_5(v):
    return isinstance(v, (list, tuple, set)) and {"muse", "openchamber"} <= set(v)


def _ok_6(v):
    return v is True


def _ok_7(v):
    return bool(v)


def validate(record):
    findings = []
    if not _ok_0(record.get("minder_count")):
        findings.append("exactly one fleet minder job")
    if not _ok_1(record.get("minder_kicks")):
        findings.append("minder actively kicks, not just watches")
    if not _ok_2(record.get("catcher_interval_hours")):
        findings.append("dropped-thread catcher runs at least hourly")
    if not _ok_3(record.get("catcher_window_hours")):
        findings.append("catcher reviews at least the past 2 hours")
    if not _ok_4(record.get("blocked_claim_validator")):
        findings.append("blocked claims are validated, assumed wrong until proven")
    if not _ok_5(record.get("advocate_versions")):
        findings.append(
            "issue/priority/design functions exist in Muse and OpenChamber versions"
        )
    if not _ok_6(record.get("absorbed_crons_deleted_after_clean_run")):
        findings.append("absorbed crons deleted only after a clean advocate run")
    if not _ok_7(record.get("living_doc")):
        findings.append("living document recorded")
    return findings


GOOD = {
    "minder_count": 1,
    "minder_kicks": True,
    "catcher_interval_hours": 1,
    "catcher_window_hours": 2,
    "blocked_claim_validator": True,
    "advocate_versions": ["muse", "openchamber"],
    "absorbed_crons_deleted_after_clean_run": True,
    "living_doc": "doc/living/fleet-roles-minder-catcher-advocate.md",
}


def _self_check():
    assert validate(GOOD) == [], validate(GOOD)
    for key in GOOD:
        broken = dict(GOOD)
        broken[key] = None
        assert validate(broken), key
    print("fleet_roles_minder_guard: self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
