# Research Supplement: Thomas (1979) -- A Majority Consensus Approach to Concurrency Control for Multiple Copy Databases

- **Primary source**: Robert H. Thomas, "A Majority Consensus Approach to Concurrency Control for Multiple Copy Databases", _ACM Transactions on Database Systems (TODS)_, Vol. 4, No. 2, pp. 180-209, June 1979.
- **DOI**: `https://doi.org/10.1145/320071.320076`
- **Track / Batch**: Track A (`A679-A681`) / `21513-b511`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Historical Significance and Core Idea

Thomas (1979) introduced one of the earliest distributed concurrency control algorithms for **fully replicated multi-copy databases** that achieves serializability without a centralized lock manager or global two-phase locking. Instead of locking all replicas, an update transaction collects **votes from a strict majority** of database managing processes (DBMPs), using per-data-item **timestamps** to detect stale reads and resolve concurrent write conflicts.

## 2. Data Model and Voting Protocol

Every data item `x` stored at each replica carries both its value and the **timestamp** `TS(x)` of the last update that modified it. Timestamps are globally unique and totally ordered (e.g., `(logical_clock, node_id)`).

An update request `U` carries:

- Its **base variables** `B(U)` (the set of items read) together with the timestamps `{TS_read(x)}` observed when `U` was computed.
- Its **update variables** `W(U)` and their new values.

When a DBMP evaluates a pending update request `U`, it applies a local voting rule:

1. **Obsolete check -> `REJECT`**: If any base variable `x in B(U)` currently has a local timestamp `TS_local(x) > TS_read(x)`, the update was computed from stale data and the DBMP votes `REJECT`.
2. **Pending conflict check -> `PASS` or `DEFER`**: If `U` conflicts with another still-pending (undecided) update request at that DBMP, the node compares request timestamps to avoid deadlock -- voting `PASS` (or deferring until the older request resolves) so cyclic waits cannot form.
3. **Otherwise -> `OK`**: The DBMP records `U` as pending and votes `OK`.

Once `U` accumulates **`OK` votes from a strict majority** (`> N/2` replicas), it is **accepted**, assigned an update timestamp greater than all timestamps it observed, and broadcast to all replicas to apply. Because any two majorities intersect in at least one DBMP, two conflicting updates cannot both obtain a majority of `OK` votes.

## 3. Daisy-Chaining vs. Broadcast and the Thomas Write Rule

- **Daisy-chain voting**: Thomas originally proposed forwarding the request sequentially from node to node until either a majority `OK` or a single `REJECT` (or sufficient `PASS` votes to make a majority impossible) is reached, minimizing message count under low contention at the cost of higher latency. Broadcast voting reduces latency at higher message volume.
- **Thomas Write Rule (applying accepted updates)**: When a replica receives an accepted update with timestamp `TS(U)` for item `x`, if `TS(U) < TS_local(x)` (an even newer accepted update already arrived out of order), the replica safely **ignores** the older write for `x` rather than overwriting the newer value. This rule guarantees eventual convergence across all replicas despite out-of-order network delivery.

## 4. Resilience and Limitations

- **Partition tolerance**: A majority partition continues accepting updates while minority partitions cannot form a quorum; when healed, minority replicas catch up via accepted update logs and the Thomas Write Rule.
- **Limitation -- read-only consistency**: Reading a single replica can observe slightly stale data unless reads also consult a quorum or synchronize timestamps, a tradeoff later formalized by Gifford (1979) weighted voting and quorum consensus protocols.
