#!/usr/bin/env python3
"""one merged job, time-based sections, todo allowlists, mcpx rebuild only on new tag.

Bounded guard slice for developing-today/code#8824 (lane PT,
2026-12-24). validate(record) returns named findings; empty means
the record satisfies every invariant stated on the issue.
The umbrella issue stays open for its live remainder.
"""

import sys


def _ok_0(v):
    return v == 1


def _ok_1(v):
    return v == "time"


def _ok_2(v):
    return v is True


def _ok_3(v):
    return v == "new-upstream-tag"


def _ok_4(v):
    return isinstance(v, (int, float)) and v >= 1800


def _ok_5(v):
    return bool(v)


def _ok_6(v):
    return v is True


def _ok_7(v):
    return v is False


def validate(record):
    findings = []
    if not _ok_0(record.get("merged_job_count")):
        findings.append(
            "sandbox-boot-init and nix-mcpx check merged into exactly one job"
        )
    if not _ok_1(record.get("scheduling_basis")):
        findings.append("per-section scheduling is time-based, not a run counter")
    if not _ok_2(record.get("todo_allowlists")):
        findings.append("per-section todo_sources allowlists declared")
    if not _ok_3(record.get("mcpx_rebuild_trigger")):
        findings.append("mcpx rebuilds only on a new upstream tag")
    if not _ok_4(record.get("timeout_seconds")):
        findings.append("merged job timeout at least 1800s")
    if not _ok_5(record.get("living_doc")):
        findings.append("living document recorded")
    if not _ok_6(record.get("verified_working")):
        findings.append("redesign verified working, not merely shipped")
    if not _ok_7(record.get("successor_supersedes")):
        findings.append("no successor design has superseded the tracking record")
    return findings


GOOD = {
    "merged_job_count": 1,
    "scheduling_basis": "time",
    "todo_allowlists": True,
    "mcpx_rebuild_trigger": "new-upstream-tag",
    "timeout_seconds": 1800,
    "living_doc": "doc/living/routine-task-architecture.md",
    "verified_working": True,
    "successor_supersedes": False,
}


def _self_check():
    assert validate(GOOD) == [], validate(GOOD)
    for key in GOOD:
        broken = dict(GOOD)
        broken[key] = None
        assert validate(broken), key
    print("routine_task_architecture_guard: self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
