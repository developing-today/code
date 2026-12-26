# Research Supplement: COPS -- Causal+ Consistency for Geo-Replicated Storage

- **Batch**: `21513-b113` (`code-producer-seat`)
- **Track / Cells**: Track A (`A148`-`A150`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the design and consistency guarantees of **COPS** (Clusters of Order-Preserving Servers) and **COPS-GT** from [Don't Settle for Eventual: Scalable Causal Consistency for Wide-Area Storage with COPS (SOSP 2011)](https://www.cs.cmu.edu/~dga/papers/cops-sosp2011-abstract.html) and [Don't Settle for Eventual Consistency (CACM 2014)](https://www.cs.princeton.edu/~wlloyd/papers/causal-cacm14.pdf).

## 2. Primary Specification & Grounded Mechanics

### 2.1 ALPS Systems & Causal+ Consistency

- **ALPS Properties**: Wide-area geo-replicated storage targeting **Availability**, **Low latency**, **Partition tolerance**, and **high Scalability** cannot provide linearizability under CAP/PACELC constraints, because cross-datacenter coordination adds speed-of-light latency and stalls under partitions.
- **Causal Consistency Rules**: Enforces a partial order over operations respecting potential causality:
  1. **Execution thread**: If operation `a` precedes `b` in the same client thread, `a -> b`.
  2. **Reads-from**: If `b` reads a value written by `a`, `a -> b`.
  3. **Transitivity**: If `a -> b` and `b -> c`, then `a -> c`.
- **Causal+ (Convergent Conflict Handling)**: Extends causal consistency by requiring all replicas to resolve concurrent conflicting writes deterministically via an associative, commutative handler function (defaulting to last-writer-wins) so replicas eventually converge rather than diverging indefinitely.

### 2.2 Local Linearizability, Dependency Checks & COPS-GT

- **Local Datacenter Execution**: Within a single datacenter, COPS executes puts and gets in a local linearizable key-value store, keeping client operations local, non-blocking, and lock-free.
- **Asynchronous Causal Replication**: Client libraries track causal dependencies (prior writes and read versions); when a write replicates asynchronously to remote datacenters, the remote cluster verifies that all declared dependencies are committed locally before making the write visible.
- **COPS-GT (Get Transactions)**: Extends COPS with non-blocking, lock-free multi-key read transactions that return a causally consistent snapshot across multiple keys without cross-datacenter coordination.
- **Fundamental Limit**: Causal+ consistency cannot enforce global invariants across concurrent datacenters (such as preventing a bank balance from dropping below zero under simultaneous withdrawals in two regions).

## 3. Architecture & Operational Guardrails

| Hazard                                                            | Root Cause                                                                           | Guardrail                                                                                                           |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------- |
| Orphaned references (e.g., comment visible before post)           | Eventual consistency replicates writes out of causal order                           | Use Causal+ dependency tracking so dependent writes wait for prerequisite versions at remote clusters               |
| Permanent replica divergence on concurrent updates                | Causal consistency alone leaves concurrent writes unordered                          | Enforce associative, commutative convergent conflict handlers (Causal+) on every mutable key                        |
| Silent invariant violation (e.g., negative balance, double spend) | Applying Causal+ to workflows requiring global uniqueness or non-negative invariants | Route global-invariant mutations through a strongly consistent consensus/serializable layer instead of ALPS Causal+ |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Don't Settle for Eventual: Scalable Causal Consistency for Wide-Area Storage with COPS -- SOSP 2011](https://www.cs.cmu.edu/~dga/papers/cops-sosp2011-abstract.html)
- [Don't Settle for Eventual Consistency -- Communications of the ACM (2014)](https://www.cs.princeton.edu/~wlloyd/papers/causal-cacm14.pdf)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Orphaned references (e.g., comment visible before post) | Eventual consistency replicates writes out of causal order | Use Causal+ dependency tracking so dependent writes wait for prerequisite versions at remote clusters |
  | Permanent replica divergence on concurrent updates | Causal consistency alone leaves concurrent writes unordered | Enforce associative, commutative convergent conflict handlers (Causal+) on every mutable key |
