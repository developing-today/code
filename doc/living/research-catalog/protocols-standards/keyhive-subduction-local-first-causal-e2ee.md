# Keyhive & Subduction — Local-First Causal Group Encryption (BeeKEM) & Capability Sync

- **Slug**: `keyhive-subduction-local-first-causal-e2ee`
- **Category**: `protocols-standards`
- **Lane**: `lane-2` (`decentralization-and-protocols`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [BeeKEM Causal CGKA & Concurrent Revocation](./beekem-causal-cgka-concurrent-revocation.md)
  - [Peritext & Rich-Text CRDT Concurrent Formatting](../topics-concepts/peritext-rich-text-crdt-concurrent-formatting.md)
  - [Iroh P2P Networking Stack](../software-tools/iroh.md)
  - [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)
  - [Security, Fail-Closed Isolation & Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## 1. Executive Summary

Local-first CRDTs (Automerge, Yjs, Loro) solve offline data convergence, but adding **end-to-end encryption (E2EE)** and **decentralized access control** without a central ordering server remains an open engineering frontier. Standard IETF **MLS (RFC 9420)** assumes a central Delivery Service to serialize epoch commits; under prolonged offline partitions, concurrent group mutations fork the key schedule.

Ink & Switch's **Keyhive** (renamed from Beehive in February 2025) and its auth-enabled E2EE sync layer **Subduction** (successor to Beelay) tackle this directly by combining **signed capability delegation graphs**, **BeeKEM** (a causal Continuous Group Key Agreement protocol), and **3-phase membership-first synchronization** ([Keyhive Dev Notebook](https://www.inkandswitch.com/keyhive/notebook/), [Keyhive GitHub](https://github.com/inkandswitch/keyhive)). While explicitly still **pre-alpha and unaudited** (not yet production-ready), Keyhive's architecture defines the clearest blueprint for adding local-first E2EE access control to Automerge-based collaborative documents in `Super` and `id`.

## 2. Core Architecture & Design Goals

Per Ink & Switch's [Keyhive Dev Notebook](https://www.inkandswitch.com/keyhive/notebook/) and [project overview](https://www.inkandswitch.com/project/keyhive/):

### Target Scale & Explicit Non-Goals

- **Scale targets**: Tens of thousands of documents, millions of readers, thousands of writers, and hundreds of admins/superusers, supporting both server-assisted sync and serverless P2P operation under extended offline partitions.
- **Explicit non-goals**: Interactive protocols (broken by offline partitions), reliance on a central authority, predefined rigid role sets, cryptographic agility (deliberately fixed primitives), and FIPS compliance.

### Component Breakdown

1. **`keyhive_core` & `keyhive_wasm`**: Rust core library (with Wasm + TypeScript bindings) implementing Ed25519 identity/signing, capability delegation/revocation over a causal DAG, and **BeeKEM** group key agreement for forward secrecy (FS) and post-compromise security (PCS).
2. **Subduction (successor to `beelay-core`)**: Separate auth-enabled sync protocol over end-to-end encrypted data ([Keyhive GitHub](https://github.com/inkandswitch/keyhive)).
3. **Three-Phase Sync Order**:
   - _Phase 1_: Synchronize the **Keyhive membership/delegation graph** so each peer determines which documents the counterparty is authorized to access.
   - _Phase 2_: Synchronize the **document collection manifest** to identify which authorized documents are out of sync.
   - _Phase 3_: Synchronize **individual encrypted documents** (e.g., Automerge changes) using the derived BeeKEM group keys.

## 3. Keyhive (BeeKEM) vs. IETF MLS (RFC 9420) vs. Server-Side ReBAC (SpiceDB)

| Dimension                  | Keyhive + BeeKEM + Subduction                  | IETF MLS (RFC 9420)                              | Server-Side ReBAC (SpiceDB)                       |
| -------------------------- | ---------------------------------------------- | ------------------------------------------------ | ------------------------------------------------- |
| **Ordering Requirement**   | Causal DAG (no central sequencer)              | Strictly linear epochs (Delivery Service)        | Central Raft/SQL datastore                        |
| **Offline Partitions**     | First-class; concurrent adds/revocations merge | Epoch forks require external resolution          | Read-only cached / fails closed                   |
| **Confidentiality (E2EE)** | Untrusted sync relays cannot read plaintext    | Untrusted Delivery Service cannot read plaintext | Server sees plaintext unless paired with app E2EE |
| **Maturity (Dec 2026)**    | Pre-alpha, unaudited preview                   | Standardized RFC 9420, multiple audited libs     | Production GA                                     |
| **Wasm / Browser Ready**   | First-class (`keyhive_wasm` + TS bindings)     | Possible (`openmls` Wasm), heavier state         | Server gRPC / edge projection                     |

## 4. Failure Modes & Security Boundaries

1. **Replay & Clock-Skew Attacks**: Keyhive authenticates messages with Ed25519 signatures and includes timestamps, rejecting messages older than a validity window (latency + clock-skew grace period, e.g., ~5 minutes) to mitigate replay attacks ([Keyhive Dev Notebook](https://www.inkandswitch.com/keyhive/notebook/)). Devices with severely drifted system clocks will fail sync handshakes until NTP/clock correction.
2. **Concurrent Revocation Semantics**: In any partition-tolerant system, if Admin A revokes User C while User C is offline and simultaneously writes edits—or if Admin A and Admin B concurrently revoke each other—the system cannot prevent already-possessed keys from decrypting historical ciphertexts; BeeKEM rotates keys for _future_ edits (PCS) while deterministic conflict rules resolve concurrent admin revocations.
3. **Pre-Alpha Audit Warning**: The upstream repository explicitly warns **"DO NOT use this release in production applications"** because APIs are unstable and no formal cryptographic security audit has been completed ([Keyhive GitHub](https://github.com/inkandswitch/keyhive)).

## 5. Cross-Platform, Wasm & Android Implications

- **Rust + Wasm Single Core**: Because `keyhive_core` is written in Rust with `keyhive_wasm` bindings, one codebase can target desktop native, Android NDK/UniFFI, and browser Wasm (`Super` web client) without re-implementing cryptographic state machines in TypeScript.
- **Untrusted Cloudflare/Fleet Sync Relays**: Subduction's separation of membership-graph sync from opaque encrypted document blobs lets Cloudflare Durable Objects or Fleet NATS/Iroh relays store and fan out Automerge/Loro deltas without holding decryption keys.

## 6. Concrete Relevance to `developing-today/code`

- **Watch, Don't Ship Yet**: Track `keyhive_core` and `Subduction` as the long-term E2EE upgrade path for `Super` local-first docs, but do **not** adopt pre-alpha unaudited crates in production user-data paths yet.
- **Adopt the 3-Phase Sync Boundary Now**: Even before Keyhive reaches audited 1.0, structure `id` / `Super` sync protocols around the same three-phase separation (membership/capability graph → authorized collection diff → encrypted document deltas) so swapping in BeeKEM/Subduction later requires zero schema rewrites.

## 7. Primary Citations

- Ink & Switch, [Keyhive Dev Notebook — BeeKEM, Sync Protocol & Design Goals](https://www.inkandswitch.com/keyhive/notebook/)
- GitHub (`inkandswitch/keyhive`), [Keyhive Rust Workspace & Subduction Successor Note](https://github.com/inkandswitch/keyhive)
- Ink & Switch, [Keyhive Project Overview](https://www.inkandswitch.com/project/keyhive/)
