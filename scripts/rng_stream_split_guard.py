#!/usr/bin/env python3
"""Split-stream guard for the shared seeded RNG (#26099).

Seed entropy was pinned by lane LX; this core judges stream
splitting: each child stream carries a unique id, a seed derived
from the parent (never copied from it or from a sibling), a named
derivation, and a counter that never regresses. Reusing a
(seed, stream) pair across runs replays the same sequence, so it
is named. Pure stdlib; caller supplies parent {"seed": ...} and
streams as dicts with id/seed/derived_from/counter/last_counter.
"""

from __future__ import annotations


def check_streams(parent, streams):
    findings = []
    parent_seed = parent.get("seed")
    if parent_seed is None:
        findings.append("missing-parent-seed")
    ids = {}
    seeds = {}
    for stream in streams:
        sid = stream.get("id")
        if not sid:
            findings.append("missing-stream-id")
            continue
        if sid in ids:
            findings.append(f"duplicate-stream-id:{sid}")
        ids[sid] = stream
        seed = stream.get("seed")
        if seed is None:
            findings.append(f"missing-stream-seed:{sid}")
        else:
            if parent_seed is not None and seed == parent_seed:
                findings.append(f"stream-seed-equals-parent:{sid}")
            if seed in seeds and seeds[seed] != sid:
                findings.append(f"seed-reuse:{seeds[seed]}:{sid}")
            seeds.setdefault(seed, sid)
        derivation = stream.get("derived_from")
        if not derivation:
            findings.append(f"fork-without-derivation:{sid}")
        elif derivation in ("copy", "parent"):
            findings.append(f"derivation-is-copy:{sid}")
        counter = stream.get("counter", 0)
        last = stream.get("last_counter", counter)
        if counter < 0:
            findings.append(f"negative-counter:{sid}:{counter}")
        if counter < last:
            findings.append(f"counter-regression:{sid}:{last}->{counter}")
    return sorted(set(findings))


def _self_check():
    parent = {"seed": 42}
    ok = [
        {
            "id": "deal",
            "seed": 1001,
            "derived_from": "splitmix(parent,deal)",
            "counter": 5,
            "last_counter": 5,
        }
    ]
    assert check_streams(parent, ok) == []
    bad = [
        {
            "id": "deal",
            "seed": 42,
            "derived_from": "copy",
            "counter": 1,
            "last_counter": 9,
        }
    ]
    assert len(check_streams(parent, bad)) == 3
    print("rng_stream_split_guard self-check ok")


if __name__ == "__main__":
    _self_check()
