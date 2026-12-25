# Research Supplement: OceanStore Global-Scale Persistent Storage (ASPLOS 2000)

- **Batch**: `21513-b349` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A463`-`A465`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: J. Kubiatowicz et al., _OceanStore: An Architecture for Global-Scale Persistent Storage_, ASPLOS IX, November 2000, pp. 190-201 -- https://doi.org/10.1145/378993.379239

## 1. Untrusted Infrastructure Model and AGUIDs (A463)

OceanStore was designed as a global-scale, nomadic persistent data utility spanning billions of objects across **untrusted** third-party servers. Its foundational design principles are:

- **Location-Independent Self-Certifying Identifiers**: Every persistent data object is named by an **Active Globally Unique Identifier (AGUID)** computed as a cryptographic hash of the owner's public key and a human-readable name. Individual immutable versions and data blocks are addressed by their cryptographic hash (**BGUID** / **VGUID**), forming a verifiable Merkle DAG (copy-on-write B-tree of read-only blocks).
- **End-to-End Encryption and Verification**: Because storage servers are untrusted, all user data is encrypted client-side before leaving the client, and every update carries a digital signature verifiable against the object's access control list (ACL).
- **Two-Layer Location & Routing (Tapestry)**: OceanStore combines a fast probabilistic attenuated Bloom-filter search for nearby cached replicas with a deterministic Plaxton/Tapestry prefix-routed overlay fallback that guarantees locating any object if it exists anywhere in the system.

## 2. Two-Tier Update Architecture and Byzantine Inner Ring (A464)

To reconcile strong consistency for writes with massive read scalability across untrusted nodes, OceanStore splits replicas into two tiers:

1. **Primary Tier (Inner Ring)**: A small, dynamic set of high-availability servers chosen per object that runs a **Byzantine Fault-Tolerant (BFT)** agreement protocol (requiring `3f + 1` replicas to tolerate `f` Byzantine faults). The inner ring serializes incoming signed updates, applies conflict-resolution predicates atomically, produces a new version hash (`VGUID`), and signs a **heartbeat certificate** mapping `(AGUID -> latest VGUID, version_seq, timestamp)`.
2. **Secondary Tier (Dissemination Tree)**: A large, fluid set of untrusted caching replicas organized into an application-level multicast dissemination tree rooted at the inner ring. Secondary replicas receive signed tentative updates optimistically (for low latency) followed by final BFT-committed heartbeats once the inner ring achieves quorum.

### Conflict Resolution via Predicated Updates

Updates are expressed as ordered lists of `(predicate, action)` pairs (inspired by Bayou). The inner ring evaluates predicates in order against the latest committed version and executes the first matching action, enabling offline/disconnected clients to submit rich conditional mutations without holding distributed locks.

## 3. Deep Archival Storage, Introspection, and Spec-Gen Invariants (A465)

- **Erasure-Coded Deep Archival Storage**: Committed immutable snapshots are split into `m`-of-`n` erasure-coded fragments (e.g., Reed-Solomon / Tornado codes) dispersed across geographically diverse archival servers. Any `m` surviving fragments reconstruct the full block, yielding dramatically higher durability per storage byte than simple replication.
- **Continuous Introspection**: Background monitors observe access patterns, cluster load, and link latencies to proactively migrate replicas, re-encode degrading archival fragments, and prefetch hot data closer to mobile clients.
- **Protocol & Consistency Test Targets**:
  1. Verify BFT inner-ring quorum requires `>= 2f + 1` matching signed votes out of `3f + 1` replicas before certifying a new `(AGUID -> VGUID)` heartbeat.
  2. Verify Merkle-DAG block verification rejects any secondary-tier block whose cryptographic hash does not match its parent `BGUID`/`VGUID`.
  3. Verify predicated update evaluation executes strictly the first satisfied `(predicate, action)` pair and aborts if none match.
  4. Verify `m`-of-`n` erasure coding reconstructs the exact original block from any `m` distinct fragments and fails cleanly with `< m` fragments.
- **Primary Source**: J. Kubiatowicz et al., _OceanStore: An Architecture for Global-Scale Persistent Storage_, ASPLOS IX, November 2000, pp. 190-201 -- https://doi.org/10.1145/378993.379239
