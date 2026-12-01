"""Iterative Tarjan Strongly Connected Components (SCC) cycle gate and Lab inversion guard.

Directed dependency graph semantics:
- Edge tuples passed to `build_adjacency_from_edges`, `simulate_edge_batch`, and
  `check_lab_inversion_guard` are `(blocked_issue, blocker_issue)`, matching
  GitHub's `addBlockedBy(input: { issueId: blocked, blockingIssueId: blocker })`.
- Internally, adjacency is constructed as `blocker -> {blocked}`. Cycles and SCCs
  are invariant under edge reversal; every SCC of size >= 2 and every self-loop
  `u -> u` is detected and reported deterministically.
"""

from __future__ import annotations

from collections.abc import Iterable, Mapping

# P1.1 Lab switch inversion guard constants (#6073 <-> #6067/#6068):
# Live graph currently carries inverted edges where #6067 is blockedBy #6073/#6074/#6075.
# Wiring #6073 blockedBy #6067 or #6068 BEFORE removing the inverted edges would
# immediately introduce a 2-node (#6073 <-> #6067) or 3-node (#6073 -> #6067 -> #6068 -> #6073) cycle.
LAB_INVERTED_EDGES: frozenset[tuple[int, int]] = frozenset(
    {
        (6067, 6073),
        (6067, 6074),
        (6067, 6075),
    }
)

LAB_FORWARD_GUARDED_EDGES: frozenset[tuple[int, int]] = frozenset(
    {
        (6073, 6067),
        (6073, 6068),
        (6074, 6067),
        (6074, 6068),
        (6075, 6067),
        (6075, 6068),
    }
)


class CycleViolationError(RuntimeError):
    """Raised when Tarjan SCC detects one or more cycles (size >= 2 or self-loop)."""

    def __init__(self, cycles: list[list[int]], context: str = "") -> None:
        self.cycles = cycles
        self.context = context
        prefix = f"{context}: " if context else ""
        formatted = ", ".join(
            "[" + " -> ".join(f"#{n}" for n in cyc) + "]" for cyc in cycles
        )
        super().__init__(
            f"{prefix}Tarjan SCC detected {len(cycles)} cycle(s): {formatted}"
        )


class InversionGuardError(RuntimeError):
    """Raised when P1.3 attempts to wire #6073 <- #6067/#6068 before P1.1 removes inverted edges."""

    def __init__(
        self,
        existing_inverted_edges: list[tuple[int, int]],
        blocked_proposed_edges: list[tuple[int, int]],
    ) -> None:
        self.existing_inverted_edges = existing_inverted_edges
        self.blocked_proposed_edges = blocked_proposed_edges
        inv_str = ", ".join(f"#{b} blockedBy #{r}" for b, r in existing_inverted_edges)
        prop_str = ", ".join(f"#{b} blockedBy #{r}" for b, r in blocked_proposed_edges)
        super().__init__(
            "P1.1 Lab switch inversion abort guard triggered: cannot add forward edge(s) "
            f"[{prop_str}] while inverted edge(s) [{inv_str}] still exist. "
            "Remove inverted #6067 blockedBy #6073/#6074/#6075 edges first via P1.1."
        )


def build_adjacency_from_edges(
    nodes: Iterable[int],
    blocked_by_edges: Iterable[tuple[int, int]],
) -> dict[int, set[int]]:
    """Build directed adjacency `blocker -> {blocked}` from `(blocked, blocker)` tuples."""
    adjacency: dict[int, set[int]] = {int(n): set() for n in nodes}
    for blocked, blocker in blocked_by_edges:
        b = int(blocked)
        r = int(blocker)
        adjacency.setdefault(r, set()).add(b)
        adjacency.setdefault(b, set())
    return adjacency


def find_sccs(adjacency: Mapping[int, Iterable[int]]) -> list[list[int]]:
    """Compute all Strongly Connected Components using iterative Tarjan's algorithm.

    Returns deterministically sorted SCC lists (nodes sorted ascending inside each SCC,
    SCCs sorted by their smallest node).
    """
    # Normalize graph so every referenced target node is in the vertex universe.
    neighbors: dict[int, list[int]] = {}
    for u, targets in adjacency.items():
        u_int = int(u)
        t_sorted = sorted(int(v) for v in targets)
        neighbors[u_int] = t_sorted
        for v_int in t_sorted:
            neighbors.setdefault(v_int, [])

    index_counter = 0
    indices: dict[int, int] = {}
    lowlink: dict[int, int] = {}
    tarjan_stack: list[int] = []
    on_stack: set[int] = set()
    sccs: list[list[int]] = []

    for start in sorted(neighbors):
        if start in indices:
            continue

        # Iterative DFS call stack holds (node, iterator_index)
        call_stack: list[tuple[int, int]] = [(start, 0)]
        indices[start] = index_counter
        lowlink[start] = index_counter
        index_counter += 1
        tarjan_stack.append(start)
        on_stack.add(start)

        while call_stack:
            v, next_idx = call_stack[-1]
            v_neighbors = neighbors[v]
            if next_idx < len(v_neighbors):
                call_stack[-1] = (v, next_idx + 1)
                w = v_neighbors[next_idx]
                if w not in indices:
                    indices[w] = index_counter
                    lowlink[w] = index_counter
                    index_counter += 1
                    tarjan_stack.append(w)
                    on_stack.add(w)
                    call_stack.append((w, 0))
                elif w in on_stack:
                    if indices[w] < lowlink[v]:
                        lowlink[v] = indices[w]
            else:
                call_stack.pop()
                if call_stack:
                    parent = call_stack[-1][0]
                    if lowlink[v] < lowlink[parent]:
                        lowlink[parent] = lowlink[v]
                if lowlink[v] == indices[v]:
                    component: list[int] = []
                    while True:
                        w = tarjan_stack.pop()
                        on_stack.remove(w)
                        component.append(w)
                        if w == v:
                            break
                    component.sort()
                    sccs.append(component)

    sccs.sort(key=lambda comp: comp[0])
    return sccs


