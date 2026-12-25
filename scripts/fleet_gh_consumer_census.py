#!/usr/bin/env python3
"""fleet gh consumer census (#10974, step 2.3 of #9016).

The 2.3 decision -- expose fleet gh provider/rotation as a library crate
other fleet domains link, or close the step because the verb surface is
sufficient -- needs the consumer set named from evidence, not impression.
This census classifies each fleet domain's GitHub access: `verb` (shells to
`fleet gh`), `raw_gh` (shells to plain gh, bypassing rotation), `library`
(links a shared crate), or `none`. A library surface is justified only by
named in-process consumers that cannot use the verb; raw_gh consumers are
rotation leaks to fix regardless of the decision. The decision itself is
sequenced after steps 2.1/2.2: while a predecessor is open the census is
evidence, never a decision.
"""

from __future__ import annotations

ACCESS_KINDS = ("verb", "raw_gh", "library", "none")


def census(consumers: list[dict]) -> dict:
    """Classify consumers; unknown kinds and duplicates are findings."""
    by_kind: dict[str, list[str]] = {k: [] for k in ACCESS_KINDS}
    findings, seen = [], set()
    for c in consumers:
        name, kind = c.get("name"), c.get("access")
        if not name or kind not in ACCESS_KINDS:
            findings.append(f"unclassified:{name or '?'}:{kind or '?'}")
            continue
        if name in seen:
            findings.append(f"duplicate_consumer:{name}")
            continue
        seen.add(name)
        by_kind[kind].append(name)
    return {
        "by_kind": by_kind,
        "findings": findings,
        "rotation_leaks": sorted(by_kind["raw_gh"]),
        "total": len(seen),
    }


def decision_gate(
    predecessors_open: list[str], census_result: dict, in_process_consumers: list[str]
) -> dict:
    """2.3 decision readiness; never decide ahead of 2.1/2.2."""
    if predecessors_open:
        return {
            "decision": "not_yet",
            "blocked_by": predecessors_open,
            "census_total": census_result["total"],
            "rotation_leaks": census_result["rotation_leaks"],
            "reason": "sequenced after steps 2.1/2.2; census is evidence only",
        }
    if census_result["findings"]:
        return {
            "decision": "not_yet",
            "reason": "census has unclassified consumers",
            "findings": census_result["findings"],
        }
    if in_process_consumers:
        return {
            "decision": "build_library",
            "consumer_set": sorted(in_process_consumers),
            "acceptance": "crate exists, >=1 existing domain links it, "
            "no consumer regresses to raw gh",
        }
    return {
        "decision": "close_verb_sufficient",
        "evidence": "no in-process consumer needs the library surface",
        "rotation_leaks": census_result["rotation_leaks"],
    }


def main() -> int:
    c = census(
        [
            {"name": "queue", "access": "verb"},
            {"name": "dispatch", "access": "raw_gh"},
            {"name": "docs", "access": "none"},
        ]
    )
    assert c["rotation_leaks"] == ["dispatch"] and c["total"] == 3
    assert decision_gate(["#10972"], c, [])["decision"] == "not_yet"
    assert decision_gate([], c, [])["decision"] == "close_verb_sufficient"
    assert decision_gate([], c, ["queue"])["decision"] == "build_library"
    bad = census([{"name": "x", "access": "carrier_pigeon"}])
    assert decision_gate([], bad, [])["decision"] == "not_yet"
    print("fleet_gh_consumer_census: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
