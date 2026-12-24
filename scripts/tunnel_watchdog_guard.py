#!/usr/bin/env python3
"""Tunnel-edge watchdog guard (code#26532).

An edge outage longer than the threshold must either auto-restart to
recovery or page naming the failing layer. A /ready that stays 200
while the edge cannot route is a blind probe, not health.
Pure policy core over probe samples.
"""
from __future__ import annotations

from dataclasses import dataclass

THRESHOLD_S = 900  # ~15 minutes
RESTART_GRACE_S = 300


@dataclass(frozen=True)
class Sample:
    ts: int
    edge_ok: bool
    origin_ok: bool
    ready_ok: bool


def failing_layer(s: Sample) -> str | None:
    if s.edge_ok:
        return None
    if not s.origin_ok:
        return "origin"
    if s.ready_ok:
        return "probe-blind"  # ready lies while edge cannot route
    return "edge"


def evaluate(
    samples: list[Sample],
    *,
    watchdog_heartbeat_ts: int | None = None,
    restart_attempted_ts: int | None = None,
    threshold_s: int = THRESHOLD_S,
) -> tuple[str, str]:
    """Return (action, reason): ok | restart | page."""
    if not samples:
        return "page", "no probe samples: watchdog evidence missing"
    now = samples[-1].ts
    if watchdog_heartbeat_ts is not None and now - watchdog_heartbeat_ts > threshold_s:
        return "page", (
            f"watchdog-down: heartbeat {now - watchdog_heartbeat_ts}s old "
            f"(> {threshold_s}s)"
        )
    # Current outage start: walk back while edge is failing.
    if samples[-1].edge_ok:
        return "ok", "edge routing"
    start = samples[-1].ts
    for s in reversed(samples):
        if s.edge_ok:
            break
        start = s.ts
    outage = now - start
    layer = failing_layer(samples[-1])
    if outage <= threshold_s:
        return "ok", f"edge outage {outage}s within {threshold_s}s threshold"
    if restart_attempted_ts is None or restart_attempted_ts < start:
        return "restart", f"edge outage {outage}s, layer={layer}: restart tunnel"
    if now - restart_attempted_ts <= RESTART_GRACE_S:
        return "ok", f"restart in progress ({now - restart_attempted_ts}s ago)"
    return "page", (
        f"tunnel-edge outage {outage}s persists after restart; "
        f"failing layer: {layer}"
    )


def _self_check() -> None:
    bad = [Sample(0, False, True, True), Sample(1000, False, True, True)]
    assert evaluate(bad)[0] == "restart"
    assert evaluate(bad, restart_attempted_ts=100)[0] == "page"
    assert evaluate([Sample(0, True, True, True)])[0] == "ok"
    print("tunnel_watchdog_guard self-check ok")


if __name__ == "__main__":
    _self_check()
