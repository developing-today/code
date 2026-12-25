#!/usr/bin/env python3
"""Repo-fleet-monitor snapshot staleness guard (#2154, lane OE slice).

Pure record validator: validate(record) returns named findings; empty = pass.
A snapshot presented as current must be fresh, digest-checked, and complete;
partial fetches are never presented as complete.
Umbrella stays open for live wiring.
"""

import sys

MAX_AGE_S = 3600


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    age = record.get("snapshot_age_s")
    if not isinstance(age, (int, float)) or isinstance(age, bool) or age < 0:
        f.append("snapshot-age-unknown")
    elif age > MAX_AGE_S and record.get("presented_as") == "current":
        f.append("stale-snapshot-presented-current")
    if record.get("digest_checked") is not True:
        f.append("digest-not-checked")
    if record.get("digest_match") is False and record.get("mismatch_action") not in (
        "refetch",
        "escalate",
        "refetch-and-escalate",
    ):
        f.append("digest-mismatch-no-action")
    if (
        record.get("fetch_complete") is not True
        and record.get("presented_as") == "complete"
    ):
        f.append("partial-fetch-presented-complete")
    if record.get("clock_source") not in ("server", "monotonic", "ntp-synced"):
        f.append("clock-source-unrecorded")
    pages = record.get("pages_fetched")
    total = record.get("pages_total")
    if (
        isinstance(pages, int)
        and isinstance(total, int)
        and pages < total
        and record.get("fetch_complete") is True
    ):
        f.append("page-count-contradicts-complete")
    if not record.get("snapshot_id"):
        f.append("snapshot-id-missing")
    return f


GOOD = {
    "snapshot_age_s": 120,
    "presented_as": "current",
    "digest_checked": True,
    "digest_match": True,
    "mismatch_action": "refetch-and-escalate",
    "fetch_complete": True,
    "clock_source": "server",
    "pages_fetched": 3,
    "pages_total": 3,
    "snapshot_id": "snap-1",
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("monitor_snapshot_staleness_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
