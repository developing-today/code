---
slug: fireproof-local-first-encrypted-prolly-tree-merkle-clock-car-db-and-cloudflare-sync-vs-automerge-evolu-and-iroh-2026
title: "Fireproof (2026): Pure-TypeScript Encrypted Prolly-Tree & Merkle-Clock CAR Database with Commodity Object-Store Sync vs. Automerge 3.6, Evolu & Iroh"
lane: research-library-lane2
category: decentralization-and-protocols
status: completed
last_researched_at: 2026-12-27T23:36:00Z
next_refresh_at: 2027-03-27T23:36:00Z
related_issues:
  - "#20785"
related_items:
  - automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026
  - automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026
  - evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026
  - iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026
  - iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026
  - bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026
tags:
  - fireproof
  - prolly-tree
  - merkle-clock
  - car
  - crdt
  - local-first
  - encryption
  - cloudflare-r2
  - ucan
---

# Fireproof (2026): Pure-TypeScript Encrypted Prolly-Tree & Merkle-Clock CAR Database with Commodity Object-Store Sync vs. Automerge `3.6`, Evolu & Iroh

## Executive Summary

**[Fireproof](https://github.com/fireproof-storage/fireproof)** (Apache-2.0, actively maintained through late 2026) is a **pure-TypeScript, zero-WebAssembly** embedded document ledger designed for browser, Node.js, Bun, Deno, and edge-worker apps. Rather than shipping a Rust/Wasm CRDT binary or requiring a stateful SQL sync server, Fireproof combines **history-independent Prolly trees**, a **Merkle-clock causal event log (`Pail`)**, and **AES-GCM encrypted immutable CAR (Content Addressable aRchive) files**—splitting storage into two minimal planes: (1) immutable encrypted blobs on any commodity object store (S3, Cloudflare R2, IPFS) and (2) a tiny metadata head-pointer endpoint (PartyKit/Cloudflare Durable Objects, UCAN/web3.storage, or custom `connect.raw`).

For `developing-today/code`, Fireproof is **not** a native Rust/Android/Roc storage replacement for **`id`**'s Iroh/BLAKE3 + Automerge/Willow stack, **nor** does its default key-in-metadata sync model match Keyhive or Evolu's strict zero-knowledge E2EE posture. Where Fireproof shines is as a **zero-Wasm browser/micro-app ledger pattern** for lightweight `Launchpad` web tools, and its **content-addressed immutable CAR + minimal head-pointer split** is an instructive architectural reference for syncing encrypted snapshots over Cloudflare R2 + Durable Objects.

## Architecture & Data Model

### 1. Prolly Trees + `Pail` Merkle Clock + MVCC

- **Deterministic Prolly Trees**: Documents are indexed in [Prolly trees](https://use-fireproof.com/docs/architecture/) (probabilistic content-defined B-trees). Because node boundaries are determined by content hashes rather than insertion order, **any two replicas holding the same logical dataset converge to the exact same tree layout and root CID**, regardless of the order in which offline updates arrived.
- **`Pail` Causal Event Log**: Every mutation appends to `Pail`, a distributed Merkle-clock write-ahead log referencing the hash of its causal predecessors. Merging two diverging offline replicas reduces to merging their Merkle-clock heads, causally sorting events, and applying them to the Prolly tree.
- **Built-in MVCC & Time Travel**: Because every state transition is content-addressed and immutable, queries read consistent snapshots and applications can inspect deltas (`db.changes(clock)`) or roll back to any historical root CID.

### 2. Encrypted Immutable CAR Files (`AES-GCM`)

- Each transaction packages only the newly created blocks into a tiny immutable **CAR file** (typically a few kilobytes), encrypted via `codec.encrypt()` using **AES-GCM** (`blocksToEncryptedCarBlock`) ([Fireproof Encryption Docs](https://use-fireproof.com/docs/database-api/encryption/)).
- An unencrypted outer IPLD graph links the encrypted block CIDs so commodity storage layers (S3, Cloudflare R2, IPFS/Filecoin) can verify, store, and cache CAR files indefinitely without seeing plaintext.
- Encryption can be explicitly disabled (`fireproof("name", { public: true })`) for public read-only publishing.

### 3. Split Data Plane vs. Metadata Control Plane (Gateways & Connectors)

Fireproof decouples **blob persistence** from **head discovery** via stackable gateways ([Storage, Sync & Sharing](https://use-fireproof.com/docs/concept-guide/storage-sync-and-sharing-model/)):

- **Data Plane (Immutable CAR Blobs)**: Stored locally (browser IndexedDB / filesystem) and asynchronously uploaded to object storage. Because CAR files are immutable and content-addressed, they work safely on eventually consistent buckets and CDN edge caches.
- **Metadata Plane (`CRDTEntry` Head Pointers)**: Tracks the latest CAR CIDs and concurrent branch heads so joining devices know which CAR file to fetch first and walk backward on demand.
- **Pluggable Connectors**:
  - **`@fireproof/partykit`** (Cloudflare Durable Objects real-time WebSocket signaling + storage)
  - **`@fireproof/ipfs` / `fireproof-ucan`** (UCAN-authorized `web3.storage` / IPFS with `shareWith()` / `joinShared()` invite CIDs)
  - **`connect.raw({ upload, download })`** (minimal 2-method adapter for custom Cloudflare Workers + R2/Durable Objects or S3 + DynamoDB)

## Design Trade-offs, Security Boundaries & Failure Modes

1. **Key-in-Metadata Trust Boundary**:
   - Official docs explicitly state that in default cloud connectors, the **metadata endpoint synchronizes the encryption key alongside the CRDT file pointers** (stored in browser `localStorage`). While the object bucket only sees AES-GCM ciphertext, **anyone controlling the metadata endpoint can read the ledger** unless the application strips key material out of the metadata plane and distributes keys out-of-band (e.g., via UCAN/MLS/Keyhive or URL fragment keys).
2. **Sync Partner Public-Key Visibility**:
   - The [Fireproof Storage Docs](https://use-fireproof.com/docs/architecture/storage/) note that sync partners in the current implementation can see each other's public keys—a metadata privacy limitation compared to Automerge's Keyhive/Padmé zeroization or Evolu's blind relay envelopes.
3. **Whole-CAR Decryption & Small-File Accumulation**:
   - An encrypted CAR file cannot be queried server-side or selectively read until decrypted back into a client block store.
   - Because each transaction writes a separate small CAR file, high-write-frequency apps must run periodic **compaction** or suffer cold-start latency walking long CAR chains and elevated S3/R2 Class A `PUT` request counts.
4. **Coarse Document-Level CRDT vs. Text-Level CRDT**:
   - Fireproof's Merkle-clock + Prolly-tree model excels at JSON documents, structured app state, and attachments (`_files`), **not** character-by-character rich-text collaborative editing (where Automerge `3.6`, Loro `1.20`, or Yjs `13.6` with Fugue non-interleaving are purpose-built).
5. **Online Device Authorization Friction (IPFS/UCAN Connector)**:
   - Under the UCAN/IPFS sharing flow, authorizing a second device requires an already-logged-in device to be online simultaneously to transfer initial credentials.

## Protocol Comparison: Fireproof vs. Automerge `3.6`, Evolu & Iroh `1.x`

| Dimension                           | Fireproof (`@fireproof/core`)                                | Automerge `3.6` + Repo `3.0` + Keyhive                 | Evolu (SQLite + RBSR)                                  | Iroh `1.x` + `iroh-blobs` / Willow                         |
| :---------------------------------- | :----------------------------------------------------------- | :----------------------------------------------------- | :----------------------------------------------------- | :--------------------------------------------------------- |
| **Core Runtime**                    | Pure TypeScript (**zero Wasm**); browser, Node, Bun, Deno    | Rust core + Wasm (browser) + native mobile/desktop     | TypeScript + SQLite (Wasm/native)                      | Pure Rust (QUIC, BLAKE3, Wasm browser support)             |
| **Data Model**                      | JSON Document ledger + `_files` attachments (Prolly tree)    | Fine-grained JSON + rich-text CRDT (Fugue/Hexane)      | Relational SQLite + CRDT change log                    | Content-addressed BLAKE3 blobs + Willow 3D namespaces      |
| **Sync Mechanism**                  | Immutable CAR blobs + metadata head-pointer (`CRDTEntry`)    | Subduction / Sedimentree sync + Durable Objects / Iroh | Range-Based Set Reconciliation (RBSR) over dumb relays | Direct P2P QUIC + Relay v3 + `bao-tree` verified streaming |
| **E2EE & Key Model**                | AES-GCM per CAR; **default connector syncs key in metadata** | Keyhive local-first capabilities + Padmé padding       | Always-on E2EE + symmetric PQC; dumb blind relays      | TLS 1.3 + Post-Quantum `X25519MLKEM768` transport          |
| **Cloudflare R2 / Workers Fit**     | Excellent (`connect.raw` / PartyKit DO + R2 CAR blobs)       | Strong (Repo `3.0` Durable Objects adapter)            | Strong (generic Evolu Relay)                           | Relays/blobs on R2; direct QUIC P2P bypasses Workers       |
| **Native Rust / Android / Roc Fit** | Weak (JS/TS only; no native Rust/C-ABI core)                 | Excellent (native Rust crate)                          | Moderate (JS/TS + SQLite)                              | Native first-class (`id` core stack)                       |

## Cross-Platform, Wasm, Android & Cloudflare Implications

- **Zero-Wasm Browser & Edge Portability**: Fireproof's deliberate avoidance of WebAssembly makes it trivial to embed inside single-file HTML/JS micro-apps, Cloudflare Workers, and restricted webviews without Wasm bundle weight or COOP/COEP `SharedArrayBuffer` headers.
- **Android & Native Rust (`id` / `Roc`)**: Because Fireproof has no native Rust or C-ABI implementation, integrating it into `id`'s Rust/Android/Roc native core would require embedding a JS runtime—making it a non-starter for `id` core persistence compared to **Iroh + BLAKE3 + Automerge/Willow**.
- **Cloudflare R2 + Durable Objects Pattern**: Fireproof's `connect.raw` architecture (writing immutable AES-GCM CAR blobs to R2 while using a single Durable Object only as a tiny `CRDTEntry` head-pointer + WebSocket fan-out) is directly transferable to our own Rust/Wasm services on Cloudflare—minimizing Durable Object storage while exploiting R2's \$0 egress and immutable CDN caching.

## Concrete Relevance to `developing-today/code`

1. **`id` Core Persistence**: Stay on **Iroh `1.x` + BLAKE3 (`bao-tree`) + Automerge `3.6`/Keyhive** (and Willow range reconciliation) for native Rust/Android/desktop sync, post-quantum transport, and zero-knowledge key isolation.
2. **`Launchpad` Web Micro-Apps & Prototypes**: Fireproof (`use-fireproof`) is a strong zero-Wasm option for standalone browser-only tools or rapid prototypes that need instant offline persistence and optional sync without standing up a backend.
3. **Reusable Cloudflare Architecture (`Fleet` / `Super` / `id`)**: Adopt Fireproof's **immutable encrypted chunk-archive (R2) + tiny head-pointer (Durable Object)** split whenever building browser-syncing Cloudflare backends—while **fixing** Fireproof's key-in-metadata weakness by keeping encryption keys strictly client-side (or managed via Keyhive/UCAN out-of-band).

## Verified Facts vs. Community Claims vs. Open Gaps

- **Verified Facts**: Apache-2.0 license (`fireproof-storage/fireproof`), pure-TypeScript zero-Wasm core (`@fireproof/core`, `use-fireproof`), Prolly-tree + `Pail` Merkle-clock MVCC architecture, AES-GCM CAR encryption (`codec.encrypt`, `blocksToEncryptedCarBlock`, `{ public: true }` opt-out), `CRDTEntry` metadata head-pointer model, PartyKit (`@fireproof/partykit`), IPFS/UCAN (`@fireproof/ipfs`, `fireproof-ucan`), and `connect.raw({ upload, download })` APIs, plus the official documentation's explicit caveats on key synchronization via the metadata endpoint and sync-partner public-key visibility.
- **Third-Party Claims**: Aggregate ranking scores (e.g., Gitnux 2026 local-first rankings) and "fits in the context window" marketing taglines are subjective/vendor positioning rather than empirical throughput benchmarks.
- **Open Gaps (Next Refresh: Q1 2027)**:
  - Independent cold-start, CAR compaction, and R2 Class A request benchmarks for Fireproof at 10K–100K documents vs. Automerge `3.6` and Evolu.
  - Status of WebRTC direct data-channel upgrades (noted on Fireproof's roadmap) and whether Fireproof decouples key distribution from the metadata endpoint by default.

## Related Research in This Catalog

- [Automerge `3.6`, Repo `3.0` GA, Keyhive Padmé Zeroization, Keyline, Subduction, Hyper-Iroh `1.0` & Durable Objects (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
- [Automerge `3.5` vs. Loro `1.20` vs. Yjs `13.6` CRDT Comparison (2026): Memory Reduction, Fugue Non-Interleaving & Wasm Bundle Trade-offs](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
- [Evolu Local-First E2EE SQLite, RBSR Multi-Relay & Symmetric PQC Sync (2026)](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md)
- [Iroh `1.0` & `iroh-blobs` `0.90`–`1.0`: `irpc` Connection Pool, Provider Events & Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
- [Iroh `1.5`–`1.7`: Post-Quantum `X25519MLKEM768`, Relay v3 & `noq` Hardening (2026)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [`bao-tree` 16 KiB Outboard Bitfields & Willow'25 Range Reconciliation (2026)](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)

## Primary Sources & Citations

1. [`fireproof-storage/fireproof` GitHub Repository (Apache-2.0)](https://github.com/fireproof-storage/fireproof)
2. [`fireproof-storage` GitHub Organization (`connect`, `fireproof-ucan`, `llms.txt`)](https://github.com/fireproof-storage)
3. [Fireproof Official Docs — Architecture & Prolly Trees / `Pail` Merkle Clock](https://use-fireproof.com/docs/architecture/)
4. [Fireproof Official Docs — Architecture Category (Core, Ledger, Gateway, Runtime, Storage)](https://use-fireproof.com/docs/category/architecture)
5. [Fireproof Official Docs — Storage Internals (`CRDTEntry` & Public-Key Visibility Caveat)](https://use-fireproof.com/docs/architecture/storage/)
6. [Fireproof Official Docs — Encryption (`AES-GCM`, `blocksToEncryptedCarBlock`, `{ public: true }`)](https://use-fireproof.com/docs/database-api/encryption/)
7. [Fireproof Official Docs — Storage, Sync & Sharing Model](https://use-fireproof.com/docs/concept-guide/storage-sync-and-sharing-model/)
8. [Fireproof Official Docs — Sharing & Sync (`@fireproof/partykit`, `@fireproof/ipfs`, UCAN)](https://use-fireproof.com/docs/connect/)
9. [Fireproof Official Docs — Replication (`connect.raw`, S3 & `web3.storage`)](https://use-fireproof.com/docs/database-api/replication/)
10. [Evolu Official Local-First Comparison (E2EE, Blind Relays & PQC Criteria)](https://www.evolu.dev/docs/comparison)
11. [DBDB.io — Fireproof Database Profile (Dec 2026)](https://dbdb.io/db/fireproof)
