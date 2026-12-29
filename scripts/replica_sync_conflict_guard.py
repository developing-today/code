#!/usr/bin/env python3
"""Replica sync conflict guard (#16874, lane PG slice).

Verb routing through the client replica: sync_up conflicts must surface,
never silently drop writes; sequence monotonic; replay idempotent;
broker authoritative on divergence; stale replica reads labelled.
Pure validator; umbrella stays open for live wiring.
"""

import sys


def validate(r):
    f = []
    if not isinstance(r, dict):
        return ["record-not-object"]
    seq, last = r.get("seq"), r.get("last_seq")
    if (
        not isinstance(seq, int)
        or isinstance(seq, bool)
        or not isinstance(last, int)
        or seq <= last
    ):
        f.append("seq-not-monotonic")
    if r.get("write_dropped") is not False:
        f.append("write-silently-dropped")
    if r.get("conflict") is True and r.get("conflict_surfaced") is not True:
        f.append("conflict-unsurfaced")
    if r.get("replay_idempotent") is not True:
        f.append("replay-not-idempotent")
    if r.get("diverged") is True and r.get("broker_authoritative") is not True:
        f.append("divergence-not-broker-authoritative")
    if r.get("stale_read") is True and r.get("stale_labelled") is not True:
        f.append("stale-read-unlabelled")
    if r.get("verb") not in ("claim", "complete", "enqueue", "checkpoint", "heartbeat"):
        f.append("verb-unknown")
    if r.get("broker_down") is True and r.get("queued_locally") is not True:
        f.append("broker-down-write-not-queued")
    return f


GOOD = {
    "seq": 42,
    "last_seq": 41,
    "write_dropped": False,
    "conflict": False,
    "conflict_surfaced": True,
    "replay_idempotent": True,
    "diverged": False,
    "broker_authoritative": True,
    "stale_read": False,
    "stale_labelled": True,
    "verb": "claim",
    "broker_down": False,
    "queued_locally": True,
}


def main():
    x = validate(GOOD)
    if x:
        print("FAIL", x)
        return 1
    print("replica_sync_conflict_guard self-check PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
