#!/usr/bin/env python3
"""Close-authority guard: automation must never close an issue
(code#10136).

Pure policy core encoding the #7610 lessons: a Refs-only mention, a
board-column move, or a missing vendor config default must never
close a GitHub issue. Only an explicit closing keyword from an
authorized actor, with no open sub-issues, may.
"""
from __future__ import annotations

import re
from dataclasses import dataclass

CLOSING = re.compile(
    r"\b(close[sd]?|fix(e[sd])?|resolve[sd]?)\s+#(\d+)", re.I)
AUTHORIZED = {"human", "felix-lane"}  # actors with close authority


@dataclass(frozen=True)
class CloseAttempt:
    issue: int
    actor_kind: str            # human | felix-lane | board-sync | vendor
    trigger: str               # pr-merge | column-move | manual | config
    pr_text: str = ""          # title+body scanned for closing keyword
    open_sub_issues: int = 0
    config_present: bool = True


def decide(a: CloseAttempt) -> tuple[str, str]:
    """Return (allow|refuse, reason)."""
    if not a.config_present:
        return ("refuse", "integration config missing; default must "
                          "be deny, never vendor 'done'")
    if a.trigger == "column-move":
        return ("refuse", "board column move has no close authority")
    if a.actor_kind not in AUTHORIZED:
        return ("refuse", f"actor {a.actor_kind!r} has no close "
                          f"authority")
    if a.open_sub_issues > 0:
        return ("refuse", f"{a.open_sub_issues} sub-issue(s) still "
                          f"open")
    if a.trigger == "pr-merge":
        hits = {int(n) for _, _, n in CLOSING.findall(a.pr_text)}
        if a.issue not in hits:
            return ("refuse", "PR mentions the issue without a "
                              "closing keyword (Refs-only never "
                              "closes)")
    return ("allow", "authorized explicit close")


def claimant_mode(mode_file: str | None) -> tuple[str, str]:
    """A missing claimant mode file must be a loud finding, not a
    silent 'shadow'."""
    if mode_file is None:
        return ("finding", "claimant mode file missing; dispatch "
                           "liveness unknown, do not assume shadow")
    if mode_file.strip() not in ("live", "shadow"):
        return ("finding", f"unknown claimant mode {mode_file!r}")
    return ("ok", mode_file.strip())


def _self_check() -> None:
    refs = CloseAttempt(7610, "vendor", "pr-merge", "Refs #7610")
    assert decide(refs)[0] == "refuse"
    ok = CloseAttempt(7610, "felix-lane", "pr-merge", "Fixes #7610")
    assert decide(ok)[0] == "allow"
    assert claimant_mode(None)[0] == "finding"
    print("close_authority_guard self-check ok")


if __name__ == "__main__":
    _self_check()
