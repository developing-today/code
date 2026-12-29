#!/usr/bin/env python3
"""Typed dependencies, journal, and field authority model (#9208).

Pure model: typed relationships (blocks / blocked_by / related_to /
parent_of / child_of / duplicates / supersedes). Only hard blockers
affect eligibility and inherit scheduling urgency; advisory edges never
block. Hard-edge cycles are refused at insert; resolved edges are kept
as history, never deleted. Hierarchy (parent/child) stays distinct from
hard dependencies. Field authority: queue title/summary are independent
of the remote issue after initialization (no bidirectional mirroring);
the append-only journal is private, and explicit mirroring happens only
into a delimited managed section under optimistic concurrency.
"""

from __future__ import annotations

from dataclasses import dataclass, field

EDGE_TYPES = (
    "blocks",
    "blocked_by",
    "related_to",
    "parent_of",
    "child_of",
    "duplicates",
    "supersedes",
)
HARD_TYPES = {"blocks", "blocked_by"}
INVERSE = {
    "blocks": "blocked_by",
    "blocked_by": "blocks",
    "parent_of": "child_of",
    "child_of": "parent_of",
    "related_to": "related_to",
    "duplicates": "duplicates",
    "supersedes": "supersedes",
}


class GraphError(Exception):
    pass


@dataclass
class Edge:
    source: str
    kind: str
    target: str
    resolved: bool = False


@dataclass
class DependencyGraph:
    edges: list[Edge] = field(default_factory=list)
    done: set[str] = field(default_factory=set)
    urgency: dict[str, int] = field(default_factory=dict)

    def _hard_blockers(self, item: str) -> set[str]:
        blockers = set()
        for e in self.edges:
            if e.resolved:
                continue
            if e.kind == "blocks" and e.target == item:
                blockers.add(e.source)
            elif e.kind == "blocked_by" and e.source == item:
                blockers.add(e.target)
        return blockers

    def _reaches(self, start: str, goal: str) -> bool:
        seen, stack = set(), [start]
        while stack:
            node = stack.pop()
            if node == goal:
                return True
            if node in seen:
                continue
            seen.add(node)
            stack.extend(self._hard_blockers(node))
        return False

    def add_edge(self, source: str, kind: str, target: str) -> Edge:
        if kind not in EDGE_TYPES:
            raise GraphError(f"unknown edge type {kind!r}")
        if source == target:
            raise GraphError("self-edges are refused")
        for e in self.edges:
            if (e.source, e.kind, e.target) == (
                source,
                kind,
                target,
            ) and not e.resolved:
                raise GraphError("duplicate live edge")
        if kind in HARD_TYPES:
            blocked, blocker = (
                (target, source) if kind == "blocks" else (source, target)
            )
            if self._reaches(blocker, blocked):
                raise GraphError(
                    f"hard edge {source} {kind} {target} would close a cycle"
                )
        edge = Edge(source, kind, target)
        self.edges.append(edge)
        return edge

    def resolve_edge(self, source: str, kind: str, target: str) -> None:
        for e in self.edges:
            if (e.source, e.kind, e.target) == (source, kind, target):
                e.resolved = True  # history preserved, never deleted
                return
        raise GraphError("no such edge")

    def mark_done(self, item: str) -> None:
        self.done.add(item)

    def eligible(self, item: str) -> bool:
        if item in self.done:
            return False
        return all(b in self.done for b in self._hard_blockers(item))

    def effective_urgency(self, item: str) -> int:
        """A hard blocker inherits the urgency of what it blocks."""
        best = self.urgency.get(item, 0)
        seen, stack = set(), [item]
        while stack:
            node = stack.pop()
            if node in seen:
                continue
            seen.add(node)
            best = max(best, self.urgency.get(node, 0))
            for e in self.edges:
                if e.resolved:
                    continue
                if e.kind == "blocks" and e.source == node:
                    stack.append(e.target)
                elif e.kind == "blocked_by" and e.target == node:
                    stack.append(e.source)
        return best

    def children(self, item: str) -> set[str]:
        out = set()
        for e in self.edges:
            if e.resolved:
                continue
            if e.kind == "parent_of" and e.source == item:
                out.add(e.target)
            elif e.kind == "child_of" and e.target == item:
                out.add(e.source)
        return out


@dataclass
class FieldAuthority:
    """Who may write each field; no continuous bidirectional mirroring."""

    queue_title: str
    queue_summary: str
    journal: list[str] = field(default_factory=list)
    managed_section: str = ""
    managed_version: int = 0

    def remote_title_changed(self, _new_title: str) -> None:
        # Deliberately a no-op: after initialization the queue fields are
        # independent of the remote issue title/body.
        return None

    def append_journal(self, entry: str) -> int:
        if not entry.strip():
            raise GraphError("empty journal entries are refused")
        self.journal.append(entry)  # append-only; no edit/delete API
        return len(self.journal)

    def mirror_managed_section(self, text: str, expected_version: int) -> int:
        if expected_version != self.managed_version:
            raise GraphError(
                "managed section changed under you; re-read before mirroring"
            )
        self.managed_section = text
        self.managed_version += 1
        return self.managed_version


def self_check() -> None:
    g = DependencyGraph(urgency={"a": 10, "b": 90})
    g.add_edge("a", "blocks", "b")
    g.add_edge("c", "related_to", "b")
    g.add_edge("p", "parent_of", "b")
    assert not g.eligible("b")  # hard blocker a is open
    assert g.effective_urgency("a") == 90  # inherits from b
    assert g.children("p") == {"b"}  # hierarchy distinct from blocking
    try:
        g.add_edge("b", "blocks", "a")
        raise AssertionError("cycle must be refused")
    except GraphError:
        pass
    g.mark_done("a")
    assert g.eligible("b")
    fa = FieldAuthority("t", "s")
    fa.remote_title_changed("renamed remotely")
    assert fa.queue_title == "t"
    print("typed_dependency_graph self-check ok")


if __name__ == "__main__":
    self_check()
