#!/usr/bin/env python3
"""id e2e nightly failure triage guard (#30724).

A nightly failure must be classified (compile/test/infra/flake),
owned, and closed only by a success on a newer head than the
failing run; rerunning the same head without a fix, or closing
on a stale success, is named. Pure core; live fix stays open.
"""

from __future__ import annotations
from dataclasses import dataclass

CLASSES = ("compile", "test", "infra", "flake")


@dataclass(frozen=True)
class NightlyFailure:
    run_id: int
    head_sha: str = ""
    failure_class: str = ""
    owner: str = ""
    track_issue: int = 0
    rerun_same_head: bool = False
    fix_merged: bool = False
    closing_success_head: str = ""
    closing_success_newer: bool = False
    consecutive_failures: int = 1
    escalated: bool = False


def validate(items) -> list:
    f = []
    for n in items:
        p = f"run {n.run_id}:"
        if not n.head_sha.strip():
            f.append(f"{p} failing head SHA required")
        if n.failure_class not in CLASSES:
            f.append(
                f"{p} failure must be classified compile/test/infra/flake, got {n.failure_class!r}"
            )
        if not n.owner.strip():
            f.append(f"{p} failure owner required")
        if n.track_issue <= 0:
            f.append(f"{p} tracking issue required")
        if n.rerun_same_head and not n.fix_merged:
            f.append(f"{p} rerun of same head without a merged fix is not triage")
        if n.closing_success_head and not n.closing_success_newer:
            f.append(
                f"{p} closing success must be on a newer head than the failing run"
            )
        if n.closing_success_head and n.closing_success_head == n.head_sha:
            f.append(
                f"{p} closing success on the failing head does not close the track"
            )
        if n.consecutive_failures >= 3 and not n.escalated:
            f.append(f"{p} >=3 consecutive nightly failures require escalation")
    return f


def _sound():
    return NightlyFailure(
        1, "abc", "compile", "felix", 30724, False, True, "def", True, 1, False
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([NightlyFailure(2)])
    print("id_e2e_nightly_failure_triage_guard self-check OK")


if __name__ == "__main__":
    _self_check()
