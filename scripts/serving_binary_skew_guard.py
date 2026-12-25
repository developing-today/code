#!/usr/bin/env python3
"""Serving-binary skew guard (#23208, lane OK slice).

Pure record validator: validate(record) returns named findings; empty = pass.
Umbrella stays open for the live remainder.
"""

import sys


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    if not record.get("serving_build") or not record.get("source_build"):
        f.append("build-identity-missing")
    elif (
        record["serving_build"] != record["source_build"]
        and record.get("skew_named") is not True
    ):
        f.append("serving-source-skew-unnamed")
    scale = record.get("priority_scale")
    if scale != "integer-1-999":
        f.append("retired-sparse-priority-allowlist")
    probe = record.get("live_probe_priority")
    if not isinstance(probe, int) or isinstance(probe, bool) or not 1 <= probe <= 999:
        f.append("live-probe-priority-out-of-range")
    if record.get("probe_result") != "claimed":
        f.append("in-range-priority-not-claimable-live")
    if record.get("restart_after_merge") is not True:
        f.append("serving-process-not-restarted-after-merge")
    if record.get("quarantine_reason_current") is not True:
        f.append("stale-quarantine-reason-presented-current")
    return f


GOOD = {
    "serving_build": "abc123",
    "source_build": "abc123",
    "skew_named": True,
    "priority_scale": "integer-1-999",
    "live_probe_priority": 15,
    "probe_result": "claimed",
    "restart_after_merge": True,
    "quarantine_reason_current": True,
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("serving_binary_skew_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
