# Research Supplement: Merkle-CRDTs, Causal Broadcast, and List Interleaving (Track C: C22-C24)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track C (C22 Merkle-CRDTs and IPLD Merkle-DAGs, C23 Automerge columnar history and sync, C24 Loro and Fugue list CRDT interleaving avoidance)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

This supplement compares content-addressed causal replication models and modern sequence CRDT designs for ID's collaborative state synchronization:

1. How do Merkle-CRDTs embed causal delivery guarantees directly into a content-addressed Merkle-DAG rather than relying on transport-layer causal broadcast?
2. How does Automerge compress operation histories into columnar encodings and reconcile divergent heads with minimal round trips?
3. How do Loro and the Fugue algorithm eliminate forward and backward interleaving anomalies during concurrent text or list insertions?

## 2. Primary Source Findings

### 2.1 Merkle-CRDTs and IPLD Merkle-DAGs (C22)

Merkle-CRDTs combine Conflict-Free Replicated Data Types with content-addressed Merkle-DAGs (see [Merkle-CRDTs: Merkle-DAGs meet CRDTs](https://arxiv.org/abs/2004.00107)). Each update node carries a cryptographic hash linking to its causal parent nodes, so causal order is intrinsic to the data structure itself rather than delegated to a reliable broadcast layer.

IPLD provides the canonical data model and codec layer for representing hash-linked DAG nodes across heterogeneous storage and transport protocols (see [IPLD Documentation](https://ipld.io/docs/)).

Key properties for ID replication:

- **Self-verifying causal history**: Any peer can verify that all causal predecessors of an update are present simply by traversing parent CIDs; missing predecessors trigger targeted block fetches.
- **Transport agnosticism**: Because deduplication and causal ordering are derived from content hashes, updates can travel over gossip, HTTP relays, or offline file transfer without changing merge semantics.
- **Head exchange as frontier**: Exchanging the set of current DAG heads (tips) compactly summarizes replica state and bounds reconciliation to the symmetric difference between DAGs.

### 2.2 Automerge Columnar History and Sync (C23)

Automerge represents documents as an operation-based CRDT serialized into a compact columnar binary format (see [Automerge Documentation](https://automerge.org/docs/hello/)). Instead of storing one JSON object per edit, operation fields (actor IDs, counters, dependency hashes, and values) are grouped into typed columns compressed with run-length encoding and delta encoding.

Operational implications:

- **Fast cold load and compact snapshots**: Columnar storage keeps full edit history small enough to ship as a single document blob while still allowing incremental change chunks to be appended.
- **Bloom-filter sync protocol**: Peers exchange compact head hashes and bloom filters of known change hashes so they converge in a small number of round trips without transmitting full change lists.
- **Deterministic state reconstruction**: Any replica applying the same set of changes converges to the exact same document state regardless of arrival order.

### 2.3 Loro and Fugue List Interleaving Avoidance (C24)

Classic list CRDTs such as RGA or YATA can interleave characters when two users type multi-character words concurrently at the same position (especially during backward/prepend edits). The Fugue algorithm formalizes maximal non-interleaving for list CRDTs by organizing inserted elements into a tree with explicit left-origin and right-origin placement rules (see [The Art of the Fugue](https://arxiv.org/abs/2305.00583)).

Loro implements modern CRDT primitives including Fugue-based text, movable trees, and rich text annotations with replayable version vectors and shallow snapshots (see [Loro CRDT Documentation](https://loro.dev/docs)).

Key properties:

- **Non-interleaving guarantees**: Concurrent insertions at the same anchor remain grouped as contiguous runs rather than alternating character-by-character.
- **Shallow snapshots for long-lived documents**: Pruning old operation history behind a frontier snapshot bounds memory growth while preserving future mergeability for active peers.

## 3. Comparative Summary

| Approach            | Causal Encoding                       | Wire / Storage Representation       | Strengths                                         | Primary Trade-Off                                     |
| ------------------- | ------------------------------------- | ----------------------------------- | ------------------------------------------------- | ----------------------------------------------------- |
| Merkle-CRDTs / IPLD | Explicit parent CID hash links        | Content-addressed DAG blocks        | Transport-agnostic, self-verifying causal closure | Per-node hash overhead on very fine-grained edits     |
| Automerge           | Change DAG with actor + counter IDs   | Columnar run-length / delta binary  | Compact full history, low-round-trip bloom sync   | Tombstone and history accumulation without compaction |
| Loro / Fugue        | Tree-structured left/right origin IDs | Encoded op logs + shallow snapshots | Eliminates forward/backward text interleaving     | More intricate origin metadata than simple sequences  |

## 4. Design Takeaways for ID

1. **Use hash-linked frontiers for coarse sync envelopes**: Representing journal tips as Merkle-DAG heads gives ID transport-independent causal verification across local relays and peer links.
2. **Batch fine-grained edits into columnar chunks**: Grouping character or property mutations into columnar change blocks avoids paying one cryptographic hash per keystroke.
3. **Select Fugue-class semantics for collaborative text and ordered lists**: Adopting non-interleaving origin rules prevents garbled concurrent edits when offline peers reconnect.
4. **Plan shallow snapshot checkpoints**: Long-lived collaborative workspaces benefit from explicit history compaction boundaries so new joiners do not replay years of tombstones.

## 5. References

1. [Merkle-CRDTs: Merkle-DAGs meet CRDTs](https://arxiv.org/abs/2004.00107)
2. [IPLD Documentation](https://ipld.io/docs/)
3. [Automerge Documentation](https://automerge.org/docs/hello/)
4. [Loro CRDT Documentation](https://loro.dev/docs)
5. [The Art of the Fugue](https://arxiv.org/abs/2305.00583)
   | Approach | Causal Encoding | Wire / Storage Representation | Strengths | Primary Trade-Off |
   | --- | --- | --- | --- | --- |
   | Merkle-CRDTs / IPLD | Explicit parent CID hash links | Content-addressed DAG blocks | Transport-agnostic, self-verifying causal closure | Per-node hash overhead on very fine-grained edits |
   | Automerge | Change DAG with actor + counter IDs | Columnar run-length / delta binary | Compact full history, low-round-trip bloom sync | Tombstone and history accumulation without compaction |
   | Loro / Fugue | Tree-structured left/right origin IDs | Encoded op logs + shallow snapshots | Eliminates forward/backward text interleaving | More intricate origin metadata than simple sequences |
