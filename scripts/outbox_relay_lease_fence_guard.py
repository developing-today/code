#!/usr/bin/env python3
"""Guard: lease-fenced outbox relay ordering/supersede (#9515)."""

import sys


def validate(rec):
    f = []
    entries = rec.get("entries") or []
    if not entries:
        return ["entries missing"]
    seen_keys, last_seq, last_fence = set(), {}, 0
    for e in entries:
        k = e.get("dedupe_key")
        if not k:
            f.append("entry missing dedupe_key")
        elif k in seen_keys:
            f.append(f"duplicate dedupe_key {k}")
        seen_keys.add(k)
        fence = e.get("fence")
        if not isinstance(fence, int) or fence <= 0:
            f.append("fence token missing/non-positive")
        elif fence < last_fence:
            f.append("fence token regressed (stale lease relayed)")
        else:
            last_fence = max(last_fence, fence)
        if e.get("lease_expired") and e.get("relayed"):
            f.append("expired lease relayed entry")
        agg, seq = e.get("aggregate"), e.get("seq")
        if agg is None or not isinstance(seq, int):
            f.append("aggregate/seq missing")
        else:
            prev = last_seq.get(agg)
            if prev is not None and seq != prev + 1:
                f.append(f"ordering gap/regression on {agg}: {prev} -> {seq}")
            last_seq[agg] = seq
        sup, ver = e.get("supersedes_version"), e.get("version")
        if sup is not None and (not isinstance(ver, int) or ver <= sup):
            f.append("supersede does not advance version")
        if e.get("acked") and not e.get("delivered"):
            f.append("acked before delivery")
        retries = e.get("retries", 0)
        if retries > rec.get("max_retries", 5) and not e.get("dead_lettered"):
            f.append("retries over bound without dead-letter")
    return f


GOOD = {
    "max_retries": 5,
    "entries": [
        {
            "dedupe_key": "a1",
            "fence": 3,
            "aggregate": "x",
            "seq": 1,
            "version": 2,
            "supersedes_version": 1,
            "delivered": True,
            "acked": True,
            "retries": 1,
        },
        {
            "dedupe_key": "a2",
            "fence": 3,
            "aggregate": "x",
            "seq": 2,
            "version": 1,
            "delivered": True,
            "acked": False,
            "retries": 0,
        },
    ],
}

if __name__ == "__main__":
    assert validate(GOOD) == [], validate(GOOD)
    print("outbox_relay_lease_fence_guard self-check OK")
