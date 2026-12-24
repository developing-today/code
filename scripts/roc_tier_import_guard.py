#!/usr/bin/env python3
"""Transitive tier guard for Roc package imports (#26112).

Lane GA pinned a package's capability tier with --require-tier. A pin
on the package itself does not stop it importing a higher-capability
package, directly or transitively. This core judges the import graph:
tiers order zero-dependency < pure < platform < host, an edge may
only point at an equal-or-lower tier, violations name the shortest
offending path, unknown tiers fail closed, and import cycles are
named instead of recursed forever. Pure stdlib; caller supplies the
graph as {package: (tier, [imports])}.
"""

from __future__ import annotations

from collections import deque

TIERS = {"zero-dependency": 0, "pure": 1, "platform": 2, "host": 3}


def check_imports(graph):
    findings = []
    for package, (tier, _imports) in sorted(graph.items()):
        if tier not in TIERS:
            findings.append(f"unknown-tier:{package}:{tier}")
    for package, (_tier, imports) in sorted(graph.items()):
        for target in imports:
            if target not in graph:
                findings.append(f"unknown-import:{package}->{target}")
    # Shortest path from each package to any higher-tier package.
    for start in sorted(graph):
        if graph[start][0] not in TIERS:
            continue
        limit = TIERS[graph[start][0]]
        queue = deque([(start, [start])])
        seen = {start}
        while queue:
            node, path = queue.popleft()
            for target in graph[node][1]:
                if target not in graph or target in seen:
                    continue
                seen.add(target)
                target_tier = graph[target][0]
                if target_tier in TIERS and TIERS[target_tier] > limit:
                    findings.append(
                        "tier-violation:" + "->".join(path + [target]))
                else:
                    queue.append((target, path + [target]))
    # Cycle detection (iterative DFS, grey = on stack).
    colour = {}
    for root in sorted(graph):
        if colour.get(root):
            continue
        stack = [(root, iter(graph[root][1]))]
        colour[root] = 1
        path = [root]
        while stack:
            node, edges = stack[-1]
            advanced = False
            for target in edges:
                if target not in graph:
                    continue
                if colour.get(target) == 1:
                    cycle = path[path.index(target):] + [target]
                    findings.append("import-cycle:" + "->".join(cycle))
                elif not colour.get(target):
                    colour[target] = 1
                    path.append(target)
                    stack.append((target, iter(graph[target][1])))
                    advanced = True
                    break
            if not advanced:
                colour[node] = 2
                stack.pop()
                path.pop()
    return sorted(set(findings))


def _self_check():
    ok = {"a": ("pure", ["b"]), "b": ("zero-dependency", [])}
    assert check_imports(ok) == []
    bad = {"a": ("pure", ["b"]), "b": ("pure", ["c"]), "c": ("host", [])}
    assert check_imports(bad) == ["tier-violation:a->b->c",
                                   "tier-violation:b->c"]
    print("roc_tier_import_guard self-check ok")


if __name__ == "__main__":
    _self_check()
