#!/usr/bin/env python3
"""Bedside canonical item-graph guard (#9366, BA-W02).

Immutable UUIDs distinct from editable names; containment cycles and
cross-store unauthorized links rejected; split/regroup retains every
member ID and annotation; deleting/archiving a category cannot orphan
items; repeated tag operations dedupe; one placement reorder does not
mutate other views; bulk operations are atomic or explicitly partial;
range edits yield rebased or orphan-marked annotations, never silent
retargeting. Pure stdlib.
"""

from __future__ import annotations


def check_item_graph(items, edges, ops):
    """items: [{id, store, name}]; edges: [{parent, child, authorized}];
    ops: dict with optional split/regroup/category_delete/tags/reorder/
    bulk/annotation_edit records. Sorted findings."""
    findings = []
    ids = [i.get("id") for i in items]
    if len(ids) != len(set(ids)):
        findings.append("duplicate-item-id")
    store = {i.get("id"): i.get("store") for i in items}
    children = {}
    for e in edges:
        children.setdefault(e.get("parent"), []).append(e.get("child"))
        if store.get(e.get("parent")) != store.get(e.get("child")) and not e.get(
            "authorized"
        ):
            findings.append(
                f"cross-store-unauthorized:{e.get('parent')}->{e.get('child')}"
            )
    # cycle detection (iterative DFS)
    WHITE, GRAY, BLACK = 0, 1, 2
    color = {i: WHITE for i in ids}

    def visit(n):
        color[n] = GRAY
        for c in children.get(n, []):
            if c not in color:
                continue
            if color[c] == GRAY:
                findings.append(f"containment-cycle:{c}")
            elif color[c] == WHITE:
                visit(c)
        color[n] = BLACK

    for i in ids:
        if color[i] == WHITE:
            visit(i)
    for key in ("split", "regroup"):
        rec = ops.get(key)
        if rec:
            lost = sorted(
                set(rec.get("members_before", [])) - set(rec.get("members_after", []))
            )
            for m in lost:
                findings.append(f"{key}-lost-member:{m}")
            lost_a = sorted(
                set(rec.get("annotations_before", []))
                - set(rec.get("annotations_after", []))
            )
            for a in lost_a:
                findings.append(f"{key}-lost-annotation:{a}")
    cd = ops.get("category_delete")
    if cd and cd.get("orphaned_items"):
        findings.append("category-delete-orphans-items")
    tags = ops.get("tags", [])
    if len(tags) != len(set(tags)):
        findings.append("duplicate-tags-not-deduped")
    ro = ops.get("reorder")
    if ro and ro.get("other_views_mutated"):
        findings.append("reorder-mutated-other-views")
    bulk = ops.get("bulk")
    if bulk and bulk.get("partial") and not bulk.get("explicit_partial"):
        findings.append("bulk-partial-not-explicit")
    ae = ops.get("annotation_edit")
    if ae and ae.get("outcome") not in ("rebased", "orphan-marked", "unchanged"):
        findings.append(f"annotation-silent-retarget:{ae.get('outcome')}")
    if ops.get("permanent_delete") and not ops.get("admin_confirmed"):
        findings.append("permanent-delete-not-admin-confirmed")
    return sorted(set(findings))


def _self_check():
    items = [{"id": "a", "store": "s"}, {"id": "b", "store": "s"}]
    assert check_item_graph(items, [{"parent": "a", "child": "b"}], {}) == []
    f = check_item_graph(
        items, [{"parent": "a", "child": "b"}, {"parent": "b", "child": "a"}], {}
    )
    assert any(x.startswith("containment-cycle") for x in f)
    print("bedside_item_graph_guard self-check ok")


if __name__ == "__main__":
    _self_check()
