#!/usr/bin/env python3
"""id e2e nightly artifact retention guard (#30724).

A failed nightly is only triageable while its evidence survives:
artifacts must be bound to the exact run and head, retained long
enough to triage, and not expire untriaged. Expired or unbound
artifacts turn a real failure into an anecdote.
"""

from __future__ import annotations

import re
import sys

_HEX = re.compile(r"^[0-9a-f]{7,40}$")


def validate_retention(
    run: dict,
    artifacts: list,
    min_retention_days: int = 7,
    max_retention_days: int = 90,
) -> list[str]:
    errors: list[str] = []
    run_id = run.get("run_id")
    head = run.get("head_sha") or ""
    if not isinstance(run_id, int) or run_id <= 0:
        errors.append("run_id must be a positive int")
    if not _HEX.match(head):
        errors.append("head_sha must be 7-40 lowercase hex chars")
    failed = run.get("conclusion") == "failure"
    if failed and not artifacts:
        errors.append("failed nightly retained no artifacts")
    kinds = set()
    names = set()
    for art in artifacts:
        name = art.get("name") or ""
        if not name:
            errors.append("artifact with empty name")
        if name in names:
            errors.append(f"duplicate artifact name {name!r}")
        names.add(name)
        kinds.add(art.get("kind"))
        if art.get("run_id") != run_id:
            errors.append(f"artifact {name!r} not bound to run {run_id}")
        if art.get("head_sha") != head:
            errors.append(f"artifact {name!r} not bound to head {head}")
        days = art.get("retention_days")
        if not isinstance(days, int) or days < min_retention_days:
            errors.append(
                f"artifact {name!r} retention {days!r} below "
                f"{min_retention_days}d triage floor"
            )
        elif days > max_retention_days:
            errors.append(
                f"artifact {name!r} retention {days}d over {max_retention_days}d bound"
            )
        left = art.get("days_until_expiry")
        if isinstance(left, (int, float)) and left < 0:
            errors.append(f"artifact {name!r} already expired")
        elif (
            failed
            and not run.get("triaged")
            and isinstance(left, (int, float))
            and left < 2
        ):
            errors.append(f"artifact {name!r} expires in {left}d before triage")
    if failed and artifacts:
        if "log" not in kinds:
            errors.append("failed nightly retained no log artifact")
        if not kinds & {"trace", "screenshot"}:
            errors.append("failed nightly retained no trace/screenshot artifact")
    return errors


def main() -> int:
    run = {
        "run_id": 51609089593,
        "head_sha": "a" * 40,
        "conclusion": "failure",
        "triaged": True,
    }
    arts = [
        {
            "name": "logs",
            "kind": "log",
            "run_id": 51609089593,
            "head_sha": "a" * 40,
            "retention_days": 14,
            "days_until_expiry": 13,
        },
        {
            "name": "trace",
            "kind": "trace",
            "run_id": 51609089593,
            "head_sha": "a" * 40,
            "retention_days": 14,
            "days_until_expiry": 13,
        },
    ]
    errs = validate_retention(run, arts)
    print("id_e2e_nightly_artifact_retention_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
