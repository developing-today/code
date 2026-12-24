#!/usr/bin/env python3
"""Per-session /id-captp/1 export-table ceilings and leased handles (#22843).

Bounded policy core: export tables have hard entry ceilings, live
handles are time-bounded leases (withheld op:gc-exports cannot pin
memory forever), cross-vat cycles must be collectable, and Syrup
canonicalization stays at the OCapN bridge edge only.
"""

from __future__ import annotations

import sys

DEFAULT_CEILING = 4096
MAX_LEASE_SECONDS = 3600


class ExportTable:
    def __init__(
        self, ceiling: int = DEFAULT_CEILING, lease_seconds: int = 900
    ) -> None:
        if ceiling <= 0:
            raise ValueError("ceiling must be positive")
        if lease_seconds <= 0 or lease_seconds > MAX_LEASE_SECONDS:
            raise ValueError("lease_seconds out of bounds")
        self.ceiling = ceiling
        self.lease_seconds = lease_seconds
        self._entries: dict[str, int] = {}  # handle -> lease expiry

    def export(self, handle: str, now: int) -> list[str]:
        self.sweep(now)
        if handle not in self._entries and len(self._entries) >= self.ceiling:
            return [
                f"export-table ceiling {self.ceiling} reached; "
                f"new export {handle!r} refused"
            ]
        self._entries[handle] = now + self.lease_seconds
        return []

    def renew(self, handle: str, now: int) -> list[str]:
        if handle not in self._entries:
            return [f"renewal of unknown handle {handle!r} refused"]
        if self._entries[handle] <= now:
            del self._entries[handle]
            return [f"handle {handle!r} lease already expired; re-export required"]
        self._entries[handle] = now + self.lease_seconds
        return []

    def gc_exports(self, handles: list[str]) -> list[str]:
        findings = []
        for handle in handles:
            if handle in self._entries:
                del self._entries[handle]
            else:
                findings.append(f"op:gc-exports for unknown handle {handle!r}")
        return findings

    def sweep(self, now: int) -> list[str]:
        """Expire leases; withheld gc cannot pin entries past expiry."""
        expired = sorted(h for h, exp in self._entries.items() if exp <= now)
        for handle in expired:
            del self._entries[handle]
        return expired

    def __len__(self) -> int:
        return len(self._entries)


def cycle_findings(edges: dict[str, list[str]]) -> list[str]:
    """Cross-vat reference cycles must name a lease that breaks them.

    A cycle with no leased (expiring) edge leaks forever; report it.
    Edges are (from -> [to]) where a trailing '!' marks a leased edge.
    """
    findings: list[str] = []
    leased = {
        (src, dst[:-1])
        for src, dsts in edges.items()
        for dst in dsts
        if dst.endswith("!")
    }
    graph = {src: [d.rstrip("!") for d in dsts] for src, dsts in edges.items()}
    visited: set[str] = set()
    stack: list[str] = []

    def dfs(node: str) -> None:
        visited.add(node)
        stack.append(node)
        for nxt in graph.get(node, []):
            if nxt in stack:
                cycle = stack[stack.index(nxt) :] + [nxt]
                pairs = list(zip(cycle, cycle[1:]))
                if not any(pair in leased for pair in pairs):
                    findings.append(
                        "unleased cross-vat cycle leaks: " + " -> ".join(cycle)
                    )
            elif nxt not in visited:
                dfs(nxt)
        stack.pop()

    for node in graph:
        if node not in visited:
            dfs(node)
    return findings


def syrup_placement_findings(component: str, uses_syrup: bool) -> list[str]:
    if uses_syrup and component != "ocapn-bridge":
        return [f"Syrup canonicalization in {component!r} refused; bridge edge only"]
    return []


def _self_check() -> int:
    table = ExportTable(ceiling=2, lease_seconds=60)
    assert table.export("a", 0) == [] and table.export("b", 0) == []
    assert table.export("c", 0)
    assert table.sweep(61) == ["a", "b"]
    assert cycle_findings({"x": ["y"], "y": ["x"]})
    assert cycle_findings({"x": ["y!"], "y": ["x"]}) == []
    print("captp_export_table_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
