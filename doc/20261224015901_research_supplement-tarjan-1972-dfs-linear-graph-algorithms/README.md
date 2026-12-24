# Research Supplement: Tarjan (1972) Depth-First Search and Linear Graph Algorithms

- **Batch**: `21513-b610` (`Track A`, cells `A808-A810`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - Robert E. Tarjan, "Depth-First Search and Linear Graph Algorithms", SIAM Journal on Computing, Vol. 1, No. 2, pp. 146-160 (June 1972) -- https://epubs.siam.org/doi/10.1137/0201010
  - Citation Classic Commentary (1983) -- https://garfield.library.upenn.edu/classics1983/A1983QY47200001.pdf

## 1. Core Contribution and Complexity Bounds

Robert Tarjan formalized the structural properties of depth-first search (DFS, historically rooted in Tremaux maze exploration) as a general framework for linear-time graph algorithms. Both primary algorithms in the paper -- finding biconnected components of an undirected graph and finding strongly connected components (SCCs) of a directed graph -- run within time and space bounds of `k_1 * V + k_2 * E + k_3` for constants `k_1, k_2, k_3`, where `V` is the vertex count and `E` is the edge count.

## 2. Structural Properties of Depth-First Spanning Trees

- **Undirected Graphs**: Every non-tree edge is a back edge (frond) connecting a vertex to one of its ancestors in the DFS spanning tree (palm tree). There are no cross edges between unrelated subtrees, which makes articulation-point and biconnected-component detection a single-pass `lowpoint` calculation.
- **Directed Graphs**: Edges partition into tree arcs, back arcs (to ancestors), forward arcs (to descendants), and cross arcs (between already-visited subtrees). Crucially, if vertices are numbered in DFS discovery order, every cross arc runs from a higher-numbered vertex to a lower-numbered vertex.

## 3. Single-Pass Strongly Connected Components

Tarjan's SCC algorithm maintains a vertex stack and two integer arrays per vertex: discovery index (`number`) and lowest reachable index (`lowlink`) via tree edges and at most one back or cross edge to a vertex still on the stack. Whenever `lowlink(v) == number(v)` after exploring all outgoing edges of `v`, `v` is the root of a complete strongly connected component, which is popped from the stack immediately in reverse topological order -- eliminating the second graph traversal required by two-pass algorithms.
