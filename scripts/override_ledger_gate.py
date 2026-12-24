#!/usr/bin/env python3
"""Home Manager override no-silent-revert gate (code#18342, U4).

Pure policy core: the rebuild path supplies open ledger entries and
what the candidate generation expresses; this decides switch / hold /
close / escalate. A switch must never silently undo a live fix.
"""
from __future__ import annotations

from dataclasses import dataclass

ESCALATE_AFTER_CYCLES = 3
REQUIRED = ("entry_id", "target", "reason", "issue", "probe")


@dataclass(frozen=True)
class Entry:
    entry_id: str
    target: str          # unit/package/config path the override changes
    reason: str
    issue: str
    probe: str           # command/name proving the override is live
    cycles_open: int = 0
    represented_on_main: bool = False
    reapplied_by_candidate: bool = False


def validate(e: Entry) -> list[str]:
    errs = [f"{f} required" for f in REQUIRED if not getattr(e, f)]
    if e.cycles_open < 0:
        errs.append("cycles_open must be >= 0")
    return errs


def pre_switch(entries: list[Entry],
               candidate_targets: set[str]) -> tuple[str, list[str]]:
    """Return (switch|hold, reasons). Malformed entries fail closed.

    A candidate that does not express an open override's target would
    remove the live fix: hold unless the fix is represented on main
    (candidate expresses it) or the switch reapplies it.
    """
    reasons: list[str] = []
    for e in entries:
        errs = validate(e)
        if errs:
            reasons.append(f"{e.entry_id or '?'}: malformed entry "
                           f"({'; '.join(errs)}); fail closed")
            continue
        expressed = (e.target in candidate_targets
                     or e.represented_on_main
                     or e.reapplied_by_candidate)
        if not expressed:
            reasons.append(
                f"{e.entry_id}: candidate would silently revert "
                f"{e.target} ({e.reason}, {e.issue}); hold switch")
    return ("hold" if reasons else "switch"), reasons


def post_switch(entries: list[Entry],
                probe_results: dict[str, bool]) -> dict[str, str]:
    """Per entry: close (probe proves flake expresses it), keep, or
    escalate (still open after three rebuild cycles). A missing probe
    result never closes an entry."""
    out: dict[str, str] = {}
    for e in entries:
        if validate(e):
            out[e.entry_id or "?"] = "escalate: malformed entry"
        elif probe_results.get(e.entry_id) is True:
            out[e.entry_id] = "close: probe proves override absorbed"
        elif e.cycles_open + 1 >= ESCALATE_AFTER_CYCLES:
            out[e.entry_id] = (f"escalate: open {e.cycles_open + 1} "
                               f"rebuild cycles without rectification")
        else:
            out[e.entry_id] = "keep: probe did not prove absorption"
    return out


def _self_check() -> None:
    e = Entry("o1", "unit:foo", "live fix", "#1", "probe-foo")
    assert pre_switch([e], set())[0] == "hold"
    assert pre_switch([e], {"unit:foo"})[0] == "switch"
    assert post_switch([e], {"o1": True})["o1"].startswith("close")
    print("override_ledger_gate self-check ok")


if __name__ == "__main__":
    _self_check()
