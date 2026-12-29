# Keyhive & Subduction (Causal Group Encryption & Capability-Based Local-First Sync)

- **Status:** `deep-research-complete` (`r2`)
- **Category:** `protocol-standard`
- **Lane:** `lane-2` (`decentralization-protocols`)
- **Tracking Issue(s):** `#20785`, `#27943`, `#28444`
- **Related Entries:** [`p2panda-local-first-sync-stack.md`](p2panda-local-first-sync-stack.md), [`keyhive-subduction-local-first-causal-e2ee.md`](keyhive-subduction-local-first-causal-e2ee.md), [`../crosscutting/offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md), [`../software-tools/iroh.md`](../software-tools/iroh.md), [`../software-tools/loro-shallow-snapshots-and-movable-trees-vs-automerge-for-id.md`](../software-tools/loro-shallow-snapshots-and-movable-trees-vs-automerge-for-id.md)
- **Last Updated:** `2026-12-28`
- **Next Refresh:** `2027-03-28`

## 1. Executive Summary & Positioning

**Keyhive** and **Subduction** (developed by Ink & Switch alongside Automerge) form a co-designed, trust-minimized local-first security and synchronization stack. **Keyhive** handles decentralized, offline-capable authorization and **Continuous Group Key Agreement (CGKA)** without a trusted central auth server, while **Subduction** (evolved from the earlier `Beelay` prototype and paired with `Sedimentree`) provides the server-blind sync engine powering the late-2026 `automerge-repo 3.0` alpha ([This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/); [Keyhive Design README](https://github.com/inkandswitch/keyhive/blob/main/design/README.md)).

For `id`'s private document spaces (`#27943`), Keyhive + Subduction represents the closest end-to-end blueprint for "Signal-grade E2EE for collaborative documents"—deliberately trading away chat-style forward secrecy in exchange for readable document history and logarithmic post-compromise revocation (`17` encryptions for `100,000` members). However, because the Rust/JS crates (`keyhive_core` `v0.10.0`, `@keyhive/keyhive` `v0.6.0`, `automerge-repo` `3.0` alpha) remain **pre-audit and API-evolving**, `id` must treat them as an integration target behind a clean auth/sync trait rather than shipping un-audited crypto to production vaults today.

## 2. Historical Evolution (2024–2026)

1. **Keyhive Notebook & Convergent Capabilities (Sep 2024 – Jan 2025)**: Ink & Switch published the foundational Keyhive design introducing convergent capabilities ("concap"), transitive groups (modeling teams and multi-device users behind a proxy identity), and **BeeKEM** (a concurrent, partition-tolerant variant of TreeKEM) ([Keyhive Notebook 01](https://www.inkandswitch.com/keyhive/notebook/01/); [Keyhive Notebook](https://www.inkandswitch.com/keyhive/notebook/)).
2. **Beelay -> Subduction & Sedimentree (2025–2026)**: The initial encrypted sync prototype (`Beelay`) evolved into **Subduction** and the **Sedimentree** storage/sync abstraction, decoupling network and storage adapters from `automerge-repo` (`automerge-repo 3.0` alpha).
3. **Keyhive `0.6.0` / `keyhive_core 0.10.0` Milestone (Nov 2026)**: Landed four major architectural upgrades:
   - **Keyline**: A streamlined state-based CRDT authority graph for delegations and revocations.
   - **Causal Encryption**: Per-chunk encryption keys that embed predecessor keys so members can read causal history without leaking sibling/future keys.
   - **Canonical Custom Codec**: Deterministic binary encoding heading toward a stable wire format.
   - **Removal of "World Public" User (`#284`)**: Eliminated a special-cased well-known public member that created a relay DoS vector (anyone could impersonate the public user to scrape every public document on a sync server) ([Automerge Nov 2026 Blog](https://automerge.org/blog/2026-november/)).

## 3. Architecture, Protocols & Cryptographic State Model

### 3.1 Four Layered Primitives

As documented in [`inkandswitch/keyhive/design/README.md`](https://github.com/inkandswitch/keyhive/blob/main/design/README.md):

1. **Keyline (Authority Graph CRDT)**: Capabilities flow monotonically narrower from resource -> owner -> delegatee. Writing requires attaching a signed change plus its valid delegation chain; revoking cuts an edge in the state-based CRDT graph. Relays can be granted a restricted `Relay` capability—proving permission to store/serve encrypted envelopes (preventing unauthenticated scraping) while never becoming a BeeKEM leaf and never holding decryption keys.
2. **BeeKEM (Concurrent TreeKEM CGKA)**: Group members occupy leaves of a binary ratchet tree whose root secret is the group key. On revocation or key rotation, a member generates fresh secrets along its leaf-to-root path and encrypts each new parent secret once to its sibling subtree—achieving `O(log N)` update cost (e.g., `3` encryptions for `8` members; `17` encryptions for `100,000` members). Under offline partitions, concurrent path updates produce **conflict keys** that converge deterministically when peers reconnect.
3. **Causal Encryption (Post-Compromise Security Without Theatre Forward Secrecy)**: Unlike Signal/MLS chat where forward secrecy destroys old keys after reading, collaborative documents require newly authorized or returning members to read historical state. Keyhive deliberately **forgoes forward secrecy** and focuses on **post-compromise security (PCS)**: once a member is revoked and the group rotates, the revoked peer cannot decrypt _new_ epochs, while honestly acknowledging they already saw prior plaintext ([Automerge Nov 2026 Blog](https://automerge.org/blog/2026-november/)).
4. **Subduction & Sedimentree Sync Layer**: Sync messages are Ed25519-signed and timestamp-windowed (e.g., 5-minute validity window with clock-skew adjustment) to mitigate person-in-the-middle and replay attacks. Sync proceeds in three phases: (a) reconcile Keyhive membership/Keyline graph, (b) reconcile accessible document collection inventory, and (c) sync encrypted causal chunks per document.

### 3.2 Comparative Landscape: Keyhive vs. IETF MLS (RFC 9420) vs. `p2panda` DCGKA vs. Willow Meadowcap

| Protocol / Stack                                                                               | Authority & Ordering Model                              | Offline Concurrent Revocation                                                                  | Forward Secrecy (FS) & PCS                                             | Transport Independence                                                  | Audit & Maturity Status (Late 2026)                                                                                                                 |
| ---------------------------------------------------------------------------------------------- | ------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | ----------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Keyhive + Subduction** (Ink & Switch)                                                        | Decentralized Keyline CRDT + BeeKEM                     | Native conflict-key resolution; concurrent mutual admin revocation remains an active edge case | **PCS yes; FS deliberately omitted** (document history stays readable) | High (Subduction/Sedimentree adapters; runnable over QUIC/WebSocket/DO) | Pre-audit (`keyhive_core 0.10.0`, `@keyhive/keyhive 0.6.0`, `automerge-repo 3.0` alpha)                                                             |
| **IETF MLS (`RFC 9420`)** ([IETF Datatracker](https://datatracker.ietf.org/doc/rfc9420/))      | Delivery Service linearizes `Commit` epochs strictly    | Poor without central Delivery Service; concurrent commits fork epochs                          | **Both FS and PCS** via per-epoch ratchet trees                        | Delivery Service required for total order of Commits                    | Mature IETF Proposed Standard (July 2023); multiple audited Rust crates (`OpenMLS`)                                                                 |
| **`p2panda-auth` + `p2panda-encryption` / `p2panda-spaces`** ([p2panda](https://p2panda.org/)) | Decentralized DCGKA + offline-first Access Control CRDT | Native tolerance for forked groups and out-of-order P2P delivery                               | **PCS + optional FS** (configurable for messaging vs. data spaces)     | Fully data-type & transport agnostic (`p2panda-net` / `Iroh`)           | Active Rust crates; NLNet-funded with Radically Open Security audit pipeline ([p2panda Blog](https://p2panda.org/2025/02/24/group-encryption.html)) |
| **Willow + Meadowcap**                                                                         | Capability-based subspace delegation over 3D data model | Capability attenuation & sync without central authority                                        | Separate transport/payload encryption                                  | Designed for delay-tolerant P2P sync                                    | Specification-driven; Rust `v0.8.x` ecosystem; active 2026 collaboration with `p2panda`                                                             |

## 4. Failure Modes, Security Boundaries & Operational Risks

1. **Relay Metadata Leakage**: As Ink & Switch notes upfront, a Subduction relay cannot read document plaintext, **but it still observes payload sizes, sync timing, and which peers belong to which group** unless mitigated by padding, cover traffic, or onion/mix routing.
2. **Concurrent Mutual Admin Revocation & Back-Dated Operations**: If Admin A and Admin B go offline and revoke each other simultaneously—or if a compromised peer back-dates a malicious write before its revocation timestamp—resolving causal authority deterministically without locking out legitimate users requires careful Keyline tie-breaking rules.
3. **Clock-Skew & Replay Window Sensitivity**: Subduction's timestamp-windowed replay defense (e.g., 5 minutes plus clock-skew grace) can falsely reject legitimate sync handshakes from mobile/embedded devices with badly drifted RTC clocks if clock-drift negotiation fails.
4. **Pre-Audit Cryptographic Risk**: Ink & Switch explicitly warns that Keyhive's code has unstable APIs and has **not yet undergone an independent security audit**. Shipping un-audited custom CGKA/causal encryption for sensitive user credentials or regulated enterprise data violates fail-closed security policy.

## 5. Epistemic Audit: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - IETF MLS (`RFC 9420`, July 2023) provides asynchronous group key establishment with both FS and PCS using binary ratchet trees, relying on serialized epoch `Commit` transitions ([RFC 9420](https://datatracker.ietf.org/doc/rfc9420/)).
  - Keyhive `0.6.0` (`keyhive_core 0.10.0`) implements Keyline (authority CRDT), BeeKEM (concurrent TreeKEM with `O(log N)` rotations—3 encryptions for 8 members, 17 for 100,000), causal encryption (deliberately omitting FS while preserving PCS), a canonical codec, and removed the "World Public" DoS vector (`#284`); `automerge-repo 3.0` alpha runs on Subduction + Sedimentree ([Automerge Nov 2026 Blog](https://automerge.org/blog/2026-november/)).
  - `p2panda-encryption` and `p2panda-auth` target generic, transport-agnostic offline-first group encryption with PCS and optional FS, supported by NLNet with an audit planned via Radically Open Security ([p2panda Group Encryption Blog](https://p2panda.org/2025/02/24/group-encryption.html)).
- **Vendor / Design Claims**:
  - Keyhive's stated scalability target is tens of thousands of documents, millions of readers, thousands of writers, and hundreds of admins ([Keyhive Notebook 01](https://www.inkandswitch.com/keyhive/notebook/01/)). Independent stress benchmarks at that scale are not yet published.
- **Speculation & Open Integration Questions**:
  - Running Subduction's Sedimentree sync transport over `Iroh` QUIC bidirectional streams (for P2P sync) and Cloudflare Durable Object WebSockets (as a dumb `Relay`-capability envelope store) looks architecturally clean, but requires validating Rust crate Wasm bundle overhead (`keyhive_core` + `automerge`) and confirming whether `p2panda-encryption` reaches audited `1.0` readiness before `keyhive_core`.

## 6. Cross-Platform, Wasm & Android Implications

- **Shared Rust Core (`keyhive_core` / `p2panda-encryption`)**: Both Keyhive and `p2panda` are written in Rust and target native (`x86_64`, `aarch64` Android/iOS) and `wasm32`. On Android, native UniFFI bindings avoid JS/WASM cryptographic timing pitfalls and integrate with Android Keystore for root Ed25519 identity key protection.
- **Browser Wasm Budget**: Combining `automerge` (~1.15 MB gzipped WASM) with `keyhive_core` increases initial browser bundle size and Web Worker RAM; lazy-loading the E2EE sync worker after local cached UI render is mandatory for responsive mobile web UX.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` (`#27943`, `#20785`, `#28444`)**: For `id` private document spaces, define an internal `SpaceCrypto` / `SyncEnvelope` trait in `id-sync` separating (a) capability/group membership (`Keyline` or `p2panda-auth`), (b) group key epochs (`BeeKEM` or `p2panda-encryption`), and (c) dumb envelope transport (`Iroh` QUIC + Cloudflare DO relay with `Relay`-only capability). Keep `keyhive_core` behind an experimental feature flag until an independent security audit completes, while tracking `p2panda-encryption` as a parallel audited candidate.
- **`Super`**: Enterprise `Super` workspaces can deploy Cloudflare Durable Objects as zero-knowledge `Relay` nodes—serving encrypted blobs to authorized devices while provably holding zero plaintext read keys.
- **`Fleet`**: Ephemeral `Fleet` worker nodes can receive narrowly scoped, time-bounded capability delegations to read/append specific job logs without ever gaining admin keys to a user's broader vault.
- **`Launchpad` & `Roc`**: Signed capability chains provide a clean foundation for verifying trusted `Launchpad` package/game manifests and delegating publisher permissions across team devices without a single-point-of-failure CA.

## 8. Primary Citations

- [This Month in Automerge: November '26 (`Keyhive 0.6`, `Keyline`, `Subduction`, `automerge-repo 3.0`) — Automerge Blog](https://automerge.org/blog/2026-november/)
- [Keyhive Design Architecture (`design/README.md`) — Ink & Switch GitHub](https://github.com/inkandswitch/keyhive/blob/main/design/README.md)
- [Keyhive Project Overview — Ink & Switch](https://www.inkandswitch.com/project/keyhive/)
- [Keyhive Lab Notebook (BeeKEM & Sync) — Ink & Switch](https://www.inkandswitch.com/keyhive/notebook/)
- [01 · Welcome to the Keyhive — Ink & Switch (Sep 2024)](https://www.inkandswitch.com/keyhive/notebook/01/)
- [RFC 9420: The Messaging Layer Security (MLS) Protocol — IETF (Jul 2023)](https://datatracker.ietf.org/doc/rfc9420/)
- [Local-First Group- and Message Encryption in p2panda — p2panda Blog (Feb 2025)](https://p2panda.org/2025/02/24/group-encryption.html)
- [p2panda Protocol Stack (`p2panda-auth`, `p2panda-encryption`, `p2panda-spaces`)](https://p2panda.org/)
