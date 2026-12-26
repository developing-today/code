#!/usr/bin/env python3
"""Guard for #30083: id-core clippy -D warnings campaign invariants.

A campaign progress record must show: a measured baseline violation count;
the current count never exceeds the baseline or the previous record (the
campaign only ratchets down); the gate is not weakened to get green (no
crate-level allow silencing pedantic/nursery/cargo/all, -D warnings stays);
mechanical (clippy --fix, hand-reviewed) and judgment classes are tracked
separately; every landed tranche names its PR and verification run.
"""

from __future__ import annotations

SILENCING_ALLOWS = {
    "clippy::pedantic",
    "clippy::nursery",
    "clippy::cargo",
    "clippy::all",
    "warnings",
}


def check(record: dict) -> list[str]:
    findings: list[str] = []
    baseline = record.get("baseline_count")
    current = record.get("current_count")
    previous = record.get("previous_count")
    if baseline is None or baseline <= 0:
        findings.append("campaign has no measured positive baseline count")
    if current is None:
        findings.append("campaign record has no current violation count")
    else:
        if baseline is not None and current > baseline:
            findings.append("violation count above baseline (ratchet broken)")
        if previous is not None and current > previous:
            findings.append("violation count increased since previous record")
    if not record.get("deny_warnings_gate"):
        findings.append("-D warnings gate dropped or weakened")
    for allow in record.get("crate_level_allows", []):
        if allow in SILENCING_ALLOWS:
            findings.append(f"crate-level allow silences the campaign: {allow}")
    classes = record.get("classes") or {}
    for name in ("mechanical", "judgment"):
        if name not in classes:
            findings.append(f"lint classes not tracked separately: missing {name}")
    for tranche in record.get("landed_tranches", []):
        if not tranche.get("pr"):
            findings.append("landed tranche without a PR reference")
        if not tranche.get("verification_run"):
            findings.append("landed tranche without a verification run")
        if tranche.get("kind") == "mechanical" and not tranche.get("hand_reviewed"):
            findings.append("mechanical clippy --fix tranche not hand-reviewed")
    return findings


def _self_check() -> None:
    ok = {
        "baseline_count": 983,
        "previous_count": 983,
        "current_count": 820,
        "deny_warnings_gate": True,
        "crate_level_allows": [],
        "classes": {
            "mechanical": ["clippy::use_self"],
            "judgment": ["clippy::map_err_ignore"],
        },
        "landed_tranches": [
            {
                "pr": 30141,
                "kind": "mechanical",
                "hand_reviewed": True,
                "verification_run": "51650082853",
            }
        ],
    }
    assert check(ok) == [], check(ok)
    print("clippy_campaign_guard self-check ok")


if __name__ == "__main__":
    _self_check()
