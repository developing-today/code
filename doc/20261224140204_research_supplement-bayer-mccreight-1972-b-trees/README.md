# Research Supplement: Rudolf Bayer & Edward M. McCreight (1972) -- Organization and Maintenance of Large Ordered Indexes (B-Trees)

- **Track / Cells**: Track A (`A841-A843`)
- **Batch**: `21513-b635` (`code-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://www.semanticscholar.org/paper/Organization-and-maintenance-of-large-ordered-Bayer-McCreight/9a8ff6073b183de6940bba457fb6f996736c39a2
- **Publication**: Acta Informatica, Vol. 1, Fasc. 3, September 1972, pp. 173-189 (DOI: `10.1007/BF00288683`)

## Overview

Rudolf Bayer and Edward M. McCreight's landmark 1972 paper introduces the **B-tree**, a balanced multi-way page-oriented search tree designed to organize and maintain large dynamic ordered indexes on secondary ("pseudo random access") storage devices such as magnetic disks and drums, where seek latency dominates transfer time once sequential reading begins.

## Structural Invariants and Complexity

- An index stores fixed-size `(key, payload/pointer)` pairs organized into disk-aligned pages parameterized by a device-dependent natural number $k$.
- Every non-root page maintains at least $k$ keys and at most $2k$ keys, guaranteeing at least 50% storage utilization (and typically higher in practice).
- All leaf pages remain at the same depth, so retrieval, insertion (via page splitting), and deletion (via underflow redistribution or page merging) execute in $O(\log_k I)$ page accesses for an index of size $I$.

## Empirical Evaluation and Legacy

- Choosing $k$ to match the host storage device's block size and seek-to-transfer ratio minimizes total I/O time per transaction.
- Bayer and McCreight benchmarked indexes up to 100,000 keys on an IBM 360/44 with a 2311 disk, sustaining an average of 9 transactions/second at 15,000 keys and at least 4 transactions/second at 100,000 keys.
- B-trees and their B+-tree and B*-tree descendants became the foundational on-disk indexing structure for relational databases and filesystems.
