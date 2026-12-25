#!/usr/bin/env python3
"""Idempotency receipt replay-window guard (#9513, lane OE slice).

Pure record validator: validate(record) returns named findings; empty = pass.
A receipt may be replayed only inside its declared window; expiry, clock skew
and tombstone retention are bounded. Umbrella stays open for live wiring.
"""

import sys

MAX_WINDOW_S = 86400
MAX_SKEW_S = 300
MIN_TOMBSTONE_S = 604800


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    window = record.get("window_s")
    if not isinstance(window, (int, float)) or isinstance(window, bool) or window <= 0:
        f.append("window-missing-or-nonpositive")
    elif window > MAX_WINDOW_S:
        f.append("window-over-bound")
    skew = record.get("clock_skew_allowance_s")
    if not isinstance(skew, (int, float)) or isinstance(skew, bool) or skew < 0:
        f.append("skew-allowance-missing")
    elif skew > MAX_SKEW_S:
        f.append("skew-allowance-over-bound")
    tomb = record.get("tombstone_retention_s")
    if not isinstance(tomb, (int, float)) or isinstance(tomb, bool):
        f.append("tombstone-retention-missing")
    elif isinstance(window, (int, float)) and tomb < max(MIN_TOMBSTONE_S, window):
        f.append("tombstone-retention-too-short")
    if record.get("replay_after_expiry") not in ("refuse", "refuse-and-alert"):
        f.append("replay-after-expiry-not-refused")
    if record.get("expiry_basis") not in ("server-clock", "monotonic"):
        f.append("expiry-basis-untrusted")
    if record.get("expired_receipt_lookup") not in ("tombstone-hit", "unknown-key"):
        f.append("expired-lookup-ambiguous")
    return f


GOOD = {
    "window_s": 3600,
    "clock_skew_allowance_s": 60,
    "tombstone_retention_s": 604800,
    "replay_after_expiry": "refuse-and-alert",
    "expiry_basis": "server-clock",
    "expired_receipt_lookup": "tombstone-hit",
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("receipt_replay_window_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
