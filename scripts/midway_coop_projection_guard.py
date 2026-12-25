#!/usr/bin/env python3
"""midway_coop_projection_guard (#23604). Cooperative/party slice: private info omitted from shared projections, pass-and-play supported, changed seat tested on rejoin, simultaneous claims single outcome, secret bids published together, catalogue + adapters. Pure decision core; game wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class MidwayCoopProjectionSlice:
    name: str
    private_omitted_from_shared: bool = False
    pass_and_play: bool = False
    seat_change_rejoin_tested: bool = False
    simultaneous_claim_single_outcome: bool = False
    secret_reveal_atomic: bool = False
    disconnect_isolation: bool = False
    catalogue_row: bool = False
    web_adapter: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.private_omitted_from_shared:
            f.append(
                f"{t.name}: private information must be omitted from shared projections"
            )
        if not t.pass_and_play:
            f.append(f"{t.name}: pass-and-play support required where practical")
        if not t.seat_change_rejoin_tested:
            f.append(f"{t.name}: changed seat on rejoin must be tested")
        if not t.simultaneous_claim_single_outcome:
            f.append(f"{t.name}: simultaneous claims must yield one outcome")
        if not t.secret_reveal_atomic:
            f.append(f"{t.name}: secret choices publish together after last lock")
        if not t.disconnect_isolation:
            f.append(f"{t.name}: disconnecting one participant must leave others live")
        if not t.catalogue_row:
            f.append(f"{t.name}: catalogue row required")
        if not t.web_adapter:
            f.append(f"{t.name}: web adapter required")
    return f


def _sound():
    return MidwayCoopProjectionSlice(
        "g1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([MidwayCoopProjectionSlice("g2")])
    print("midway_coop_projection_guard self-check OK")


if __name__ == "__main__":
    _self_check()
