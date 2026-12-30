# Floyd 1962: Algorithm 97 Shortest Path (All-Pairs Shortest Distances)

- Track / Matrix Cells: Track A (A859-A861)
- Batch: 21513-b649 (code-producer-seat)
- References: Refs #21513, Refs #18437, Refs #20785
- Primary Source: https://www.semanticscholar.org/paper/Algorithm-97%3A-Shortest-path-Floyd/bab268857baf555ea6d2c1f638857e28b4fd5aa5 (Robert W. Floyd, Communications of the ACM, Vol. 5, No. 6, p. 345, June 1962; DOI 10.1145/367766.368168)
- Companion Reference: https://people.math.sc.edu/Burkardt/m_src/toms097/toms097.html (ACM TOMS097 implementation notes)

## Scope and Historical Context

Published in Communications of the ACM (Vol. 5, No. 6, June 1962, p. 345), Robert W. Floyd's Algorithm 97 computes the shortest path distances between every pair of vertices in a directed graph with weighted edges (commonly known as the Floyd-Warshall all-pairs shortest path algorithm).

## Core Algorithmic Structure

- Input representation: an `n x n` matrix of direct edge weights between all ordered pairs of nodes `(i, j)` in a directed graph, with missing edges represented as an infinite distance sentinel.
- Dynamic programming recurrence: iterating over each intermediate vertex `k` from `1` to `n`, the algorithm updates every pair `(i, j)` in place whenever `dist[i][k] + dist[k][j] < dist[i][j]`.
- Complexity profile: deterministic `O(n^3)` time and `O(n^2)` space with a compact triple-nested loop and regular memory access patterns.

## Relevance to Graph Routing and Systems Analysis

- All-pairs distance matrices are well suited for small-to-medium dense topology graphs (such as cluster latency tables, federation relay hop bounds, or reachability closure checks) where running single-source shortest path per vertex adds implementation overhead without asymptotic benefit.
- Unlike Dijkstra's single-source algorithm (1959), Floyd's recurrence naturally accommodates negative edge weights provided the graph contains no negative-weight cycles (detectable via negative diagonal entries `dist[i][i] < 0`).
