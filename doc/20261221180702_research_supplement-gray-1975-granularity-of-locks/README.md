# Research Supplement: Gray et al. (1975) -- Granularity of Locks in a Shared Data Base

- **Batch**: `21513-b502` (`code-producer-seat`, Track A `A667-A669`)
- **Primary Source**: J. N. Gray, R. A. Lorie, G. R. Putzolu, _Granularity of Locks in a Shared Data Base_, Proceedings of the 1st International Conference on Very Large Data Bases (VLDB '75), September 1975 ([Semantic Scholar citation](https://www.semanticscholar.org/paper/A-dynamic-granularity-locking-protocol-for-Haldar-Subramanian/11b21952237b44473e7c35bb5142246c6f3ceee0), [ResearchGate Jim Gray Bibliography](https://www.researchgate.net/publication/220415497_Jim_Gray_at_IBM_the_transaction_processing_revolution)).
- **Related Literature**: K. P. Eswaran et al. (1976), _The Notions of Consistency and Predicate Locks in a Database System_; J. Gray (1978), _Notes on Data Base Operating Systems_.

## 1. The Concurrency vs. Overhead Trade-Off

In a shared database, transactions exhibit vastly different access footprints:

- **Short OLTP transactions** touch only a handful of rows and want fine-grained (row/record) locks to maximize concurrency.
- **Bulk scans and batch updates** touch an entire table or database; acquiring millions of individual row locks wastes memory and CPU in the lock manager, so they want coarse-grained (table/area/database) locks.

If a database system supports **multiple lock granularities simultaneously** in a hierarchy (e.g., Database -> Area/Tablespace -> Table/File -> Page -> Record), it needs an efficient protocol to detect conflicts between a coarse lock held at a parent node and a fine lock held at a descendant node without scanning the entire subtree.

## 2. Intention Lock Modes and Compatibility Matrix

Gray, Lorie, and Putzolu introduced **Multiple-Granularity Locking (MGL)** using five lock modes:

- **`S` (Shared)**: Read access to the node and all of its descendants.
- **`X` (Exclusive)**: Read/write access to the node and all of its descendants.
- **`IS` (Intention Shared)**: Signals intent to acquire `S` locks on one or more descendant nodes.
- **`IX` (Intention Exclusive)**: Signals intent to acquire `S` or `X` locks on one or more descendant nodes.
- **`SIX` (Shared and Intention Exclusive)**: Equivalent to holding `S` on the entire subtree plus `IX` to acquire `X` locks on specific descendants (ideal for scanning a whole table and updating selected rows).

| Requested \ Held | `IS` | `IX` | `S` | `SIX` | `X` |
| ---------------- | ---- | ---- | --- | ----- | --- |
| **`IS`**         | Yes  | Yes  | Yes | Yes   | No  |
| **`IX`**         | Yes  | Yes  | No  | No    | No  |
| **`S`**          | Yes  | No   | Yes | No    | No  |
| **`SIX`**        | Yes  | No   | No  | No    | No  |
| **`X`**          | No   | No   | No  | No    | No  |

## 3. Hierarchical Locking Protocol

To guarantee conflict detection in `O(depth)` time rather than `O(subtree_size)`:

1. **Top-down lock acquisition**: Before acquiring `S` or `IS` on a node, a transaction must hold at least `IS` (or stronger: `IX`, `S`, `SIX`, `X`) on all ancestors up to the root. Before acquiring `X`, `IX`, or `SIX` on a node, it must hold `IX` or `SIX` (or `X`) on all ancestors.
2. **Bottom-up lock release**: Locks are released in leaf-to-root order (or all together at end-of-transaction under Strict 2PL).
3. **DAG generalization**: The paper further extends the tree protocol to Directed Acyclic Graphs (DAGs, e.g., secondary indexes pointing to shared records): reading requires locking one path from root to node, whereas writing requires locking **all** paths (or all parents) to prevent unseen conflicts.

## 4. Enduring Impact in Production Databases

Nearly every modern RDBMS lock manager -- including IBM DB2, Microsoft SQL Server, MySQL InnoDB (`LOCK_IS`, `LOCK_IX` table intention locks), and Oracle -- implements Gray et al.'s intention-lock hierarchy verbatim, pairing it with **lock escalation** when a transaction's fine-grained lock count crosses a memory threshold.

## 5. References

1. J. N. Gray, R. A. Lorie, G. R. Putzolu, _Granularity of Locks in a Shared Data Base_, VLDB '75, September 1975: https://www.researchgate.net/publication/220415497_Jim_Gray_at_IBM_the_transaction_processing_revolution
2. _Dynamic Granularity Locking Citation Record_: https://www.semanticscholar.org/paper/A-dynamic-granularity-locking-protocol-for-Haldar-Subramanian/11b21952237b44473e7c35bb5142246c6f3ceee0
