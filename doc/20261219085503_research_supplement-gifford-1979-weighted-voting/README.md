# Research Supplement: Gifford (1979) Weighted Voting for Replicated Data

- **Batch**: `21513-b387` (Track A, cells `A514-A516`)
- **Primary Source**: David K. Gifford, "Weighted Voting for Replicated Data," Proceedings of the 7th ACM Symposium on Operating Systems Principles (SOSP), 1979, pp. 150-162
  - Course archive copy (CMU 15-440): <https://www.andrew.cmu.edu/course/15-440/assets/READINGS/gifford79.pdf>
  - Course archive copy (Cornell CS614): <https://www.cs.cornell.edu/courses/cs614/2003sp/papers/Gif79.pdf>

## 1. Core Algorithm and Quorum Invariant

Gifford models a replicated file as a _file suite_ composed of individual copies called _representatives_, layered on top of a transactional stable file system. Each representative is assigned a non-negative integer voting weight, and each representative stores a prefix listing the suite's members, voting weights, version numbers, and quorum thresholds `r` (read quorum) and `w` (write quorum).

Let `V` be the total number of votes across all representatives in the suite. Correctness relies on:

1. **Read-Write Intersection**: `r + w > V`. Every read quorum intersects every write quorum in at least one representative, ensuring any read quorum contains at least one copy holding the current version.
2. **Version Numbers**: Each representative maintains a monotonically increasing version number so a reader collecting `r` votes can identify and read from the highest-version (current) representative in the quorum.
3. **Serial Consistency**: Combined with underlying transactional locking, transactions observe serial consistency and always read the most recent committed version even when some representatives are inaccessible.

## 2. Tunable Configurations and Weak Representatives

Adjusting `r`, `w`, and per-representative vote weights lets administrators tune latency, availability, and centralization without changing the algorithm:

- **Read-Optimized**: Small `r` (e.g., `r = 1`) and `w = V` makes reads fast and highly available while requiring all copies to participate in writes.
- **Centralized vs. Decentralized**: Assigning all votes to one representative yields a primary-site design; assigning equal weights yields a symmetric decentralized quorum.
- **Weak Representatives (0 Votes)**: A copy assigned zero votes acts as a read-only local cache. It cannot form a quorum on its own, but once a read quorum establishes the current version number, a client may read the actual data from a nearby weak representative if its version matches.

## 3. Implementation Context

Gifford implemented weighted voting in the **Violet** distributed calendar application at Stanford University and Xerox PARC, using multiple concurrent processes during quorum collection so unavailable representatives do not stall transactions that can still reach quorum.

## 4. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that cited archive PDF URLs resolve.
Gifford models a replicated file as a *file suite* composed of individual copies called *representatives*, layered on top of a transactional stable file system. Each representative is assigned a non-negative integer voting weight, and each representative stores a prefix listing the suite's members, voting weights, version numbers, and quorum thresholds `r` (read quorum) and `w` (write quorum).
