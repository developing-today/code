#!/usr/bin/env python3
"""World retention / shallow-compaction guard (#22852).

One World Retention policy unifies Cambria lens depth bounds and
CRDT causal-frontier shallow compaction, with a content-defined-
chunked packfile layer for recurring incremental backup. Portable
IDBUNDLE/2 / BagIt exports are preserved, compaction never drops
the causal frontier, and a restore claim needs restore evidence.
Pure core; the spec and live backup wiring stay with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

EXPORTS = ("IDBUNDLE/2", "BagIt")


@dataclass(frozen=True)
class Policy:
    name: str
    unified_policy: bool = True
    lens_depth_bounded: bool = True
    causal_frontier_kept: bool = True
    shallow_snapshot: bool = True
    cdc_chunking: bool = True
    packfile_dedup: bool = True
    recurring_incremental: bool = True
    exports: tuple = EXPORTS
    restore_evidence: bool = True
    drops_frontier: bool = False


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if not it.unified_policy:
            f.append(f"{p} retention not one unified policy")
        if not it.lens_depth_bounded:
            f.append(f"{p} Cambria lens depth unbounded")
        if not it.causal_frontier_kept:
            f.append(f"{p} causal frontier not retained")
        if not it.shallow_snapshot:
            f.append(f"{p} no shallow-snapshot compaction")
        if not it.cdc_chunking:
            f.append(f"{p} backup not content-defined chunked")
        if not it.packfile_dedup:
            f.append(f"{p} packfile layer does not deduplicate")
        if not it.recurring_incremental:
            f.append(f"{p} backup not recurring incremental")
        for e in EXPORTS:
            if e not in it.exports:
                f.append(f"{p} portable export {e} not preserved")
        if not it.restore_evidence:
            f.append(f"{p} restore claim without restore evidence")
        if it.drops_frontier:
            f.append(f"{p} compaction drops causal frontier")
    return f


def _self_check():
    assert validate([Policy("a")]) == []
    assert validate([Policy("a", drops_frontier=True)])
    assert validate([Policy("a", exports=("BagIt",))])
    assert validate([Policy("a", cdc_chunking=False)])
    print("world_retention_compaction_guard self-check OK")


if __name__ == "__main__":
    _self_check()
