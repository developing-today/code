#!/usr/bin/env python3
"""Fail-closed restic-check failure classification (#19725).

A failed `restic check` whose output was discarded proves nothing about
cause: transient object-store reads, repository integrity damage, and
unknown failures are distinct, and destructive repair/prune is refused
without integrity evidence. Snapshots stay intact either way.
"""

from __future__ import annotations

from typing import Any

TRANSIENT_MARKERS = (
    "timeout",
    "connection reset",
    "503",
    "429",
    "temporary failure",
    "i/o timeout",
)
INTEGRITY_MARKERS = (
    "pack id does not match",
    "index not found",
    "blob not found",
    "data is damaged",
    "checksum mismatch",
    "repository is corrupted",
)


def classify_restic_check(
    *,
    exit_code: int,
    output_captured: bool,
    output: str = "",
    credentials_in_output: bool = False,
    destructive_repair_proposed: bool = False,
    snapshots_intact: bool = True,
) -> dict[str, Any]:
    findings: list[str] = []
    text = output.lower()
    if exit_code == 0:
        kind = "verified"
    elif not output_captured or not text.strip():
        kind = "unknown_output_discarded"
        findings.append("check_output_discarded_cause_unknown")
    elif any(m in text for m in INTEGRITY_MARKERS):
        kind = "integrity"
    elif any(m in text for m in TRANSIENT_MARKERS):
        kind = "transient_read"
    else:
        kind = "unknown"
        findings.append("unclassified_check_failure")
    if credentials_in_output:
        findings.append("credentials_logged")
    if not snapshots_intact:
        findings.append("snapshots_not_intact")
    if destructive_repair_proposed and kind != "integrity":
        findings.append("destructive_repair_without_integrity_evidence")
    # Downstream legs proceed only on a verified check.
    may_proceed = exit_code == 0 and not findings
    return {
        "status": "ready" if may_proceed else "blocked",
        "kind": kind,
        "may_proceed_to_next_leg": may_proceed,
        "findings": sorted(set(findings)),
    }


def _self_check() -> None:
    ok = classify_restic_check(
        exit_code=0, output_captured=True, output="no errors were found"
    )
    assert ok["status"] == "ready", ok
    print("restic_check_guard self-check ok")


if __name__ == "__main__":
    _self_check()
