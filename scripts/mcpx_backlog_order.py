#!/usr/bin/env python3
"""mcpx backlog build-out ordering guard (developing-today/code#1900).

The super tracker (#1900) keeps the whole mcpx backlog in one place:
category trackers, a proposed order, and collisions between themes each
with an owner. This module is the pure model behind that bookkeeping so
the order can be checked mechanically instead of by eye:

- every open issue belongs to exactly one known category;
- blocker edges form a DAG (a cycle means the proposed order is a lie);
- an issue that collides with another theme must name a collision owner;
- the topological order respects every blocker edge, deterministically;
- done issues satisfy blockers but never appear in the open order.

Bounded slice of #1900; the tracker itself and the live backlog remain
on the umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass, field


@dataclass(frozen=True)
class BacklogIssue:
    number: int
    category: str
    blockers: tuple[int, ...] = ()
    collides: bool = False
    collision_owner: str | None = None
    done: bool = False


@dataclass
class Audit:
    errors: list[str] = field(default_factory=list)

    @property
    def ok(self) -> bool:
        return not self.errors


def audit(issues: list[BacklogIssue], categories: set[str]) -> Audit:
    result = Audit()
    by_number: dict[int, BacklogIssue] = {}
    for issue in issues:
        if issue.number in by_number:
            result.errors.append(f"duplicate issue #{issue.number}")
        by_number[issue.number] = issue
        if issue.category not in categories:
            result.errors.append(
                f"#{issue.number}: unknown category {issue.category!r}"
            )
        if issue.number in issue.blockers:
            result.errors.append(f"#{issue.number}: blocks itself")
        for blocker in issue.blockers:
            if blocker not in by_number and all(
                other.number != blocker for other in issues
            ):
                result.errors.append(
                    f"#{issue.number}: blocker #{blocker} not in backlog"
                )
        if issue.collides and not issue.collision_owner:
            result.errors.append(
                f"#{issue.number}: theme collision without an owner"
            )
    cycle = _find_cycle(issues)
    if cycle:
        result.errors.append(
            "blocker cycle: " + " -> ".join(f"#{n}" for n in cycle)
        )
    return result


def _find_cycle(issues: list[BacklogIssue]) -> list[int]:
    graph = {i.number: [b for b in i.blockers] for i in issues}
    state: dict[int, int] = {}  # 0 unvisited, 1 in stack, 2 done
    stack: list[int] = []

    def visit(node: int) -> list[int]:
        state[node] = 1
        stack.append(node)
        for nxt in graph.get(node, []):
            if nxt not in graph:
                continue
            if state.get(nxt, 0) == 1:
                return stack[stack.index(nxt):] + [nxt]
            if state.get(nxt, 0) == 0:
                found = visit(nxt)
                if found:
                    return found
        stack.pop()
        state[node] = 2
        return []

    for node in sorted(graph):
        if state.get(node, 0) == 0:
            found = visit(node)
            if found:
                return found
    return []


def topo_order(issues: list[BacklogIssue]) -> list[int]:
    """Deterministic order of open issues respecting blocker edges.

    Done issues satisfy their dependents and are omitted. Raises
    ValueError on a blocker cycle.
    """
    open_issues = {i.number: i for i in issues if not i.done}
    done = {i.number for i in issues if i.done}
    remaining = {
        number: {b for b in issue.blockers if b not in done}
        for number, issue in open_issues.items()
    }
    order: list[int] = []
    while remaining:
        ready = sorted(n for n, deps in remaining.items() if not deps)
        if not ready:
            raise ValueError(
                "blocker cycle among " + ", ".join(f"#{n}" for n in sorted(remaining))
            )
        for number in ready:
            order.append(number)
            del remaining[number]
        for deps in remaining.values():
            deps.difference_update(ready)
    return order


def category_counts(issues: list[BacklogIssue]) -> dict[str, int]:
    counts: dict[str, int] = {}
    for issue in issues:
        if not issue.done:
            counts[issue.category] = counts.get(issue.category, 0) + 1
    return counts


def _self_check() -> None:
    cats = {"testing", "oauth", "bus"}
    issues = [
        BacklogIssue(91, "testing"),
        BacklogIssue(93, "testing", blockers=(91,)),
        BacklogIssue(81, "bus", collides=True, collision_owner="bus"),
        BacklogIssue(88, "oauth", blockers=(81,)),
        BacklogIssue(52, "testing", done=True),
        BacklogIssue(97, "testing", blockers=(52, 93)),
    ]
    assert audit(issues, cats).ok
    order = topo_order(issues)
    assert order.index(91) < order.index(93) < order.index(97)
    assert order.index(81) < order.index(88)
    assert 52 not in order
    assert category_counts(issues) == {"testing": 3, "bus": 1, "oauth": 1}
    print("mcpx_backlog_order self-check ok")


if __name__ == "__main__":
    _self_check()
