# Fredman and Tarjan (1987): Fibonacci Heaps and Improved Network Optimization

- **Track / Cells**: Track A (`A829-A831`)
- **Batch**: `21513-b626`
- **Primary Sources**:
  - [Michael L. Fredman and Robert E. Tarjan, "Fibonacci Heaps and Their Uses in Improved Network Optimization Algorithms", _Journal of the ACM_, July 1987, DOI: 10.1145/28869.28874](https://collaborate.princeton.edu/en/publications/fibonacci-heaps-and-their-uses-in-improved-network-optimization-a-2/)
  - [Fredman & Tarjan (1987) Paper PDF](https://web.eecs.umich.edu/~pettie/matching/Fredman-Tarjan-Fibonacci-Heaps.pdf)

## Overview

Published in _Journal of the ACM_ (July 1987, developed in 1984), Michael L. Fredman and Robert E. Tarjan introduced **Fibonacci heaps** (F-heaps), extending binomial queues into a lazy collection of item-disjoint heap-ordered trees. Each node tracks a parent pointer, a pointer to one child, its rank (number of children), and participates in a circular doubly linked sibling list.

## Amortized Complexity and Core Properties

- **Amortized bounds**: Arbitrary deletion (`delete` and `delete-min`) runs in $O(\log n)$ amortized time, while all other standard priority-queue operations -- `make-heap`, `insert`, `find-min`, `meld`, and crucially `decrease-key` -- run in **$O(1)$ amortized time**.
- **Two structural invariants**:
  1. **Exponential subtree size**: Through the cascading-cut rule (a non-root node may lose at most one child before being cut from its parent and promoted to a root), any node of rank $r$ roots a subtree of size at least $F_{r+2}$ (exponential in $r$), bounding maximum rank by $O(\log n)$.
  2. **Bounded cascading cuts**: Potential-function analysis bounds the total number of cascading cuts across any sequence of operations by the number of `decrease-key` and `delete` operations.
- **Network optimization impact**: $O(1)$ amortized `decrease-key` improves Dijkstra's shortest-path algorithm to $O(m + n \log n)$ and Prim's minimum spanning tree algorithm to $O(m + n \log n)$ (with further improvements to $O(m \beta(m, n))$ for MST).

## Relevance to `developing-today/code`

Provides the foundational amortized-analysis reference for priority-queue design trade-offs (lazy linking, cascading cuts, and `decrease-key`-heavy graph algorithms).
