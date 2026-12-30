# BeeKEM — Causal Continuous Group Key Agreement & Concurrent Revocation

- **Slug**: `beekem-causal-cgka-concurrent-revocation`
- **Category**: `protocols-standards`
- **Lane**: `lane-2` (`decentralization-and-protocols`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [Keyhive & Subduction Local-First Causal E2EE](./keyhive-subduction-local-first-causal-e2ee.md)
  - [MLS (RFC 9420), BeeKEM & OpenMLS Decentralized Group E2EE (2026)](./mls-rfc9420-beekem-openmls-decentralized-group-e2ee-2026.md)
  - [Keyhive, BeeKEM & Keyline Causal E2EE](./keyhive-beekem-keyline-causal-e2ee.md)
  - [p2panda 0.8 Auth, CRDT Spaces & Discovery](./p2panda-08-auth-crdt-spaces-discovery.md)
  - [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)
  - [Security, Fail-Closed Isolation & Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## 1. Executive Summary

**BeeKEM** is Ink & Switch's causal **Continuous Group Key Agreement (CGKA)** protocol—implemented in Rust inside `keyhive_core` as the cryptographic engine of **Keyhive** (paired with the **Subduction** sync layer)—designed to deliver **forward secrecy (FS)** and **post-compromise security (PCS)** for local-first groups without a central Delivery Service. Whereas IETF **MLS (`RFC 9420`) TreeKEM** requires a totally ordered sequence of epochs (breaking or forking when offline peers concurrently add, remove, or rotate keys), BeeKEM models ratchet-tree updates as a **causal DAG** coupled with convergent capability delegation and revocation. When peers reconnect after an offline partition, concurrent additions, updates, and revocations merge deterministically via **tree blanking and resolution**—trading temporary O(k) resolution blowup during heavy concurrent revocations for coordination-free local-first availability. As of December 2026, `keyhive_core` and BeeKEM remain under active research/engineering development with ongoing notebook updates; no public independent 1.0 cryptographic audit completion has been announced, so production deployments must treat BeeKEM as a pre-1.0 protocol under active hardening.

## 2. Architecture, History & Evolution

1. **The Local-First E2EE Gap**: Local-first CRDTs (Automerge, Yjs, Loro) allow arbitrary offline edits and peer-to-peer convergence, but retrofitting group E2EE onto them runs head-first into a classic distributed-systems tension: standard **MLS (`RFC 9420`)** relies on a central **Delivery Service (DS)** to serialize commits into linear epochs (`e -> e+1`). If Alice and Bob are both offline and rotate keys or revoke Eve concurrently, linear TreeKEM cannot accept both commits without discarding one branch and re-encrypting.
2. **Prior Academic & P2P Art**:
   - **Causal TreeKEM** (Weidner et al., CCS 2021): Introduced the foundational idea of applying TreeKEM updates over a causal partial order (DAG) instead of a linear epoch chain, merging concurrent updates via deterministic conflict resolution.
   - **DCGKA / `p2panda-encryption`** (Feb 2025 announcement): Takes an explicit peer-perspective approach for decentralized P2P networks with long offline partitions and out-of-order delivery, tolerating temporary forked group views and tracking pending states until missing causal dependencies arrive ([p2panda Group Encryption](https://p2panda.org/2025/02/24/group-encryption.html)).
3. **Keyhive & BeeKEM (`2025–2026`)**: Ink & Switch renamed Beehive to **Keyhive** in February 2025 and evolved its sync companion from Beelay to **Subduction**. BeeKEM serves as Keyhive's CGKA layer (`keyhive_core`, with `keyhive_wasm` TypeScript bindings), tightly coupled to Keyhive's signed **convergent capabilities** so that revoking a member's read/write capability or a relay's access automatically triggers BeeKEM key-tree blanking and rotation ([Keyhive Dev Notebook](https://www.inkandswitch.com/keyhive/notebook/), [OpenHaven Keyhive Overview](https://openhaven.net/protocols/keyhive/)).

## 3. Mechanics, State Model & Concurrent Revocation

### Ratchet Tree Over a Causal DAG

- **Leaf & Direct-Path Structure**: Like TreeKEM, BeeKEM arranges group members (devices/agents) at the leaves of a binary ratchet tree, where each internal node holds an HPKE/KEM key pair derived from its children's path secrets. Encrypting a new group secret to an unblanked tree costs **O(log N)** ciphertexts along the copath.
- **Causal Operations vs. Linear Epochs**: Instead of referencing a single linear epoch integer, each BeeKEM operation (Add, Update, Remove/Revoke) references its causal predecessor hashes in the Keyhive operation DAG. Multiple concurrent operations can sit at the DAG frontier simultaneously without rejecting peers' offline work.
- **Coordination-Free Revocation & Tree Blanking**:
  - When member `A` revokes member `R`, `R`'s leaf and all ancestor nodes on `R`'s direct path to the root are **blanked** (cleared), because `R` previously knew those path secrets.
  - Because `A` and `B` may concurrently revoke `R` and `S` while partitioned, the merged causal state blanks the union of affected direct paths.
  - Subsequent encryptions must encrypt to the **resolution** of each blanked copath node (the highest unblanked descendants below the blank). As unrevoked members perform future updates, their new path secrets repopulate (heal) the blanked internal nodes, restoring O(log N) efficiency and **post-compromise security (PCS)**.
- **Capability Coupling**: In Keyhive, authorization (who is allowed to read/write) is modeled as a convergent capability DAG rather than an imperative admin list. A revocation event (including revoking an untrusted relay or compromised device) acts as the coupling point that forces a BeeKEM rotation so newly authored CRDT operations are encrypted under a fresh PCS key unavailable to the revoked principal.

## 4. Trade-Offs, Overhead & Failure Modes

| Protocol                            | Ordering Model                                             | Concurrent Offline Add/Revoke                 | Communication Cost (Steady State / Concurrent Revoke)                                       | Audit / Standards Maturity (Late 2026)                                                        |
| ----------------------------------- | ---------------------------------------------------------- | --------------------------------------------- | ------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| **IETF MLS (`RFC 9420` TreeKEM)**   | Strictly linear epochs (requires Delivery Service)         | Rejected / must rebase onto winning epoch     | O(log N) steady; single-winner serializes blanks                                            | IETF RFC standard; multiple audited implementations (e.g., OpenMLS)                           |
| **BeeKEM (`keyhive_core`)**         | Causal DAG + convergent capabilities                       | Native; merges via tree blanking & resolution | O(log N) healed; degrades toward O(N) under heavy unhealed blanking                         | Active Ink & Switch R&D (`keyhive_core` / `keyhive_wasm`); pre-1.0, no public 1.0 audit       |
| **Causal TreeKEM (Weidner et al.)** | Causal DAG over ratchet tree                               | Native; deterministic conflict merge          | O(log N) healed; O(k log N) to O(N) on wide concurrent blanking                             | Academic protocol & formal security analysis; limited production crates                       |
| **`p2panda-encryption` (DCGKA)**    | Peer-local causal partial order (tolerant of forked views) | Native; tracks pending/out-of-order states    | O(N) per-member control messages in basic DCGKA (optimized for small-to-medium collectives) | Open-source Rust crate (`p2panda-encryption`, 2025+); specialized for small/medium P2P groups |

### Key Failure Modes & Security Edge Cases

1. **Resolution Blowup (Blanking Storms)**: If many members are revoked concurrently—or if passive/offline members rarely send updates to heal blanked internal nodes—the ratchet tree degenerates toward a flat list of leaves, pushing update/encrypt cost from O(log N) to **O(N)** ciphertexts per rotation.
2. **Concurrent Mutual Removal / Partitioned Leaks**: During an offline partition, if Alice revokes Bob while Bob (unaware) still holds the pre-partition key, Bob can still decrypt any messages Alice encrypted _before_ her revocation took effect, and any concurrent messages from Carol who had not yet seen Alice's revocation. Local-first CGKA guarantees **eventual PCS after causal delivery**, not instantaneous global revocation during partitions.
3. **Out-of-Order Causal Buffering & DoS**: Because BeeKEM operations form a DAG, peers must buffer out-of-order operations whose causal parents have not yet arrived (the same "pending state" hazard noted by `p2panda`). Unbounded pending buffers are a memory-exhaustion vector unless bounded and authenticated by capability signatures first.
4. **Metadata & Graph Leakage**: Even when payloads are E2EE, the causal DAG structure (operation timestamps, author public keys, membership graph size) can leak social/access patterns to untrusted relays unless paired with blinded relay framing or padding.

## 5. Cross-Platform, Wasm & Android Implications

- **Rust + WebAssembly (`keyhive_core` / `keyhive_wasm`)**: Keyhive is authored in Rust with first-class `keyhive_wasm` TypeScript bindings, enabling identical BeeKEM DAG validation and ratchet-tree state transitions across native Linux/macOS/Windows binaries, browser web apps, and Cloudflare/edge-synced local-first clients.
- **Android / Mobile Battery & Offline Churn**: Mobile devices spend long stretches asleep or offline—precisely the regime where linear MLS stalls and BeeKEM's causal DAG shines. However, on mobile clients joining large groups with heavy historical blanking, incremental sync and bounded pending-DAG storage are essential to avoid OOM or slow cold-start catch-up.

## 6. Verification Status: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts (Primary Sources)**:
  - BeeKEM is Ink & Switch's causal CGKA protocol in `keyhive_core` (with `keyhive_wasm` bindings), providing coordination-free revocation via convergent capabilities and BeeKEM tree blanking where a revoked member's leaf and path are blanked ([Keyhive Dev Notebook, Dec 9, 2026](https://www.inkandswitch.com/keyhive/notebook/), [OpenHaven Keyhive Protocol Summary](https://openhaven.net/protocols/keyhive/)).
  - Ink & Switch's Keyhive Dev Notebook remained actively updated through December 2026 discussing BeeKEM's exact cryptographic properties relative to TreeKEM ([Keyhive Dev Notebook](https://www.inkandswitch.com/keyhive/notebook/)).
  - `p2panda-encryption` (announced February 24, 2025) addresses the same local-first P2P problem space—out-of-order delivery, pending states, and locally verified potentially forked group membership without a central authority ([p2panda Group Encryption](https://p2panda.org/2025/02/24/group-encryption.html)).
  - External research notes highlight relay revocation coupling directly to BeeKEM key rotation in Keyhive/Subduction ([Deadbolt Ink & Switch Research Notes, Oct 2026](https://github.com/anomalyco/deadbolt/blob/dev/docs/research/01-inkandswitch.md)).
- **Vendor / Research Claims**:
  - BeeKEM aims to preserve TreeKEM-like O(log N) steady-state scaling while tolerating arbitrary offline partitions and concurrent group mutations.
- **Speculation / Open Local Verification**:
  - Formal mechanized proof and independent third-party 1.0 cryptographic audit status of `keyhive_core`'s BeeKEM implementation remain unconfirmed publicly as of December 2026; do not treat `keyhive_core` as audited production crypto without verifying an official audit report.
  - Concrete blanking/resolution latency benchmarks on 50–500 device groups comparing `keyhive_core` vs. `p2panda-encryption` vs. `OpenMLS` have **not** been executed locally yet.

## 7. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`id` (Local-First Sync & Shared Spaces, `#20785`)**: `id` is built for offline-first P2P collaboration over `Iroh`. BeeKEM's causal DAG model fits `id`'s fail-closed, no-central-Delivery-Service architecture far better than linear MLS for small-to-medium collaborative spaces—provided `id` isolates the CGKA behind a pluggable trait so it can track `keyhive_core` toward a formal audit (or use `OpenMLS` where a `Fleet` coordinator can act as an optional Delivery Service).
- **`Fleet` & `Super`**: For homelab `Fleet` node-to-node secrets where a central coordinator _does_ exist, standard audited TLS/WireGuard/MLS-style rotation is simpler and lower risk than causal CGKA; BeeKEM is specifically valuable when _user devices_ (laptops, Android phones, offline browsers) mutate shared `id` workspaces asynchronously.
- **`Launchpad` & `Roc`**: `keyhive_wasm` demonstrates that causal CGKA state machines compile cleanly to Wasm—matching `Launchpad`'s browser-first UX and offering a clean pure-state-transition model compatible with `Roc` host capability boundaries.

## 8. Primary Citations

1. [Ink & Switch — Keyhive: Local-First Access Control (Dev Notebook, updated Dec 9, 2026)](https://www.inkandswitch.com/keyhive/notebook/)
2. [OpenHaven — Keyhive Protocol Overview (`keyhive_core`, `keyhive_wasm`, BeeKEM Tree Blanking, Sep 14, 2026)](https://openhaven.net/protocols/keyhive/)
3. [p2panda — Local-First Group- and Message Encryption in `p2panda` (Feb 24, 2025)](https://p2panda.org/2025/02/24/group-encryption.html)
4. [Deadbolt Research Notes — Ink & Switch (`Keyhive`, `BeeKEM`, `Subduction` Relay Revocation Coupling, Oct 31, 2026)](https://github.com/anomalyco/deadbolt/blob/dev/docs/research/01-inkandswitch.md)
