#!/usr/bin/env python3
"""agents bolt dispatch guard (#28781).

The agents workflow's bolt task re-dispatches while pm-dispatch is down
(#6992). Re-dispatch is only sound when no earlier run is still pending,
the head or the upstream state has changed since the last terminal
failure, and the dispatch records the run id it created — otherwise
passes stack duplicate runs and the track can never tell a fresh failure
from a stale one (runs 51639136609/51650826358 sat pending for hours).
"""

import sys

STALE_PENDING_SECONDS = 6 * 3600


def findings(record):
    """Return dispatch-discipline violations for one bolt re-dispatch."""
    out = []
    if not isinstance(record, dict):
        return ["dispatch record is not an object"]
    if not record.get("task"):
        out.append("bolt task id unset: dispatch is unattributable")
    pending = record.get("pending_run")
    if pending:
        age = record.get("pending_age_seconds")
        if not isinstance(age, (int, float)):
            out.append("pending run age unrecorded: cannot judge staleness")
        elif age <= STALE_PENDING_SECONDS:
            out.append(
                f"run {pending} still pending ({int(age)}s): duplicate dispatch refused"
            )
        elif not record.get("pending_cancelled"):
            out.append(
                f"run {pending} pending past {STALE_PENDING_SECONDS}s and not cancelled: cancel before re-dispatch"
            )
    last = record.get("last_terminal")
    if isinstance(last, dict) and last.get("conclusion") == "failure":
        if record.get("head_sha") == last.get("head_sha") and not record.get(
            "upstream_changed"
        ):
            out.append(
                "same head and upstream unchanged since terminal failure: re-dispatch cannot change the outcome"
            )
    if record.get("dispatched") and not record.get("run_id"):
        out.append("dispatched without recording the created run id")
    return out


GOOD = {
    "task": "bolt",
    "pending_run": None,
    "last_terminal": {"conclusion": "failure", "head_sha": "aaa"},
    "head_sha": "bbb",
    "upstream_changed": False,
    "dispatched": True,
    "run_id": 51652870853,
}


def self_check():
    assert findings(GOOD) == []
    assert findings({**GOOD, "pending_run": 1, "pending_age_seconds": 60})
    assert findings({**GOOD, "head_sha": "aaa"})
    assert findings({**GOOD, "run_id": None})
    print("agents_bolt_dispatch_guard self-check PASS")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
