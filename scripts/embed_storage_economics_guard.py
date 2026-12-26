#!/usr/bin/env python3
"""embed_storage_economics_guard (#9098). embed-storage economics: vectors+hash+metadata in Turso, raw content content-addressed, measured saving vs R2 cost and latency, hard cap respected. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class EmbedStorageEconomicsGuardSlice:
    name: str
    vectors_in_turso: bool = False
    raw_content_addressed: bool = False
    fraction_accounted: bool = False
    saving_measured: bool = False
    r2_cost_compared: bool = False
    latency_measured: bool = False
    hard_cap_respected: bool = False
    feeds_program: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.vectors_in_turso:
            f.append(
                f"{t.name}: embeddings, content hash and per-embed metadata stored in Turso"
            )
        if not t.raw_content_addressed:
            f.append(
                f"{t.name}: raw content lives in content-addressed store, not Turso"
            )
        if not t.fraction_accounted:
            f.append(
                f"{t.name}: vector vs raw vs metadata fraction of monolith accounted"
            )
        if not t.saving_measured:
            f.append(f"{t.name}: Turso space saving measured, not argued")
        if not t.r2_cost_compared:
            f.append(f"{t.name}: R2 cost compared against the saving")
        if not t.latency_measured:
            f.append(f"{t.name}: retrieval latency impact measured")
        if not t.hard_cap_respected:
            f.append(
                f"{t.name}: plan respects Turso hard storage cap with overages off"
            )
        if not t.feeds_program:
            f.append(f"{t.name}: results feed the content-addressed plane evaluation")
    return f


def _sound():
    return EmbedStorageEconomicsGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([EmbedStorageEconomicsGuardSlice("s2")])
    print("embed_storage_economics_guard self-check OK")


if __name__ == "__main__":
    _self_check()
