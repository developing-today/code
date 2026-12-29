#!/usr/bin/env python3
"""Fail-closed $TMPDIR sweep guard (#1862).

Files under a tmp root were deleted while live repos sat there (HEAD,
config, loose refs lost). A sweep may remove only aged, owner-known,
non-repo scratch: anything containing .git, a HEAD/ref layout, young
files, open handles, or unknown ownership is refused, never guessed.
"""

from __future__ import annotations

from typing import Any, Iterable, Mapping


def assess_sweep_candidate(
    candidate: Mapping[str, Any],
    *,
    tmp_root: str,
    min_age_hours: float = 72.0,
    known_owners: Iterable[str] = (),
) -> dict[str, Any]:
    findings: list[str] = []
    path = str(candidate.get("path") or "")
    root = tmp_root.rstrip("/")
    if not path.startswith(root + "/"):
        findings.append("outside_tmp_root")
    if candidate.get("contains_git_dir") or candidate.get("has_head_or_refs"):
        findings.append("contains_repository_state")
    if candidate.get("open_handles"):
        findings.append("open_handles_present")
    age = candidate.get("age_hours")
    if not isinstance(age, (int, float)) or isinstance(age, bool):
        findings.append("age_unknown")
    elif age < min_age_hours:
        findings.append("younger_than_min_age")
    owner = candidate.get("owner")
    owners = set(known_owners)
    if not owner:
        findings.append("owner_unknown")
    elif owners and owner not in owners:
        findings.append(f"owner_not_known:{owner}")
    if candidate.get("symlink"):
        findings.append("symlink_refused")
    return {
        "status": "ready" if not findings else "blocked",
        "may_delete": not findings,
        "path": path,
        "findings": sorted(set(findings)),
    }


def _self_check() -> None:
    ok = assess_sweep_candidate(
        {"path": "/tmp/opencode/scratch-1", "age_hours": 200, "owner": "user"},
        tmp_root="/tmp/opencode",
        known_owners=["user"],
    )
    assert ok["status"] == "ready", ok
    print("tmp_repo_sweep_guard self-check ok")


if __name__ == "__main__":
    _self_check()
