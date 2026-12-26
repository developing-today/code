# Research Supplement: Dijkstra (1959) Two Problems in Connexion with Graphs

- Batch: `21513-b647` (`code-producer-seat`)
- Track / Cells: Track A (`A856-A858`)
- References: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: https://ir.cwi.nl/pub/9256/9256D.pdf
- Archival Mirror: https://www.cs.yale.edu/homes/lans/readings/routing/dijkstra-routing-1959.pdf

## Overview

E. W. Dijkstra's three-page paper "A Note on Two Problems in Connexion with
Graphs" (_Numerische Mathematik_ 1, 269-271, 1959) solves two foundational
combinatorial optimization problems on connected graphs with positive edge
lengths: minimum spanning tree construction (Problem 1) and single-pair /
single-source shortest path discovery (Problem 2).

## Core Algorithmic Structure

1. **Problem 1 (Minimum Spanning Tree Without Global Edge Sorting)**:
   - Partitions nodes into set `A` (connected by tree branches in set `I`) and
     set `B` (remaining nodes, each with at most one shortest candidate branch
     in set `II`), while remaining branches sit in set `III`.
   - Repeatedly moves the shortest branch from set `II` to set `I` (transferring
     its endpoint from `B` to `A`) and relaxes candidate branches from that
     newly added node to remaining nodes in `B`.
   - Avoids sorting or simultaneously storing all `n(n - 1)/2` edges, making
     it directly usable when branch lengths are computed on demand from node
     coordinates.
2. **Problem 2 (Shortest Path from `P` to `Q`)**:
   - Exploits optimal substructure: if `R` lies on a minimal path from `P` to
     `Q`, the prefix from `P` to `R` is itself a minimal path.
   - Expands settled nodes (set `A`) in non-decreasing order of total path
     length from `P` until `Q` is settled, maintaining tentative minimal
     frontier distances in set `II` and settled exact distances in set `I`.
   - Requires non-negative branch lengths so that the minimum-distance frontier
     node cannot later be improved via another unsettled path.

## Implementation Notes for Routing & Graph Specs

- Enforce non-negative edge-weight preconditions explicitly before invoking
  Dijkstra's settling invariant; fall back to Bellman-Ford when negative edge
  weights can occur.
- Document tie-breaking order (e.g., lexicographic node ID) when deterministic
  shortest-path trees are required for reproducible routing tables.
