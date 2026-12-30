#!/usr/bin/env python3
"""Two-plane ECS execution policy core (#21542).

Authoritative simulation (20-60 Hz fixed timestep) is decoupled
from synchronous disk/graph writes: the tick plane never waits on
storage, only batched causal boundary events persist via
group-commit, and dirty-chunk snapshots are copy-on-write async.
Interest/replication tiers (60/10/1 Hz) landed earlier in
PR #26392; this core covers the plane separation and its
backpressure rules. Under pressure, non-causal work sheds first;
causal events are never shed — admission pauses instead.
"""

from __future__ import annotations

TICK_HZ_RANGE = (20, 60)
REPLICATION_TIERS_HZ = (60, 10, 1)
# Only these cross to the persistence plane synchronously (batched).
CAUSAL_KINDS = (
    "intent-committed",
    "zone-handoff",
    "session-join",
    "session-leave",
    "cap-grant",
    "cap-revoke",
)
# Everything else is derived/async and may shed under pressure.
DERIVED_KINDS = ("telemetry", "interest-update", "snapshot-hint", "presence", "metrics")


class PlaneError(ValueError):
    pass


def validate_tick_plan(tick_hz, tiers):
    lo, hi = TICK_HZ_RANGE
    if not isinstance(tick_hz, (int, float)) or not lo <= tick_hz <= hi:
        raise PlaneError(f"authoritative tick {tick_hz!r} Hz outside {lo}-{hi} Hz")
    tiers = tuple(tiers)
    if not tiers or any(t not in REPLICATION_TIERS_HZ for t in tiers):
        raise PlaneError(f"replication tiers must come from {REPLICATION_TIERS_HZ}")
    if max(tiers) > tick_hz and tick_hz < 60:
        raise PlaneError("replication tier faster than the tick that produces it")
    return {
        "tick_hz": tick_hz,
        "tiers_hz": list(tiers),
        "tick_budget_ms": round(1000.0 / tick_hz, 3),
    }


def classify_event(kind):
    if kind in CAUSAL_KINDS:
        return "causal"
    if kind in DERIVED_KINDS:
        return "derived"
    raise PlaneError(
        f"unknown event kind {kind!r}; unclassified events never reach either plane"
    )


def persistence_decision(kind, per_intent_fsync=False):
    """How an event persists. Per-intent fsync on the tick plane is
    the exact coupling this design removes, so it always refuses."""
    if per_intent_fsync:
        raise PlaneError(
            "per-intent fsync on the tick plane refused; "
            "batch causal boundary events instead"
        )
    if classify_event(kind) == "causal":
        return {
            "plane": "persistence",
            "mode": "group-commit-batch",
            "blocks_tick": False,
            "ack": "after-commit",
        }
    return {
        "plane": "async",
        "mode": "derived-recompute",
        "blocks_tick": False,
        "ack": "none",
    }


class GroupCommitBatch:
    """Causal boundary events batch behind one commit; ack only
    after the commit lands, a failed commit fails the whole batch."""

    def __init__(self, max_events, window_ms):
        if max_events <= 0 or window_ms <= 0:
            raise PlaneError("batch bounds must be positive")
        self.max_events = max_events
        self.window_ms = window_ms
        self.pending = []
        self.generation = 0

    def add(self, kind, payload_id):
        if classify_event(kind) != "causal":
            raise PlaneError(
                f"{kind!r} is derived; it does not enter the group-commit batch"
            )
        if not payload_id:
            raise PlaneError("payload_id required")
        self.pending.append((kind, payload_id))
        return {
            "flush_due": len(self.pending) >= self.max_events,
            "pending": len(self.pending),
        }

    def commit(self, commit_ok):
        batch, self.pending = self.pending, []
        if not commit_ok:
            return {
                "acked": [],
                "failed": [p for _, p in batch],
                "generation": self.generation,
            }
        self.generation += 1
        return {
            "acked": [p for _, p in batch],
            "failed": [],
            "generation": self.generation,
        }


def snapshot_plan(dirty_chunks, generation, last_generation):
    """Copy-on-write dirty-chunk snapshot: async, generation must
    advance monotonically, tick never waits for the write."""
    if generation <= last_generation:
        raise PlaneError("snapshot generation must advance")
    chunks = sorted(set(dirty_chunks))
    return {
        "chunks": chunks,
        "generation": generation,
        "mode": "copy-on-write-async",
        "blocks_tick": False,
    }


def backpressure(queue_depth, bound):
    """Over bound: shed derived first; if causal work alone exceeds
    the bound, pause admission — causal events are never shed."""
    if bound <= 0:
        raise PlaneError("bound must be positive")
    causal = queue_depth.get("causal", 0)
    derived = queue_depth.get("derived", 0)
    if causal + derived <= bound:
        return {"action": "admit", "shed_derived": 0}
    shed = min(derived, causal + derived - bound)
    if causal > bound:
        return {
            "action": "pause-admission",
            "shed_derived": shed,
            "reason": "causal backlog alone exceeds bound; "
            "causal events are never shed",
        }
    return {"action": "shed-derived", "shed_derived": shed}


def handoff_authority(old_host, new_host, committed):
    """Zone/instance handoff: old authority is preserved until the
    handoff commits; there is never a dual-authority window."""
    if not old_host or not new_host or old_host == new_host:
        raise PlaneError("handoff needs two distinct hosts")
    return {
        "authority": new_host if committed else old_host,
        "dual_authority": False,
        "state": "committed" if committed else "old-authority-held",
    }


def _self_check():
    assert validate_tick_plan(60, (60, 10, 1))["tick_budget_ms"] > 0
    b = GroupCommitBatch(2, 50)
    b.add("intent-committed", "e1")
    assert b.add("zone-handoff", "e2")["flush_due"]
    assert b.commit(True)["acked"] == ["e1", "e2"]
    print("two_plane_ecs_policy self-check ok")


if __name__ == "__main__":
    _self_check()
