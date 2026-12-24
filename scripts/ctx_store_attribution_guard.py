#!/usr/bin/env python3
"""Context store attribution guard (#14191, #10357 5/5).

Secrets lookups, KV reads/writes and broker trips log the
context id as the single join key across broker trip logs,
job spools and the atlas session corpus.  Constraints: zero
model effort, cheap on the hot path, ids only (no secrets in
context — it is logged widely), absence representable.
Pure decision core; live wiring stays with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass

STORE_KINDS = ("secrets", "kv", "broker-trip", "queue",
               "atlas")
JOIN_LEGS = ("secrets", "queue", "atlas")


@dataclass(frozen=True)
class StoreLogRow:
    row_id: str
    store_kind: str
    context_id: str = "ctx-1"
    absence_explicit: bool = False
    secret_material: bool = False
    model_involved: bool = False
    hot_path_cheap: bool = True


def validate(rows) -> list:
    findings = []
    for r in rows:
        if r.store_kind not in STORE_KINDS:
            findings.append(
                f"{r.row_id}: unknown store kind "
                f"{r.store_kind!r}")
        if not r.context_id.strip() \
                and not r.absence_explicit:
            findings.append(
                f"{r.row_id}: missing context id must be "
                f"represented explicitly, not silently "
                f"absent")
        if r.secret_material:
            findings.append(
                f"{r.row_id}: context carries ids only, "
                f"never secret material")
        if r.model_involved:
            findings.append(
                f"{r.row_id}: attribution is zero model "
                f"effort")
        if not r.hot_path_cheap:
            findings.append(
                f"{r.row_id}: context logging must stay "
                f"cheap on the hot path")
    return findings


def validate_join(rows) -> list:
    """One context id joins secrets + queue + atlas rows."""
    findings = validate(rows)
    by_leg = {}
    for r in rows:
        if r.store_kind in JOIN_LEGS and r.context_id.strip():
            by_leg.setdefault(r.store_kind, set()).add(
                r.context_id)
    for leg in JOIN_LEGS:
        if leg not in by_leg:
            findings.append(
                f"join: no {leg} row carries a context id")
    ids = set()
    for leg_ids in by_leg.values():
        ids |= leg_ids
    if len(ids) > 1:
        findings.append(
            f"join: legs disagree on context id "
            f"{sorted(ids)!r}; one id is the join key")
    return findings


def _self_check() -> None:
    rows = [StoreLogRow("r1", "secrets"),
            StoreLogRow("r2", "queue"),
            StoreLogRow("r3", "atlas")]
    assert validate_join(rows) == []
    assert validate([StoreLogRow(
        "r4", "kv", context_id="")])
    print("ctx_store_attribution_guard self-check OK")


if __name__ == "__main__":
    _self_check()
