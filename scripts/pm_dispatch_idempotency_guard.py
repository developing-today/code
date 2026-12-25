#!/usr/bin/env python3
"""pm-dispatch idempotency guard (#6992).

When dispatch 502s, callers retry; without idempotency each retry can
spawn another session for the same task. Every attempt carries a key,
a replay of the same key returns the original session, a key is never
reused across tasks, and one task never gets two created sessions.
"""

from __future__ import annotations

import sys


def validate_attempts(attempts: list) -> list[str]:
    errors: list[str] = []
    if not attempts:
        errors.append("no dispatch attempts recorded")
    by_key: dict = {}
    created_by_task: dict = {}
    for att in attempts:
        task = att.get("task_id")
        key = (att.get("idempotency_key") or "").strip()
        session = att.get("session_id")
        outcome = att.get("outcome")
        if task is None:
            errors.append("attempt without task_id")
            continue
        if not key:
            errors.append(f"task {task} attempt without idempotency key")
            continue
        prior = by_key.setdefault(key, att)
        if prior is not att:
            if prior.get("task_id") != task:
                errors.append(
                    f"idempotency key {key!r} reused across tasks "
                    f"{prior.get('task_id')} and {task}"
                )
            elif prior.get("session_id") and session and prior["session_id"] != session:
                errors.append(
                    f"replay of key {key!r} returned session {session}, "
                    f"not original {prior['session_id']}"
                )
        if outcome == "created":
            if not session:
                errors.append(f"task {task} created without session_id")
            elif task in created_by_task and created_by_task[task] != session:
                errors.append(
                    f"task {task} got duplicate sessions "
                    f"{created_by_task[task]} and {session}"
                )
            else:
                created_by_task[task] = session
        elif outcome == "failed_before_create":
            if session:
                errors.append(
                    f"task {task} failed_before_create yet has session {session}"
                )
        elif outcome not in ("replayed", "failed_unknown"):
            errors.append(f"task {task} unknown outcome {outcome!r}")
        if outcome == "failed_unknown" and not att.get("reconcile_by_key"):
            errors.append(
                f"task {task} ambiguous failure not reconciled by key before retry"
            )
    return errors


def main() -> int:
    attempts = [
        {
            "task_id": 29433,
            "idempotency_key": "task-29433-v1",
            "session_id": "s1",
            "outcome": "created",
        },
        {
            "task_id": 29433,
            "idempotency_key": "task-29433-v1",
            "session_id": "s1",
            "outcome": "replayed",
        },
    ]
    errs = validate_attempts(attempts)
    print("pm_dispatch_idempotency_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
