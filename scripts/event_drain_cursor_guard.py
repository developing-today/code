#!/usr/bin/env python3
"""Event drain cursor guard (#17077, C2-S2).

Drain runner cursor rules (design D2/D4/D5): each due kind
drains from its cursor drain:<kind> to the high water read at
drain start; the cursor advances forward only, never past
the start high water; a failed drain resumes from the last
fully handled row.  Tasks are deduplicated per item
(gh:<repo>#<n>, ci:<repo>:<run_id>, mention:<comment_id>) so
the drain and the coverage-reconcile importer never create
twin tasks.  Pure decision core; the runner stays with the
umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass

DEDUPE_PREFIXES = ("gh:", "ci:", "mention:")


@dataclass(frozen=True)
class DrainPass:
    pass_id: str
    kind: str = "issue_new"
    cursor_before: int = 100
    high_water_at_start: int = 140
    cursor_after: int = 140
    last_fully_handled: int = 140
    failed: bool = False
    dedupe_keys: tuple = ("gh:developing-today/code#1",)
    triage_via_aggregator_route: bool = True


def validate(passes) -> list:
    findings = []
    for p in passes:
        if p.cursor_after < p.cursor_before:
            findings.append(
                f"{p.pass_id}: cursor drain:{p.kind} advances "
                f"forward only ({p.cursor_before} -> "
                f"{p.cursor_after})"
            )
        if p.cursor_after > p.high_water_at_start:
            findings.append(
                f"{p.pass_id}: cursor never advances past "
                f"the high water read at drain start "
                f"({p.high_water_at_start})"
            )
        if p.failed and p.cursor_after != p.last_fully_handled:
            findings.append(
                f"{p.pass_id}: a failed drain resumes from "
                f"the last fully handled row "
                f"({p.last_fully_handled}), cursor at "
                f"{p.cursor_after}"
            )
        if not p.failed and p.cursor_after < p.high_water_at_start:
            findings.append(
                f"{p.pass_id}: a completed drain reaches the "
                f"start high water ({p.high_water_at_start})"
            )
        seen = set()
        for key in p.dedupe_keys:
            if not key.startswith(DEDUPE_PREFIXES):
                findings.append(
                    f"{p.pass_id}: dedupe key {key!r} must be "
                    f"gh:<repo>#<n>, ci:<repo>:<run_id> or "
                    f"mention:<comment_id>"
                )
            if key in seen:
                findings.append(
                    f"{p.pass_id}: duplicate dedupe key {key!r} would create twin tasks"
                )
            seen.add(key)
        if p.kind == "issue_new" and not p.triage_via_aggregator_route:
            findings.append(
                f"{p.pass_id}: issue_new triage goes through "
                f"the aggregator's existing route"
            )
    return findings


def _self_check() -> None:
    assert validate([DrainPass("p1")]) == []
    assert validate([DrainPass("p2", cursor_after=141)])
    print("event_drain_cursor_guard self-check ok")


if __name__ == "__main__":
    _self_check()
