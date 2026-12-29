#!/usr/bin/env python3
"""Guard for the ID research fan-out programme (#18437).

Phase PRs reference the programme with Refs, never Closes, until all five
phases are done; the corpus inventory expands in place, never as a parallel
list; each research track yields a sourced document, inventory entries, and
candidate issues.
"""

from __future__ import annotations

PHASES = (0, 1, 2, 3, 4)
TRACKS = tuple("ABCDEFGHI")
CORPUS_SOURCES = ("markdown", "id_code", "open_issues", "closed_issues")


def check_plan(plan: dict) -> list[str]:
    findings: list[str] = []
    done = set(plan.get("phases_done") or ())
    if not done.issubset(PHASES):
        findings.append(f"unknown phases recorded: {sorted(done - set(PHASES))}")
    # Phases complete in order: a later phase done implies earlier ones done.
    for phase in done:
        missing = [p for p in PHASES if p < phase and p not in done]
        if missing:
            findings.append(f"phase {phase} done before phases {missing}")
    if plan.get("pr_closes_programme") and set(PHASES) - done:
        findings.append(
            "phase PR must use Refs, never Closes, until all five phases are done"
        )
    if plan.get("parallel_inventory_list"):
        findings.append(
            "expand the ID book research inventory in place, never start a parallel list"
        )
    sources = set(plan.get("corpus_sources_mined") or ())
    if 0 in done and sources != set(CORPUS_SOURCES):
        findings.append(
            f"phase 0 must mine all corpus sources, missing {sorted(set(CORPUS_SOURCES) - sources)}"
        )
    tracks = plan.get("tracks") or {}
    if 1 in done:
        for track in TRACKS:
            entry = tracks.get(track) or {}
            if not entry.get("sourced_document"):
                findings.append(f"track {track} lacks a sourced research document")
            if not entry.get("inventory_entries"):
                findings.append(f"track {track} lacks inventory entries")
            if not entry.get("candidate_issues"):
                findings.append(f"track {track} lacks candidate issues")
    if plan.get("rejected_ideas_reproposed"):
        findings.append(
            "rejected/deferred ideas from closed issues must not be re-proposed as new"
        )
    return findings


def _self_check() -> None:
    good = {"phases_done": [0], "corpus_sources_mined": list(CORPUS_SOURCES)}
    assert check_plan(good) == [], check_plan(good)
    print("id_research_fanout_guard self-check ok")


if __name__ == "__main__":
    _self_check()
