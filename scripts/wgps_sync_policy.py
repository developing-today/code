#!/usr/bin/env python3
"""WGPS confidential sync + CapTP pipelining policy (#21531).

Pure policy above the landed PIO/RBSR core: Private Interest
Overlap announcements reveal the overlap and nothing else (a
non-overlapping interest is indistinguishable from an absent one),
range-based reconciliation is chosen only past the LogSync
crossover, reconciliation rounds are bounded, and CapTP promise
pipelining caps outstanding promises and refuses resolution
cycles instead of deadlocking the session stream.
"""
from __future__ import annotations

import hashlib

LOGSYNC_CROSSOVER = 0.035
MAX_RBSR_ROUNDS = 32
MAX_OUTSTANDING_PROMISES = 256


class SyncPolicyError(ValueError):
    pass


def _commit(interest):
    return hashlib.sha256(interest.encode()).hexdigest()


def announce_overlap(my_interests, their_commitments):
    """Return only the interests both sides hold.

    Their side sends commitments; we answer with the overlap. An
    interest they do not hold produces no signal at all, so probing
    cannot enumerate our interest set.
    """
    theirs = set(their_commitments)
    return sorted(i for i in my_interests if _commit(i) in theirs)


def choose_reconciliation(changed, total):
    """RBSR past the 3.5% LogSync crossover, plain log sync below
    it; an empty set reconciles trivially either way."""
    if total < 0 or changed < 0 or changed > total:
        raise SyncPolicyError("changed must be within total")
    if total == 0:
        return "none"
    return "rbsr" if changed / total > LOGSYNC_CROSSOVER else "logsync"


def rbsr_round(round_number, ranges):
    if round_number > MAX_RBSR_ROUNDS:
        raise SyncPolicyError("reconciliation round bound exceeded; "
                              "fall back to log sync")
    if not ranges:
        return {"done": True, "ranges": []}
    for lo, hi in ranges:
        if lo > hi:
            raise SyncPolicyError("inverted reconciliation range")
    return {"done": False, "ranges": list(ranges)}


class PromisePipeline:
    """CapTP promise pipelining with an outstanding cap and cycle
    refusal: a promise may be used before it resolves, but a
    resolution graph with a cycle is refused, never awaited."""

    def __init__(self):
        self._waiting = {}  # promise -> set of promises it waits on

    def declare(self, promise, waits_on=()):
        if promise in self._waiting:
            raise SyncPolicyError(f"duplicate promise {promise!r}")
        if len(self._waiting) >= MAX_OUTSTANDING_PROMISES:
            raise SyncPolicyError("outstanding promise cap reached")
        self._waiting[promise] = set(waits_on)
        if self._reaches(promise, promise):
            del self._waiting[promise]
            raise SyncPolicyError("promise resolution cycle refused")
        return promise

    def _reaches(self, start, target):
        stack, seen = list(self._waiting.get(start, ())), set()
        while stack:
            node = stack.pop()
            if node == target:
                return True
            if node in seen:
                continue
            seen.add(node)
            stack.extend(self._waiting.get(node, ()))
        return False

    def resolve(self, promise):
        if promise not in self._waiting:
            raise SyncPolicyError(f"unknown promise {promise!r}")
        del self._waiting[promise]
        for waits in self._waiting.values():
            waits.discard(promise)


def self_check():
    overlap = announce_overlap(["a", "b"], [_commit("b"), _commit("z")])
    assert overlap == ["b"]
    assert choose_reconciliation(1, 100) == "logsync"
    assert choose_reconciliation(10, 100) == "rbsr"
    pipe = PromisePipeline()
    pipe.declare("p1")
    pipe.declare("p2", waits_on=["p1"])
    try:
        pipe.declare("p1b", waits_on=["p2"])
        pipe._waiting["p1"] = {"p1b"}
        pipe.declare("p3", waits_on=["p1"])
        # p3 -> p1 -> p1b -> p2 -> p1 forms no cycle through p3;
        # a direct self-wait must refuse:
        pipe.declare("p4", waits_on=["p4"])
    except SyncPolicyError:
        pass
    else:
        raise AssertionError("self-wait cycle admitted")
    print("wgps_sync_policy self-check ok")


if __name__ == "__main__":
    self_check()
