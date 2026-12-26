#!/usr/bin/env python3
"""Guard for #18437: ID research fan-out evidence discipline.

Distinct from the phase-order slice: a track/aggregation record must
show every claim sourced, candidate issues deduplicated against the
existing pool before filing, aggregation preserving dissent/conflicts
instead of flattening them, book expansion citing the inventory it
expands, build-out drawn only from aggregated candidates, and phase
completion backed by landed evidence, never self-report alone.
"""

from __future__ import annotations


def check(record: dict) -> list[str]:
    findings: list[str] = []
    for claim in record.get("claims", []):
        if not claim.get("sources"):
            findings.append(f"claim {claim.get('id')} has no source")
        if claim.get("source_is_summary_only"):
            findings.append(f"claim {claim.get('id')} sourced only from a summary")
    for cand in record.get("candidate_issues", []):
        if not cand.get("dedupe_checked"):
            findings.append(f"candidate {cand.get('title')} filed without dedupe check")
        if cand.get("duplicate_of") and not cand.get("merged_into_existing"):
            findings.append(
                f"candidate {cand.get('title')} duplicates {cand['duplicate_of']}"
            )
    agg = record.get("aggregation") or {}
    if agg and not agg.get("dissent_preserved"):
        findings.append("aggregation flattens dissent/conflicts")
    if agg and agg.get("unresolved_conflicts") and not agg.get("conflicts_named"):
        findings.append("aggregation hides unresolved conflicts")
    for chapter in record.get("book_expansion", []):
        if not chapter.get("inventory_refs"):
            findings.append(f"book chapter {chapter.get('path')} cites no inventory")
    aggregated = set(agg.get("candidate_ids", []))
    for item in record.get("build_out", []):
        if item.get("candidate_id") not in aggregated:
            findings.append(
                f"build-out {item.get('candidate_id')} not from aggregation"
            )
    for phase in record.get("phases_complete", []):
        if not phase.get("landed_evidence"):
            findings.append(f"phase {phase.get('name')} complete on self-report only")
    return findings


def _self_check() -> None:
    ok = {
        "claims": [{"id": "c1", "sources": ["doc/x.md"]}],
        "candidate_issues": [{"title": "t", "dedupe_checked": True}],
        "aggregation": {"dissent_preserved": True, "candidate_ids": ["k1"]},
        "book_expansion": [{"path": "book/a.md", "inventory_refs": ["inv-1"]}],
        "build_out": [{"candidate_id": "k1"}],
        "phases_complete": [{"name": "phase-0", "landed_evidence": "PR #1"}],
    }
    assert check(ok) == [], check(ok)
    print("research_track_evidence_guard self-check ok")


if __name__ == "__main__":
    _self_check()
