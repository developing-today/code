# Research Supplement: Kruskal (1956) -- Shortest Spanning Subtree of a Graph

- **Batch / Cells**: `21513-b638` (Track A: `A844-A846`)
- **Primary Source**: Joseph B. Kruskal, Jr., _On the Shortest Spanning Subtree of a Graph and the Traveling Salesman Problem_, Proceedings of the American Mathematical Society, Vol. 7, No. 1 (1956), pp. 48-50 (DOI `10.1090/S0002-9939-1956-0078686-7`) -- http://www.cs.yale.edu/homes/lans/readings/routing/kruskal-1956.pdf
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Problem Formulation and Equivalent Tree Characterizations

Kruskal considers a connected weighted graph $G$ with $n$ vertices (without loss of generality treated as complete by assigning missing edges infinite length) and seeks a spanning subtree of minimum total edge length.

The paper's **Preliminary Theorem** establishes five equivalent conditions for a subgraph $T$ of a connected $n$-vertex graph $G$:

1. $T$ is a spanning tree of $G$.
2. $T$ is a maximal forest (acyclic subgraph) in $G$.
3. $T$ is a minimal connected spanning graph of $G$.
4. $T$ is a forest with $n - 1$ edges.
5. $T$ is a connected spanning graph with $n - 1$ edges.

## 2. Three Greedy Constructions

Kruskal presents three constructions that produce a shortest spanning tree:

- **Construction A (Kruskal's Algorithm)**: Repeatedly select the shortest remaining edge in $G$ that does not form a cycle (loop) with the edges already chosen, stopping after $n - 1$ edges.
- **Construction B (Vertex-Subset Generalization)**: Fix an arbitrary nonempty vertex subset $V$; repeatedly grow a spanning forest/tree from $V$ by adding the shortest eligible edge incident to the active component(s) without forming cycles. When $V$ is the entire vertex set of $G$, Construction B reduces to Construction A (and when $|V| = 1$, it corresponds to Prim-style growth).
- **Construction A' (Dual / Reverse-Delete Algorithm)**: Repeatedly remove (select for exclusion) the longest remaining edge whose removal does not disconnect the graph.

## 3. Uniqueness and Optimality Proof Sketch

Under the hypothesis that all edge lengths in $G$ are distinct, Kruskal proves that the shortest spanning tree $T$ is **unique** and equals the output $A_{n-1}$ of Construction A:

1. Let $a_1, \dots, a_{n-1}$ be the edges selected in order by Construction A, and $A_i = \{a_1, \dots, a_i\}$.
2. Suppose for contradiction that an optimal spanning tree $T \neq A_{n-1}$, and let $a_i$ be the first edge of $A_{n-1}$ not in $T$ (so $a_1, \dots, a_{i-1} \in T$).
3. Adding $a_i$ to $T$ creates a unique cycle containing $a_i$, which must also contain at least one edge $e \notin A_{n-1}$ (since $A_{n-1}$ is acyclic).
4. Forming $T' = (T \cup \{a_i\}) \setminus \{e\}$ yields a forest with $n - 1$ edges (hence a spanning tree). Because $A_{i-1} \cup \{e\} \subseteq T'$ is acyclic and Construction A chose $a_i$ before $e$, we have $\text{length}(e) > \text{length}(a_i)$.
5. Thus $T'$ is strictly shorter than $T$, contradicting optimality of $T$. Hence $T = A_{n-1}$.

## 4. Implementation Notes

- **Disjoint-Set Union (Union-Find)**: Pairing Construction A with path compression and union by rank achieves $O(E \log E)$ time dominated by edge sorting.
- **Equal-weight ties**: When edge weights are not distinct, deterministic tie-breaking (e.g., lexicographic endpoint order) yields a canonical minimum spanning tree.
