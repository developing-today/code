# Attiya, Bar-Noy, and Dolev (1995) -- Sharing Memory Robustly in Message-Passing Systems (ABD)

- **Batch**: `21513-b531` (`offset-producer-seat`, Track A, cells `A706-A708`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Hagit Attiya, Amotz Bar-Noy, and Danny Dolev, "Sharing Memory Robustly in Message-Passing Systems", _Journal of the ACM (JACM)_, Vol. 42, No. 1, January 1995, pp. 124-142 (`https://dl.acm.org/doi/10.1145/200836.200869`)

## 1. Core Thesis and Significance

Attiya, Bar-Noy, and Dolev (1995) -- widely known as **ABD** -- proved that wait-free linearizable (atomic) read/write shared memory can be emulated over an asynchronous message-passing network subject to crash failures if and only if a strict majority of processes remain correct ($f < n/2$, i.e., $n \ge 2f + 1$).

Unlike consensus, which is impossible deterministically in asynchronous networks with even a single crash failure (FLP 1985), ABD demonstrates that atomic register semantics do **not** require consensus, leader election, or synchrony assumptions. Every read and write terminates in a bounded number of asynchronous message round-trips as long as a majority of replicas are responsive.

## 2. Protocol Mechanics (SWMR and MWMR)

Each replica $p_i$ stores a local tuple `(val, ts)` where `ts` is a totally ordered logical timestamp (for Multi-Writer Multi-Reader / MWMR, a pair `(seq, writer_id)` ordered lexicographically).

### 2.1 Write Operation (`write(v)`)

1. **Query Phase (MWMR only; skipped in SWMR)**: The writer broadcasts `READ_TS` to all $n$ replicas, waits for replies from a majority ($\lfloor n/2 \rfloor + 1$), and picks `new_ts = (max_seq + 1, writer_id)`. (A Single-Writer process simply increments its local counter.)
2. **Write Phase**: The writer broadcasts `WRITE(v, new_ts)` to all $n$ replicas. Each replica updates `(val, ts)` if `new_ts > ts` and sends `ACK`. The writer completes once a majority of replicas acknowledge.

### 2.2 Read Operation (`read()`)

1. **Read Phase**: The reader broadcasts `READ` to all $n$ replicas, collects `(val, ts)` pairs from a majority, and selects `(v_max, ts_max)` with the highest timestamp.
2. **Write-Back Phase (Critical for Linearizability)**: Before returning `v_max`, the reader broadcasts `WRITE(v_max, ts_max)` to all $n$ replicas and waits for a majority of `ACK`s.

### Why Read Write-Back Is Mandatory

Suppose a writer crashes partway through its Write Phase after updating only 1 of 3 replicas with `(v2, ts=2)`. Reader R1 queries a majority containing that updated replica, sees `v2`, and returns `v2`. Without the Write-Back Phase, a subsequent Reader R2 could query the other two replicas (still holding `(v1, ts=1)`) and return the stale value `v1`, violating linearizability (new-old inversion). Write-back guarantees that before R1 returns `v2`, a full majority holds `ts >= 2`, so any later majority intersection must observe `ts >= 2`.

## 3. Resilience Bound and Cost Profile

| Property             | ABD Guarantee                                                                      |
| -------------------- | ---------------------------------------------------------------------------------- |
| Fault Model          | Asynchronous message-passing, crash-stop failures                                  |
| Resilience Threshold | Optimal $f < n/2$ ($n \ge 2f + 1$)                                                 |
| Consistency          | Linearizable (atomic) read/write registers                                         |
| Liveness             | Wait-free (every non-faulty client completes regardless of other clients crashing) |
| SWMR Round Trips     | Write: 1 RTT; Read: 2 RTTs (Read + Write-Back)                                     |
| MWMR Round Trips     | Write: 2 RTTs (Query + Write); Read: 2 RTTs (Read + Write-Back)                    |

## 4. Modern Systems Relevance

- **Quorum Key-Value Stores**: Read-repair mechanisms in Dynamo-style stores and Cassandra (`QUORUM` reads/writes) are direct descendants of ABD's quorum intersection and read write-back pattern.
- **Reconfiguration & Dynamic Quorums**: Later systems such as RAMBO (Lynch & Shvartsman) and DynaStore build dynamic membership reconfiguration atop ABD-style two-phase quorum registers.
- **Single-Round Read Optimizations**: When a reader observes that a full majority already agrees on `(v_max, ts_max)` during Phase 1 (the common uncontended case), the Write-Back Phase can be safely elided without breaking linearizability.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify ACM Digital Library DOI (`https://dl.acm.org/doi/10.1145/200836.200869`), and confirm protocol phase counts and resilience bounds match the JACM 1995 paper.
