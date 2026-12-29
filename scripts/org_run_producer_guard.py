#!/usr/bin/env python3
"""org-run dispatch attribution guard (#30376).

The generic org-run dispatch runner executes a caller-supplied command.
Run 51603561843 (and recurrence 51655553112) dispatched an empty command
with the producer unset, so the failure could not be attributed to the
dispatching lane and the empty command reached the runner. Lane KM made
fleet placement send producer=fleet-queue-placement and refuse empty
commands; this guard pins the dispatch-record contract every producer
must satisfy before any network call.
"""

import re
import sys

PRODUCER_RE = re.compile(r"^[a-z0-9][a-z0-9-]{2,63}$")
RESERVED_PRODUCERS = {"unknown", "anonymous", "none", "unset", "default"}


def findings(record):
    """Return contract violations for one org-run dispatch record."""
    out = []
    if not isinstance(record, dict):
        return ["dispatch record is not an object"]
    producer = record.get("producer")
    if not isinstance(producer, str) or not producer.strip():
        out.append("producer is unset: dispatch is unattributable")
    elif producer.strip().lower() in RESERVED_PRODUCERS:
        out.append(f"producer {producer!r} is a reserved placeholder, not an identity")
    elif not PRODUCER_RE.match(producer.strip()):
        out.append(f"producer {producer!r} is not a stable lowercase slug")
    command = record.get("command")
    if not isinstance(command, str) or not command.strip():
        out.append("command is empty: refuse before dispatch, never reach the runner")
    for field in ("repo", "ref"):
        value = record.get(field)
        if not isinstance(value, str) or not value.strip():
            out.append(f"{field} is unset: dispatch target is ambiguous")
    run_name = record.get("run_name")
    if isinstance(producer, str) and producer.strip() and isinstance(run_name, str):
        if producer.strip() not in run_name:
            out.append(
                "run_name does not carry the producer: failure cannot be routed back"
            )
    if record.get("dispatched") is True and out:
        out.append("record was dispatched despite contract violations")
    return out


GOOD = {
    "producer": "fleet-queue-placement",
    "command": "cargo test -p fleet-queue",
    "repo": "developing-today/code",
    "ref": "main",
    "run_name": "org-run fleet-queue-placement",
    "dispatched": True,
}


def self_check():
    assert findings(GOOD) == []
    assert findings({**GOOD, "producer": ""})
    assert findings({**GOOD, "command": "  \n\t "})
    assert findings({**GOOD, "producer": "unknown"})
    print("org_run_producer_guard self-check PASS")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
