# Research Supplement: Reed (1983) -- Implementing Atomic Actions on Decentralized Data

- Batch: `21513-b556` (Track A, items `A739-A741`)
- Tracking: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Sources:
  - David P. Reed, "Implementing Atomic Actions on Decentralized Data", _ACM Transactions on Computer Systems (TOCS)_, Vol. 1, No. 1, pp. 3-23, February 1983 (earlier summary in SOSP '79): `https://dblp.org/rec/journals/tocs/Reed83`
  - ACM TOCS Volume 1, Number 1 Index: `https://www.sigmod.org/publications/dblp/db/journals/tocs/tocs1.html`

## 1. Historical Significance and Core Thesis

David P. Reed's 1983 ACM TOCS paper (building on his 1978 MIT Ph.D. thesis and SOSP '79 paper) introduced **Multi-Version Timestamp Ordering (MVTO)** and **commit records** as a unified mechanism that simultaneously solves two decentralized-systems problems:

1. **Concurrency Control (Synchronization)**: Coordinating concurrent reads and writes across independently managed storage nodes without distributed two-phase locking or centralized deadlock detection.
2. **Failure Recovery (Atomicity)**: Ensuring that multi-object, multi-node updates either take effect completely or leave no observable trace after crashes or network partitions.

## 2. Pseudotime, Object Histories, and Versions

Instead of overwriting a single mutable cell in place, each decentralized object maintains an immutable history of **versions** indexed by **pseudotime** (a globally ordered set of timestamps assigned to atomic actions):

- **Read Operation at Timestamp `T`**: Selects the version with the largest creation timestamp `<= T` and records `T` as a read-access bound on that version (preventing any future write with timestamp between the version's creation time and `T` from invalidating the read).
- **Write Operation at Timestamp `T`**: Creates a new tentative version (token) tagged with `T`, succeeding only if no later read with timestamp `> T` has already observed an older version across the interval. If a conflict is detected, the writing action aborts cleanly without ever holding locks that could deadlock other nodes.

## 3. Commit Records and Atomic Visibility

To make multi-object writes atomic across decentralized storage servers, Reed decoupled tentative version creation from visibility via a single **commit record** per atomic action:

- Every tentative version written by an action points to that action's commit record (initially in state `UNKNOWN` / `TENTATIVE`).
- Committing the action is a single atomic state transition of the commit record from `TENTATIVE` to `COMMITTED` (or `ABORTED` on failure/timeout).
- Readers encountering a tentative version whose timestamp precedes their own inspect the referenced commit record (waiting or resolving its state) so partial writes are never exposed.
- Because aborting simply marks the commit record `ABORTED` (allowing garbage collection of tentative versions asynchronously), crash recovery does not require complex distributed undo logs.

## 4. Nested Atomic Actions and Trade-offs

Reed's pseudotime model naturally supports **nested atomic actions** by partitioning a parent action's pseudotime range into ordered sub-ranges for child sub-transactions, allowing partial aborts and retries inside a larger composite transaction.

Key trade-offs relative to Two-Phase Locking (2PL):

- **Strengths**: Deadlock-free by construction; read-only historical queries at a consistent snapshot never block writers; unified concurrency and recovery model.
- **Costs**: Version storage and garbage-collection overhead; potential cascading aborts or aborts of long-running writers under skew when timestamps are assigned at transaction start; commit-record availability becomes a critical dependency for resolving tentative tokens.

## 5. Engineering Relevance for `developing-today/code`

- **Modern MVCC Lineage**: PostgreSQL MVCC, CockroachDB/Spanner intent records, and transaction-status tables directly inherit Reed's core insight of separating immutable version tokens from a single atomic commit-status record.
- **Distributed State Design**: When designing multi-service state transitions across `id`, `fleet`, or `atlas`, modeling writes as immutable versioned intents gated by a single atomic commit record avoids distributed lock deadlocks and simplifies idempotent crash recovery.
