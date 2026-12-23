# Research Supplement: Lehman & Yao (1981) -- Efficient Locking for Concurrent Operations on B-Trees (`B-link` Trees)

- **Batch**: `21513-b540` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A718-A720`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Philip L. Lehman and S. Bing Yao, _Efficient Locking for Concurrent Operations on B-Trees_, ACM Transactions on Database Systems (TODS), Vol. 6, No. 4, December 1981, pp. 650-670, DOI `10.1145/319628.319663` (<https://www.semanticscholar.org/paper/Efficient-locking-for-concurrent-operations-on-Lehman-Yao/47fa40daa68278183e95cc7a7aca6762d20bd9de>)

## 1. Core Contribution

Prior concurrent B-tree protocols (such as Bayer-Schkolnick lock coupling) required readers to acquire and hold read latches on parent and child nodes simultaneously while descending, and required writers to lock subtrees or hold multiple ancestor locks during node splits. Lehman and Yao (1981) introduced the **B-link tree** (`B^{link}`-tree), a minimal structural extension to B*-trees that eliminates read locks entirely during tree traversal and bounds every writer to holding only a small constant number of node locks at any instant.

## 2. Structural Extension: High Key and Right-Link Pointer

Each node `N` in a B-link tree stores two extra fields beyond a standard B-tree node:

1. **Right-link pointer (`link`)**: Points to `N`'s immediate right sibling at the same tree level (or `NULL` for the rightmost node at that level).
2. **High key (`high_key`)**: An upper bound on all keys currently stored in `N`'s subtree.

These two fields allow a node split to happen in two decoupled atomic disk/page writes without blocking concurrent readers:

- **Half-split (safe intermediate state)**: Allocate new right sibling `N'`, copy the upper half of keys and `N`'s old `link` into `N'`, write `N'`, then update `N` in place with the lower half of keys, its new `high_key`, and `N.link = N'`. At this point the parent does not yet point to `N'`, yet every key in `N'` remains reachable by following `N.link`.
- **Parent insertion**: Acquire a lock on the parent (climbing left-to-right if the parent itself split), insert `(N.high_key, N')`, and release locks.

## 3. Concurrency and Deadlock Properties

- **Lock-free search**: A reader never acquires read locks; it reads one page atomically into local memory. If the target key exceeds the page's `high_key`, a concurrent split moved the key rightward, so the reader simply follows `link` pointers to the right (`move-right`) until reaching the node whose `high_key` bounds the search key.
- **Bounded writer locks**: An insert/split holds at most a small constant number of exclusive locks simultaneously (typically 1-3 nodes: the splitting node, its parent when inserting the separator, and during rightward parent search if the parent also split).
- **Deadlock freedom**: Locks are acquired strictly **bottom-up** (child before parent) and **left-to-right** (node before right sibling). Because this ordering is a strict partial order over the tree, cyclic wait-for dependencies cannot form.

## 4. Practical Implications and Database Adoption

- **Deletion simplification**: The original 1981 paper leaves underfull nodes unmerged (relying on periodic reclamation or lazy empty-page recycling), avoiding complex reverse-direction locks.
- **Production impact**: PostgreSQL's `nbtree` access method directly implements a Lehman-Yao B-link tree (with bidirectional sibling links and vacuum-based page deletion), making `high_key` and `move-right` recovery foundational to high-concurrency OLTP indexing.

## 5. Primary References

- P. L. Lehman, S. B. Yao, _Efficient Locking for Concurrent Operations on B-Trees_, ACM TODS 6(4), Dec 1981, pp. 650-670, DOI `10.1145/319628.319663`: <https://www.semanticscholar.org/paper/Efficient-locking-for-concurrent-operations-on-Lehman-Yao/47fa40daa68278183e95cc7a7aca6762d20bd9de>
