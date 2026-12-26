#!/usr/bin/env python3
"""Atlas tenant store placement guard (#9135).

Placement recommendation must compare in-D1 against SQLite files
synced to S3/R2 (and Turso) on consistency, cost, latency, and
operational burden with evidence, state a chosen default plus the
conditions that would change it, evaluate existing sync tooling
before building any, and cross-link the benchmark work (#9133)
and parent epic (#9109). Open questions are recorded, never
silently settled.
"""

AXES = ("consistency", "cost", "latency", "operational_burden")
PLACEMENTS = ("in-d1", "sqlite-file-synced", "turso")


def evaluate(snap):
    f = []
    compared = snap.get("compared_placements") or []
    for p in PLACEMENTS:
        if p not in compared:
            f.append("placement-not-compared:" + p)
    axes = snap.get("axes_covered") or []
    for a in AXES:
        if a not in axes:
            f.append("axis-not-covered:" + a)
    if not snap.get("evidence_backed"):
        f.append("comparison-without-evidence")
    if snap.get("default_placement") not in PLACEMENTS:
        f.append("no-chosen-default-placement")
    if not snap.get("change_conditions_recorded"):
        f.append("change-conditions-not-recorded")
    if snap.get("building_sync_tooling") and not snap.get(
        "existing_sync_tooling_evaluated"
    ):
        f.append("building-sync-before-evaluating-existing")
    if not snap.get("cross_linked_benchmark_9133"):
        f.append("not-cross-linked-9133")
    if not snap.get("cross_linked_parent_9109"):
        f.append("not-cross-linked-parent-9109")
    if snap.get("open_questions_silently_settled"):
        f.append("open-questions-silently-settled")
    return f


def _self_check():
    ok = {
        "compared_placements": list(PLACEMENTS),
        "axes_covered": list(AXES),
        "evidence_backed": True,
        "default_placement": "in-d1",
        "change_conditions_recorded": True,
        "building_sync_tooling": False,
        "existing_sync_tooling_evaluated": True,
        "cross_linked_benchmark_9133": True,
        "cross_linked_parent_9109": True,
        "open_questions_silently_settled": False,
    }
    assert evaluate(ok) == []
    assert "no-chosen-default-placement" in evaluate(dict(ok, default_placement=None))
    print("atlas_tenant_store_placement_guard self-check OK")


if __name__ == "__main__":
    _self_check()
