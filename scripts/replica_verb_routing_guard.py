#!/usr/bin/env python3
"""Fleet-queue replica verb-routing guard (#16874, lane JJ slice).

Pure reference model for the serving half of #8583: when the broker call
for claim/heartbeat/checkpoint fails (database leg down), the verb is
served through the client replica only when route selection picks the
local replica AND the snapshot is fresh; the mode line then honestly
reports db-degraded/local-replica. A stale replica fails closed rather
than claiming blind. Heartbeat/checkpoint act only against a local lease
this client actually holds. Snapshot refresh is triggered only from a
broker-served path holding rich rows. Rust wiring remains on the umbrella.
"""

VERBS = frozenset({"claim", "heartbeat", "checkpoint"})
MAX_SNAPSHOT_AGE_S = 300


class RoutingError(ValueError):
    pass


def route_verb(verb, *, broker_ok, snapshot_age_s=None):
    """Return (route, mode) or raise RoutingError (fail closed)."""
    if verb not in VERBS:
        raise RoutingError(f"unknown verb {verb!r}")
    if broker_ok:
        return "broker", "normal"
    if snapshot_age_s is None:
        raise RoutingError(
            "broker down and no replica snapshot: fail closed")
    if snapshot_age_s > MAX_SNAPSHOT_AGE_S:
        raise RoutingError(
            f"replica snapshot {snapshot_age_s}s old exceeds "
            f"{MAX_SNAPSHOT_AGE_S}s bound: fail closed, do not claim blind")
    return "local_replica", "db-degraded/local-replica"


class LocalLeases:
    """Leases this client holds in its replica."""

    def __init__(self):
        self._held = {}

    def claim(self, task_id, holder):
        if task_id in self._held:
            raise RoutingError(f"task {task_id!r} already locally claimed")
        self._held[task_id] = holder
        return True

    def _require(self, verb, task_id, holder):
        if self._held.get(task_id) != holder:
            raise RoutingError(
                f"{verb} refused: no local lease for {task_id!r} "
                f"held by {holder!r}")

    def heartbeat(self, task_id, holder):
        self._require("heartbeat", task_id, holder)
        return True

    def checkpoint(self, task_id, holder, note):
        self._require("checkpoint", task_id, holder)
        if not note:
            raise RoutingError("checkpoint requires a note")
        return True


def check_snapshot_refresh(*, broker_served, rich_rows):
    """Refresh only from a broker-served path holding the rich view."""
    if not broker_served:
        raise RoutingError(
            "snapshot refresh requires a broker-served path")
    if not rich_rows:
        raise RoutingError(
            "snapshot refresh requires rich /list rows, not a thin view")
    return True


def mode_report(*, routing_landed, route):
    """The replica leg of mode_report stays false until routing lands."""
    return {"replica_leg": bool(routing_landed
                                and route == "local_replica")}


def _self_check():
    assert route_verb("claim", broker_ok=True) == ("broker", "normal")
    route, mode = route_verb("claim", broker_ok=False, snapshot_age_s=10)
    assert route == "local_replica" and "db-degraded" in mode
    leases = LocalLeases()
    leases.claim("t1", "felix")
    assert leases.heartbeat("t1", "felix")
    assert mode_report(routing_landed=False,
                       route="local_replica")["replica_leg"] is False
    print("replica_verb_routing_guard self-check ok")


if __name__ == "__main__":
    _self_check()
