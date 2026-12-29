# Sleator & Tarjan (1985): Self-Adjusting Binary Search Trees (Splay Trees)

- **Batch / Cell**: `21513-b629` / Track A (`A832-A834`)
- **Primary Source**: Daniel Dominic Sleator and Robert Endre Tarjan, "Self-Adjusting Binary Search Trees," _Journal of the ACM_, Vol. 32, No. 3, pp. 652-686, July 1985 ([ACM Turing Award Bibliography](https://amturing.acm.org/bib/tarjan_1092048.cfm); [Semantic Scholar](https://www.semanticscholar.org/paper/Self-adjusting-binary-search-trees-Sleator-Tarjan/bb3c073053d93d6abfef9a9c76ec2c5d7f09c313))
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Core Idea and Structural Simplicity

Classical balanced binary search trees (such as AVL trees and red-black trees) maintain explicit balance metadata per node (heights, colors, or weights) and restore strict invariants after mutations. Sleator and Tarjan (1985) introduced the **splay tree**, a self-adjusting binary search tree that stores **zero balance information** and restructures the tree on every access, insertion, or deletion using a single primitive called **splaying**.

Splaying a target node `x` moves `x` to the root via a sequence of double-step rotations that roughly halve the depth of every node along the access path:

| Rotation Step | Configuration                                                             | Effect                                                                                                          |
| ------------- | ------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| **Zig**       | `x` is a child of the root                                                | Single rotation bringing `x` to the root (terminating step)                                                     |
| **Zig-Zig**   | `x` and its parent `p` are both left children (or both right children)    | Rotate `p` above grandparent `g`, then rotate `x` above `p` (distinct from naive move-to-root single rotations) |
| **Zig-Zag**   | `x` is a right child of a left child `p` (or left child of a right child) | Rotate `x` above `p`, then rotate `x` above `g`                                                                 |

## 2. Potential-Function Amortized Analysis

Sleator and Tarjan analyze splay trees using a potential function over node weights $w(x) > 0$, subtree weight sums $s(x)$, and ranks $r(x) = \lfloor \log_2 s(x) \rfloor$, defining total tree potential $\Phi(T) = \sum_{x \in T} r(x)$. The central **Access Lemma** bounds the amortized cost of splaying node `x` in a tree with root `t` by at most $3(r(t) - r(x)) + 1$.

Choosing different weight assignments yields multiple classical bounds from the same proof:

1. **Balance Theorem**: Assigning uniform weights $w(x) = 1$ proves any sequence of $m$ operations on an $n$-node splay tree takes $O((m + n)\log n)$ total time -- matching balanced search trees in the amortized sense.
2. **Static Optimality Theorem**: Assigning weights proportional to access frequencies proves splay trees perform within a constant factor of any fixed static binary search tree for the same access sequence.
3. **Working Set Theorem**: Accessing an item that was accessed $t$ distinct items ago costs $O(\log(t + 1))$ amortized time, giving strong temporal locality for skewed workloads.
4. **Static Finger Theorem**: Accessing item $i$ costs $O(\log(|i - f| + 1))$ amortized relative to any fixed finger $f$.

## 3. Practical Trade-Offs and Engineering Notes

- **Skewed Workloads**: Because recently accessed keys migrate to the root, splay trees outperform fixed-balance trees under Zipfian or high-locality access patterns (caches, network routing tables, rope/interval structures).
- **Read-Path Mutation**: Because lookups mutate tree structure, splay trees are poorly suited to lock-free concurrent readers or persistent copy-on-write trees without synchronization.
- **Worst-Case Individual Access**: Individual operations can take $O(n)$ worst-case time even though amortized cost is $O(\log n)$, making worst-case latency-sensitive systems prefer red-black or B-trees.

## 4. References

- [Robert E. Tarjan Bibliography -- ACM Turing Award](https://amturing.acm.org/bib/tarjan_1092048.cfm)
- [Self-Adjusting Binary Search Trees -- Semantic Scholar](https://www.semanticscholar.org/paper/Self-adjusting-binary-search-trees-Sleator-Tarjan/bb3c073053d93d6abfef9a9c76ec2c5d7f09c313)
