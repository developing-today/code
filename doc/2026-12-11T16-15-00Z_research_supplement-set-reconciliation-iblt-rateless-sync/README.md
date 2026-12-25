# Research Supplement: Set Reconciliation -- IBLTs, Rateless IBLTs, and Negentropy (Track C: C28-C30)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track C (C28 Invertible Bloom Lookup Tables, C29 Rateless IBLTs for unknown symmetric differences, C30 Negentropy range-based fingerprint reconciliation)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

When two ID peers reconnect after an offline period, they hold overlapping sets of content-addressed events or blobs and want to discover the exact symmetric difference using minimal bandwidth and round trips:

1. How do Invertible Bloom Lookup Tables (IBLTs) recover missing item IDs directly in O(d) space without transmitting the full set of size N?
2. How do Rateless IBLTs (RIBLTs) remove the need to guess the difference size `d` in advance?
3. How does Negentropy reconcile arbitrary sorted `(timestamp, id)` sets in logarithmic round trips using range fingerprints without maintaining a persistent Merkle tree?

## 2. Primary Source Findings

### 2.1 Invertible Bloom Lookup Tables (C28)

Standard Bloom filters test set membership probabilistically but cannot list the elements they contain (see [Bloom Filter Overview](https://en.wikipedia.org/wiki/Bloom_filter)). Invertible Bloom Lookup Tables (IBLTs) extend each bucket with a count, an XOR sum of keys (`keySum`), and an XOR sum of key hashes (`hashSum`) (see [Invertible Bloom Lookup Tables](https://arxiv.org/abs/1101.2245)).

- **Single-round subtraction**: Peer A sends its IBLT to Peer B; Peer B subtracts its own IBLT bucket-by-bucket. Common elements cancel out completely, leaving only the symmetric difference `d`. If the IBLT was sized slightly above `d` (roughly `1.3x-1.5x`), peeling pure cells (`count == +1` or `-1`) recovers all missing IDs in one round trip.
- **Sizing hazard**: If the actual difference exceeds the fixed table capacity, peeling stalls and peers must retry with a larger table.

### 2.2 Rateless IBLTs (C29)

Rateless IBLTs (RIBLTs) eliminate the sizing guess by generating an infinite stream of coded IBLT symbols deterministically from the local set (see [Practical Rateless Set Reconciliation](https://arxiv.org/abs/2402.02668)).

- **Adaptive streaming**: The sender streams coded symbols incrementally; the receiver subtracts its own corresponding symbols and attempts peeling after each small batch, stopping the instant decoding succeeds.
- **Near-optimal bandwidth**: Communication overhead stays within a small constant factor (~1.35x-1.7x) of the true symmetric difference `d` across differences ranging from 1 item to millions of items, with zero prior difference-size estimation.

### 2.3 Negentropy Range-Based Reconciliation (C30)

Merkle search trees provide logarithmic reconciliation but require maintaining tree structure on every insert (see [Merkle Tree Overview](https://en.wikipedia.org/wiki/Merkle_tree)). Negentropy reconciles sorted lists of `(timestamp, id)` items directly over flat B-tree/SQLite indexes using recursive range splitting and additive XOR/modular fingerprints (see [hoytech/negentropy Repository](https://github.com/hoytech/negentropy)).

- **Zero persistent tree overhead**: Range fingerprints are computed on demand over sorted index ranges; identical subranges skip in a single 16-byte fingerprint, while differing subranges split recursively until small enough to send raw IDs.

## 3. Comparative Summary

| Algorithm             | Round Trips          | Communication Overhead           | Persistent Index Required         | Best Fit in ID                          |
| --------------------- | -------------------- | -------------------------------- | --------------------------------- | --------------------------------------- |
| Fixed IBLT            | 1 (if sized right)   | ~1.5x `d` (fails if under-sized) | None (linear scan or incremental) | Known small-diff gossip bursts          |
| Rateless IBLT (RIBLT) | 1 streaming exchange | ~1.35x-1.7x `d` (adaptive)       | None (streamed on demand)         | General P2P journal/blob catch-up       |
| Negentropy            | O(log N)             | Small fingerprint + `d` IDs      | Sorted `(ts, id)` B-tree          | Relay-to-client time-ordered event sync |

## 4. Design Takeaways for ID

1. **Prefer Negentropy or Merkle range fingerprints over fixed-size IBLTs when backed by sorted storage**: When ID already stores events indexed by `(timestamp, hash)`, range-based fingerprinting avoids guessing diff sizes and handles huge divergence cleanly.
2. **Evaluate Rateless IBLTs for high-latency peer links**: On mobile or satellite links where each extra round trip costs hundreds of milliseconds, RIBLT's single-stream convergence outperforms multi-round tree bisection.
3. **Separate reconciliation (ID discovery) from payload transfer**: Reconciling 32-byte content IDs first lets peers deduplicate and prioritize which blobs to fetch.

## 5. References

1. [Invertible Bloom Lookup Tables (arXiv:1101.2245)](https://arxiv.org/abs/1101.2245)
2. [Practical Rateless Set Reconciliation (arXiv:2402.02668)](https://arxiv.org/abs/2402.02668)
3. [hoytech/negentropy Repository](https://github.com/hoytech/negentropy)
4. [Bloom Filter Overview](https://en.wikipedia.org/wiki/Bloom_filter)
5. [Merkle Tree Overview](https://en.wikipedia.org/wiki/Merkle_tree)
   | Algorithm | Round Trips | Communication Overhead | Persistent Index Required | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | Fixed IBLT | 1 (if sized right) | ~1.5x `d` (fails if under-sized) | None (linear scan or incremental) | Known small-diff gossip bursts |
   | Rateless IBLT (RIBLT) | 1 streaming exchange | ~1.35x-1.7x `d` (adaptive) | None (streamed on demand) | General P2P journal/blob catch-up |
   | Negentropy | O(log N) | Small fingerprint + `d` IDs | Sorted `(ts, id)` B-tree | Relay-to-client time-ordered event sync |
