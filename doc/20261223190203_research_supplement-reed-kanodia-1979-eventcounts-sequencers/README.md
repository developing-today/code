# Reed and Kanodia (1979): Synchronization with Eventcounts and Sequencers

- **Track / Cells**: Track A (`A793-A795`)
- **Batch**: `21513-b597` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [Reed & Kanodia (1979), Communications of the ACM](https://dl.acm.org/doi/10.1145/359060.359076)

## 1. Motivation: Separating Ordering from Mutual Exclusion

Classical synchronization primitives -- Dijkstra's semaphores and Hoare's monitors -- couple **event ordering** (signaling that a step has happened) with **mutual exclusion** (blocking all other access to shared state). David P. Reed and Rajendra K. Kanodia's 1979 CACM paper demonstrated that this coupling is unnecessary and introduces two serious drawbacks:

1. **Reduced concurrency**: Readers observing progress or consistent snapshots are forced to acquire mutual-exclusion locks even when no write conflict exists.
2. **Covert timing/signaling channels in secure systems**: In multilevel security (MLS) systems, allowing a low-clearance reader to lock a resource shared with a high-clearance writer creates a bidirectional covert channel (the reader can delay the writer).

Reed and Kanodia introduce two orthogonal, monotonic primitives -- **Eventcounts** and **Sequencers** -- that express synchronization directly in terms of event histories without requiring mutual exclusion for observation.

## 2. The Two Primitives

### 2.1 Eventcount (`E`)

An eventcount is a monotonically non-decreasing integer initialized to `0`, representing the number of occurrences of a particular class of events. It supports three operations:

- **`advance(E)`**: Atomically increments `E` by `1`, signaling that a new event has occurred.
- **`read(E)`**: Returns a lower-bound observation of `E`'s value (guaranteed to be at least the value of `E` before `read(E)` started, and at most the value when `read(E)` finishes -- concurrent `advance` calls need not block `read`).
- **`await(E, v)`**: Blocks the calling process until `E >= v`.

### 2.2 Sequencer (`S`)

When multiple competing producers or writers must establish a **total order** among themselves (arbitration), an eventcount alone is insufficient. A **sequencer** `S` (initialized to `0`) provides a single atomic operation:

- **`ticket(S)`**: Atomically returns the current integer value of `S` and increments `S` by `1` (equivalent to atomic `fetch_add(1)`).

## 3. Canonical Patterns Without Locks

### 3.1 Single-Producer / Single-Consumer Bounded Buffer (`N` slots)

Using two eventcounts `In` (items written) and `Out` (items consumed):

- **Producer**: For item `i = 1, 2, ...`, calls `await(Out, i - N)`, writes slot `buffer[i mod N]`, then calls `advance(In)`.
- **Consumer**: For item `i = 1, 2, ...`, calls `await(In, i)`, reads slot `buffer[i mod N]`, then calls `advance(Out)`.
- Zero mutual-exclusion locks are acquired; producer and consumer operate concurrently on disjoint slots.

### 3.2 Multiple-Producer Bounded Buffer

Adding a sequencer `T`: each producer executes `t = ticket(T)`, waits for its turn (`await(Out, t - N)` and `await(In, t - 1)`), writes `buffer[t mod N]`, and calls `advance(In)`.

### 3.3 Lock-Free Consistent Readers (Seqlock Precursor)

A writer brackets updates with two eventcounts (`Started` and `Completed`): `advance(Started)`, mutate data, `advance(Completed)`. A reader calls `v = read(Completed)`, reads the data, and checks `read(Started) == v`; if unequal, a concurrent write overlapped and the reader retries. This exact pattern is the direct ancestor of Linux's **seqlock** and modern epoch/version-counter schemes.

## 4. Enduring Systems Relevance

- **Modern lock-free ring buffers and LMAX Disruptor**: Monotonic sequence counters (`In`/`Out` cursors) and atomic `fetch_add` tickets are direct descendants of Reed & Kanodia's eventcounts and sequencers.
- **Unidirectional information flow**: Readers using `read`/`await` on an eventcount never modify state observable by the writer, preserving strict one-way security isolation.

## 5. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary ACM DOI URL resolves (`https://dl.acm.org/doi/10.1145/359060.359076`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
