#!/usr/bin/env python3
"""Scale & performance hardening policy core (#6281).

Pure policy from the Phase 14 scale topic: a measured limits
inventory (guessed limits are refused), journal compaction /
replay-time budgets, fan-out backpressure with slow-member
isolation, and the graceful-degradation ladder — what a world
sheds first under load, in order, whoever hosts it. Same behavior
on a laptop world and the public server; only budgets differ.
"""
from __future__ import annotations

LIMIT_KINDS = ("entities", "journal-entries", "members", "programs")
# Shed order: cheapest-to-lose first; correctness never sheds.
LADDER = ("presence-detail", "history-depth", "program-fuel",
          "fanout-rate")
NEVER_SHED = ("journal-durability", "membership", "access-control")


class ScaleError(ValueError):
    pass


def limits_inventory(measured):
    """Every limit kind must carry a measured value with its
    harness source; a guessed or missing limit is refused."""
    measured = measured or {}
    missing = [k for k in LIMIT_KINDS if k not in measured]
    if missing:
        raise ScaleError(f"unmeasured limits: {missing}")
    for kind, entry in measured.items():
        if kind not in LIMIT_KINDS:
            raise ScaleError(f"unknown limit kind {kind!r}")
        if not isinstance(entry, dict) or not entry.get("source"):
            raise ScaleError(f"{kind} limit has no measurement source")
        if not isinstance(entry.get("value"), int) or entry["value"] <= 0:
            raise ScaleError(f"{kind} limit must be a positive int")
    return {k: measured[k]["value"] for k in LIMIT_KINDS}


def compaction_due(journal_entries, snapshot_at, replay_budget_ms,
                   ms_per_entry):
    """Compact when replaying the tail past the snapshot would
    exceed the cold-start budget."""
    if min(journal_entries, snapshot_at) < 0 or snapshot_at > journal_entries:
        raise ScaleError("snapshot cannot be ahead of the journal")
    if replay_budget_ms <= 0 or ms_per_entry <= 0:
        raise ScaleError("budgets must be positive")
    tail = journal_entries - snapshot_at
    replay_ms = tail * ms_per_entry
    return {"due": replay_ms > replay_budget_ms, "tail": tail,
            "replay_ms": replay_ms}


def fanout_plan(member_lags_ms, budget_ms):
    """Slow members are isolated (drop to snapshot resync) instead
    of backpressuring the whole world."""
    if budget_ms <= 0:
        raise ScaleError("budget must be positive")
    live, isolated = [], []
    for member, lag in sorted((member_lags_ms or {}).items()):
        if lag < 0:
            raise ScaleError("lag cannot be negative")
        (isolated if lag > budget_ms else live).append(member)
    return {"live": live, "isolated": isolated,
            "resync": "snapshot" if isolated else None}


def degrade(load_ratio):
    """Which ladder rungs are shed at a load ratio. Above 1.0 the
    ladder sheds in order; NEVER_SHED is not on the ladder."""
    if load_ratio < 0:
        raise ScaleError("load ratio cannot be negative")
    if load_ratio <= 1.0:
        shed = []
    elif load_ratio <= 1.5:
        shed = list(LADDER[:1])
    elif load_ratio <= 2.5:
        shed = list(LADDER[:2])
    elif load_ratio <= 4.0:
        shed = list(LADDER[:3])
    else:
        shed = list(LADDER)
    assert not set(shed) & set(NEVER_SHED)
    return {"shed": shed, "kept": [r for r in LADDER if r not in shed]}


def _self_check():
    inv = {k: {"value": 100, "source": "harness #539"}
           for k in LIMIT_KINDS}
    assert limits_inventory(inv)["members"] == 100
    assert compaction_due(10000, 0, 1000, 1)["due"]
    assert fanout_plan({"a": 10, "b": 9999}, 100)["isolated"] == ["b"]
    assert degrade(3.0)["shed"] == list(LADDER[:3])
    print("scale_degradation_policy self-check ok")


if __name__ == "__main__":
    _self_check()