def find_cycles(adjacency: Mapping[int, Iterable[int]]) -> list[list[int]]:
    """Return every cycle in the directed graph: all SCCs with len >= 2 AND self-loops."""
    normalized: dict[int, set[int]] = {}
    for u, targets in adjacency.items():
        u_int = int(u)
        normalized[u_int] = {int(v) for v in targets}
        for v_int in normalized[u_int]:
            normalized.setdefault(v_int, set())

    cycles: list[list[int]] = []
    for comp in find_sccs(normalized):
        if len(comp) >= 2:
            cycles.append(comp)
        elif len(comp) == 1:
            node = comp[0]
            if node in normalized.get(node, set()):
                cycles.append([node, node])
    cycles.sort(key=lambda cyc: (cyc[0], len(cyc)))
    return cycles


def verify_zero_cycles(
    adjacency: Mapping[int, Iterable[int]], context: str = ""
) -> None:
    """Assert that the directed dependency graph is a DAG (0 cycles, 0 self-loops)."""
    cycles = find_cycles(adjacency)
    if cycles:
        raise CycleViolationError(cycles, context=context)


def check_lab_inversion_guard(
    current_blocked_by_edges: Iterable[tuple[int, int]],
    proposed_adds: Iterable[tuple[int, int]],
    proposed_removes: Iterable[tuple[int, int]] = (),
) -> None:
    """Hard-abort guard for P1.1 (#6073 <-> #6067/#6068) cycle inversion.

    Verifies that no proposed `addBlockedBy` wires `#6073` (or `#6074`/`#6075`)
    blockedBy `#6067` or `#6068` while any inverted `#6067 blockedBy #6073/#6074/#6075`
    edge remains active after applying `proposed_removes`.
    """
    current_set = {(int(b), int(r)) for b, r in current_blocked_by_edges}
    remove_set = {(int(b), int(r)) for b, r in proposed_removes}
    add_set = {(int(b), int(r)) for b, r in proposed_adds}

    remaining_inverted = sorted((current_set & LAB_INVERTED_EDGES) - remove_set)
    risky_adds = sorted(add_set & LAB_FORWARD_GUARDED_EDGES)
    if remaining_inverted and risky_adds:
        raise InversionGuardError(remaining_inverted, risky_adds)


def simulate_edge_batch(
    current_blocked_by_edges: Iterable[tuple[int, int]],
    nodes: Iterable[int] = (),
    remove_edges: Iterable[tuple[int, int]] = (),
    add_edges: Iterable[tuple[int, int]] = (),
    check_pre_cycles: bool = True,
) -> tuple[list[list[int]], list[list[int]]]:
    """Run P1.1 inversion guard + pre-mutation and post-mutation Tarjan SCC gates.

    Applies `remove_edges` first, then `add_edges`, and raises:
    - `InversionGuardError` if `#6073 <- #6067/#6068` is proposed before inverted edges are removed
    - `CycleViolationError` if a pre-existing cycle (when `check_pre_cycles=True`) or
      a newly introduced cycle (including self-loops) is detected.
    """
    current_set = {(int(b), int(r)) for b, r in current_blocked_by_edges}
    remove_set = {(int(b), int(r)) for b, r in remove_edges}
    add_set = {(int(b), int(r)) for b, r in add_edges}

    check_lab_inversion_guard(current_set, add_set, remove_set)

    pre_adj = build_adjacency_from_edges(nodes, current_set)
    pre_cycles = find_cycles(pre_adj)
    if check_pre_cycles and pre_cycles:
        raise CycleViolationError(pre_cycles, context="pre-mutation graph")

    simulated_set = (current_set - remove_set) | add_set
    post_adj = build_adjacency_from_edges(nodes, simulated_set)
    post_cycles = find_cycles(post_adj)
    if post_cycles:
        raise CycleViolationError(post_cycles, context="post-mutation simulation")

    return pre_cycles, post_cycles
