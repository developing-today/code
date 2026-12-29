#!/usr/bin/env python3
"""Dynamic user-function hot-swap gate (code#5964 slice).

#5964: user code enters a running world as a server-compiled DLL,
hot-swapped without recompiling the world.  This pure core is the
swap decision: pre-compiled user code is never trusted (the server
must have compiled it), an interface-hash mismatch keeps the
previously published version running, swaps happen at tick
boundaries only (in-flight calls finish on the old code), and a
candidate without a crash/time budget is refused rather than
allowed to take the world down.  The Roc DLL path itself stays
with the umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Candidate:
    name: str
    server_compiled: bool
    interface_hash: str
    expected_interface_hash: str
    budget_ms: int | None = None

    def __post_init__(self) -> None:
        if not self.name:
            raise ValueError("candidate needs a name")


def decide(candidate: Candidate, *, at_tick_boundary: bool) -> dict:
    """Return swap / keep-previous / refuse for one candidate."""
    if not candidate.server_compiled:
        return {"decision": "refuse", "reason": "not-server-compiled"}
    if not candidate.interface_hash or (
        candidate.interface_hash != candidate.expected_interface_hash
    ):
        # Mismatch default from #5964: keep running what was
        # already published.
        return {"decision": "keep-previous", "reason": "interface-mismatch"}
    if candidate.budget_ms is None or candidate.budget_ms <= 0:
        return {"decision": "refuse", "reason": "no-isolation-budget"}
    if not at_tick_boundary:
        return {"decision": "keep-previous", "reason": "await-tick-boundary"}
    return {"decision": "swap", "reason": "server-compiled-interface-match"}
