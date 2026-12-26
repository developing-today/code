#!/usr/bin/env python3
"""midway_settlement_ledger_guard (#23600). Settlement/logistics slice: one resource ledger per world, conservation across save/replay, priority ties deterministic, isolated rooms unreachable, catalogue + web/stdio adapters. Pure decision core; game wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class MidwaySettlementLedgerSlice:
    name: str
    single_ledger: bool = False
    conservation_proven: bool = False
    replay_clock_tested: bool = False
    priority_ties_deterministic: bool = False
    isolated_room_unreachable: bool = False
    catalogue_row: bool = False
    web_adapter: bool = False
    stdio_adapter: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.single_ledger:
            f.append(f"{t.name}: exactly one resource ledger per world")
        if not t.conservation_proven:
            f.append(
                f"{t.name}: resource conservation across gates/save must be proven"
            )
        if not t.replay_clock_tested:
            f.append(f"{t.name}: clock+work-order replay across save required")
        if not t.priority_ties_deterministic:
            f.append(f"{t.name}: priority ties must resolve deterministically")
        if not t.isolated_room_unreachable:
            f.append(f"{t.name}: workers must not reach isolated rooms")
        if not t.catalogue_row:
            f.append(f"{t.name}: catalogue row required")
        if not t.web_adapter:
            f.append(f"{t.name}: web adapter required")
        if not t.stdio_adapter:
            f.append(f"{t.name}: stdio adapter required")
    return f


def _sound():
    return MidwaySettlementLedgerSlice(
        "g1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([MidwaySettlementLedgerSlice("g2")])
    print("midway_settlement_ledger_guard self-check OK")


if __name__ == "__main__":
    _self_check()
