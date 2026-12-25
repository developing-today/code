#!/usr/bin/env python3
"""Org-run concurrency guard (#30376).

Dispatched org runs must not pile up or race themselves: every run
declares a concurrency group, one head never runs twice in a group,
parallelism and queue depth stay bounded, deploy runs are never
cancel-in-progress, and a superseded run does not keep running.
"""

from __future__ import annotations

import sys


def validate_runs(
    runs: list, max_parallel_per_group: int = 1, max_queued_per_group: int = 5
) -> list[str]:
    errors: list[str] = []
    seen_ids = set()
    running: dict = {}
    queued: dict = {}
    running_heads: dict = {}
    for run in runs:
        rid = run.get("run_id")
        if rid in seen_ids:
            errors.append(f"duplicate run_id {rid}")
        seen_ids.add(rid)
        group = (run.get("concurrency_group") or "").strip()
        if not group:
            errors.append(f"run {rid} without concurrency group")
            continue
        state = run.get("state")
        if state == "running":
            running[group] = running.get(group, 0) + 1
            head_key = (group, run.get("head_sha"))
            if head_key in running_heads:
                errors.append(
                    f"runs {running_heads[head_key]} and {rid} both "
                    f"running head {run.get('head_sha')} in {group!r}"
                )
            running_heads[head_key] = rid
            if run.get("superseded_by"):
                errors.append(
                    f"run {rid} superseded by {run['superseded_by']} still running"
                )
        elif state == "queued":
            queued[group] = queued.get(group, 0) + 1
        elif state not in ("completed", "cancelled"):
            errors.append(f"run {rid} unknown state {state!r}")
        workflow = (run.get("workflow") or "").lower()
        if "deploy" in workflow and run.get("cancel_in_progress"):
            errors.append(f"deploy run {rid} must not cancel-in-progress")
    for group, count in sorted(running.items()):
        if count > max_parallel_per_group:
            errors.append(
                f"group {group!r} has {count} running, over bound "
                f"{max_parallel_per_group}"
            )
    for group, count in sorted(queued.items()):
        if count > max_queued_per_group:
            errors.append(
                f"group {group!r} has {count} queued, over bound {max_queued_per_group}"
            )
    return errors


def main() -> int:
    runs = [
        {
            "run_id": 1,
            "workflow": "fleet-command",
            "head_sha": "a" * 40,
            "concurrency_group": "fleet-command-code",
            "state": "running",
            "cancel_in_progress": False,
        },
        {
            "run_id": 2,
            "workflow": "fleet-command",
            "head_sha": "b" * 40,
            "concurrency_group": "fleet-command-code",
            "state": "queued",
            "cancel_in_progress": False,
        },
    ]
    errs = validate_runs(runs)
    print("org_run_concurrency_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
