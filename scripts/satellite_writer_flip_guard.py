#!/usr/bin/env python3
"""Guard for the satellite-board writer flip evidence (code#19822).

Live production operation, operator-gated: verify-only first run,
flip to hosted writer, one hosted reconcile cycle, rollback to the
laptop writer, one laptop cycle, evidence linked from the parent.
A lane pickup or a flip without rollback evidence never counts.
"""

from __future__ import annotations

SEQUENCE = ("verify_only", "flip", "hosted_cycle", "rollback", "laptop_cycle")


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    if not record.get("board"):
        findings.append("satellite board not named")
    if record.get("actor") != "operator":
        findings.append("flip not executed as a deliberate operator act")
    if not record.get("runbook_followed"):
        findings.append("writer-lease flip runbook not followed")
    steps = record.get("steps") or []
    names = [s.get("name") for s in steps]
    if names != list(SEQUENCE):
        findings.append(f"sequence is not {' -> '.join(SEQUENCE)}")
    by_name = {s.get("name"): s for s in steps}
    verify = by_name.get("verify_only") or {}
    if verify and not (verify.get("mode") and verify.get("lease_value")):
        findings.append("verify-only header missing mode or lease value")
    for step in ("hosted_cycle", "laptop_cycle"):
        entry = by_name.get(step) or {}
        if entry and not entry.get("lease_header_evidence"):
            findings.append(f"{step} missing lease header evidence")
    if "flip" in by_name and "rollback" not in by_name:
        findings.append("flip without rollback")
    if not record.get("evidence_posted"):
        findings.append("evidence not posted on the issue")
    if not record.get("parent_linked"):
        findings.append("evidence not linked from parent issue")
    return findings


def _self_check() -> None:
    good = {
        "board": "satellite-1",
        "actor": "operator",
        "runbook_followed": True,
        "evidence_posted": True,
        "parent_linked": True,
        "steps": [
            {"name": "verify_only", "mode": "verify", "lease_value": "laptop"},
            {"name": "flip"},
            {"name": "hosted_cycle", "lease_header_evidence": "hosted"},
            {"name": "rollback"},
            {"name": "laptop_cycle", "lease_header_evidence": "laptop"},
        ],
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("satellite_writer_flip_guard self-check OK")


if __name__ == "__main__":
    _self_check()
