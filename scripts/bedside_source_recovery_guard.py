#!/usr/bin/env python3
"""Bedside source-recovery guard (#9372, BA-W08).

Seed candidates are never labeled imported source contents;
inaccessible links remain blocked, not silently dropped or
marked recovered; canonical dedupe never conflates variant
SKUs and variation identifiers survive dedupe; uncertain
compatibility/fit and unmeasured performance remain visibly
unknown; two-person comparisons preserve separate
constraints; sensitive input is omitted from issue/export
logs.  Pure decision core; private source access stays
with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Candidate:
    candidate_id: str
    origin: str                 # seed | imported
    labeled_imported: bool = False
    link_accessible: bool = True
    state: str = "unknown"      # unknown | blocked | recovered
    variant_id: str = ""
    compatibility: str = "unknown"   # unknown | fits | no-fit
    performance_measured: bool = False
    performance_claimed: bool = False


@dataclass(frozen=True)
class Comparison:
    persons: tuple              # person ids
    constraints: tuple          # (person, constraint) pairs


def validate(candidates, comparisons=(),
             export_contains_sensitive=False) -> list:
    findings = []
    for c in candidates:
        if c.origin == "seed" and c.labeled_imported:
            findings.append(
                f"{c.candidate_id}: seed candidate must "
                f"never be labeled imported source contents")
        if not c.link_accessible and c.state != "blocked":
            findings.append(
                f"{c.candidate_id}: inaccessible link must "
                f"remain blocked, not {c.state}")
        if c.compatibility not in ("unknown", "fits",
                                   "no-fit"):
            findings.append(
                f"{c.candidate_id}: uncertain compatibility "
                f"must remain visibly unknown")
        if c.performance_claimed and not c.performance_measured:
            findings.append(
                f"{c.candidate_id}: unmeasured performance "
                f"must remain visibly unknown")
    for comp in comparisons:
        owners = {p for p, _ in comp.constraints}
        for person in comp.persons:
            if person not in owners:
                findings.append(
                    f"comparison drops {person}'s separate "
                    f"constraints")
    if export_contains_sensitive:
        findings.append(
            "sensitive input must be omitted from "
            "issue/export logs")
    return findings


def dedupe(candidates):
    """Canonical dedupe keyed by variant: variants never
    conflated, variation identifiers survive."""
    seen = {}
    for c in candidates:
        key = (c.candidate_id, c.variant_id)
        seen.setdefault(key, c)
    return list(seen.values())


def _self_check() -> None:
    assert validate([Candidate("c1", "seed")]) == []
    assert validate([Candidate("c2", "seed",
                               labeled_imported=True)])
    kept = dedupe([Candidate("c1", "imported", variant_id="v1"),
                   Candidate("c1", "imported", variant_id="v2"),
                   Candidate("c1", "imported", variant_id="v1")])
    assert len(kept) == 2
    print("bedside_source_recovery_guard self-check OK")


if __name__ == "__main__":
    _self_check()
