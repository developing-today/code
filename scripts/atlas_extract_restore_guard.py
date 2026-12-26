#!/usr/bin/env python3
"""Guard for #3125: Atlas extract/backup restore discipline.

Distinct from the provenance-registry slice: every corpus has both a
backup and a plain extract, extracts are content-addressed and hash-
verified on restore, a restore drill is recorded (not just a backup),
nothing is stripped to save space (only byte-identical dupes cleaned,
backups kept), occurrence counts survive restore, and multi-DB vector
resolution is deterministic with a named tie-break.
"""

from __future__ import annotations


def check(record: dict) -> list[str]:
    findings: list[str] = []
    for corpus in record.get("corpora", []):
        name = corpus.get("name")
        if not corpus.get("backup"):
            findings.append(f"corpus {name} has no backup")
        if not corpus.get("plain_extract"):
            findings.append(f"corpus {name} has no plain extract")
        if corpus.get("extract") and not corpus.get("extract_hash_verified"):
            findings.append(f"corpus {name} extract hash not verified")
        if not corpus.get("restore_drill_at"):
            findings.append(f"corpus {name} has no recorded restore drill")
        if corpus.get("stripped_for_space"):
            findings.append(f"corpus {name} stripped data to save space")
        before, after = (
            corpus.get("occurrences_before"),
            corpus.get("occurrences_after_restore"),
        )
        if before is not None and after is not None and after < before:
            findings.append(
                f"corpus {name} lost occurrences on restore: {before}->{after}"
            )
    res = record.get("vector_resolution") or {}
    if res.get("multi_db") and not res.get("tie_break_named"):
        findings.append("multi-DB vector resolution has no named tie-break")
    if res.get("multi_db") and not res.get("deterministic"):
        findings.append("multi-DB vector resolution is not deterministic")
    if record.get("dedupe_dropped_nonidentical"):
        findings.append("dedupe dropped non-byte-identical data")
    return findings


def _self_check() -> None:
    ok = {
        "corpora": [
            {
                "name": "notes",
                "backup": True,
                "plain_extract": True,
                "extract": "cas:abc",
                "extract_hash_verified": True,
                "restore_drill_at": "2026-12-24",
                "occurrences_before": 10,
                "occurrences_after_restore": 10,
            }
        ],
        "vector_resolution": {
            "multi_db": True,
            "tie_break_named": True,
            "deterministic": True,
        },
    }
    assert check(ok) == [], check(ok)
    print("atlas_extract_restore_guard self-check ok")


if __name__ == "__main__":
    _self_check()
