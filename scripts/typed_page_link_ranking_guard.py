#!/usr/bin/env python3
"""typed_page_link_ranking_guard (#19598). C8-R slice: typed page links resolved (not just extracted), link-aware ranking proven, dangling/unresolved named, no graph/planner fork. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class TypedPageLinkRankingGuardSlice:
    name: str
    links_resolved: bool = False
    ranking_uses_links: bool = False
    dangling_named: bool = False
    link_type_allowlist: bool = False
    provenance_kept: bool = False
    no_graph_fork: bool = False
    no_planner_fork: bool = False
    deterministic_ties: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.links_resolved:
            f.append(
                f"{t.name}: typed links must be resolved to targets, not only extracted"
            )
        if not t.ranking_uses_links:
            f.append(f"{t.name}: link-aware ranking effect must be proven")
        if not t.dangling_named:
            f.append(
                f"{t.name}: dangling/unresolved targets must be named, not dropped"
            )
        if not t.link_type_allowlist:
            f.append(f"{t.name}: link types must be allowlisted/typed")
        if not t.provenance_kept:
            f.append(f"{t.name}: link provenance (source page, type) must be kept")
        if not t.no_graph_fork:
            f.append(f"{t.name}: must not fork #9106 graph platform")
        if not t.no_planner_fork:
            f.append(f"{t.name}: must not fork #9092/#5773 planner stages")
        if not t.deterministic_ties:
            f.append(f"{t.name}: ranking ties must break deterministically")
    return f


def _sound():
    return TypedPageLinkRankingGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([TypedPageLinkRankingGuardSlice("s2")])
    print("typed_page_link_ranking_guard self-check OK")


if __name__ == "__main__":
    _self_check()
