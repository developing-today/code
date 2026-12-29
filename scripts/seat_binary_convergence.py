#!/usr/bin/env python3
"""Seat binary safe-window convergence core (#18344 slice).

Decides, per pinned binary (fleet, tailscale/tailscaled, bws, op,
restic), whether to fetch, defer, swap or retain. Invariants: a
checksum/health failure leaves the running binary in place; swaps
happen only at a safe restart window; the secrets broker is never
restarted during a refresh (its replacement queues as pending);
the prior binary is retained until post-swap health passes.
Init-ensure wiring stays on #18344 (blocked by U3 #18340).
"""

from __future__ import annotations
from dataclasses import dataclass

PINNED = ("fleet", "tailscale", "tailscaled", "bws", "op", "restic")


@dataclass(frozen=True)
class State:
    name: str
    running: str
    pin: str
    checksum_ok: bool | None = None  # None: not fetched yet
    health_ok: bool | None = None  # post-swap health, if attempted
    safe_window: bool = False
    refreshing: bool = False  # secrets-broker refresh in flight


@dataclass(frozen=True)
class Decision:
    action: str  # up-to-date|fetch|pending-swap|swap|retain|deferred-refresh
    retain_prior: bool
    reason: str


def decide(s: State) -> Decision:
    if s.name not in PINNED:
        raise ValueError(f"unpinned binary: {s.name}")
    if s.running == s.pin:
        return Decision("up-to-date", False, "running version matches pin")
    if s.checksum_ok is None:
        return Decision("fetch", True, "behind pin; fetch and verify SHA-256")
    if not s.checksum_ok:
        return Decision(
            "retain", True, "checksum failure: running binary stays in place"
        )
    if s.refreshing:
        return Decision(
            "deferred-refresh",
            True,
            "secrets-broker refresh in progress; never restart "
            "it mid-refresh, queue for next natural restart",
        )
    if not s.safe_window:
        return Decision(
            "pending-swap", True, "verified build pending a safe restart window"
        )
    if s.health_ok is False:
        return Decision(
            "retain", True, "post-swap health failed: prior binary retained"
        )
    if s.health_ok is None:
        return Decision(
            "swap", True, "swap at safe window; retain prior until health passes"
        )
    return Decision("swap", False, "health passed; prior may be dropped")


def census(states: list[State]) -> dict[str, str]:
    """Drift census view: pin/running/pending visible per binary."""
    out = {}
    for s in states:
        d = decide(s)
        out[s.name] = f"running={s.running} pin={s.pin} action={d.action}"
    return out


if __name__ == "__main__":
    assert decide(State("fleet", "1", "1")).action == "up-to-date"
    assert (
        decide(
            State("bws", "1", "2", checksum_ok=True, refreshing=True, safe_window=True)
        ).action
        == "deferred-refresh"
    )
    print("seat_binary_convergence self-check ok")
