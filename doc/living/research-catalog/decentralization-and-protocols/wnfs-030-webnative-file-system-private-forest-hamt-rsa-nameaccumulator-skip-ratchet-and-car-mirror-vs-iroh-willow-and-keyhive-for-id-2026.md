# WNFS (`0.3.0`) — WebNative File System: Private Forest HAMT, RSA NameAccumulator, Skip Ratchet, and CAR Mirror vs. Iroh, Willow, and Keyhive for `id` (2025–2026)

- **Catalog lane**: Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Tracking issue**: Refs #20785
- **Last verified**: 2026-12-29
- **Primary targets**: `id` (encrypted local-first file & object storage, capability sharing, Wasm/browser & Android clients), `Super` / `Fleet` content sync, and Cloudflare R2/Workers block storage

## 1. Executive Summary

The **WebNative File System (WNFS)** ([wnfs-wg/spec](https://github.com/wnfs-wg/spec), [wnfs-wg/rs-wnfs](https://github.com/wnfs-wg/rs-wnfs)) is an encrypted, versioned, content-addressed distributed filesystem built on IPLD DAG-CBOR graphs. Its Rust reference implementation (`wnfs` `0.3.0`, `wnfs-wasm` `0.3.0`, `wnfs-nameaccumulator` `0.3.0`, Apache-2.0, MSRV Rust `1.85.0`, ~8.3K SLoC) ([crates.io](https://crates.io/crates/wnfs), [Docs.rs `wnfs-wasm`](https://docs.rs/crate/wnfs-wasm/latest)) solves a specific and difficult problem: hiding directory structure, filenames, file metadata, and causal revision history from untrusted storage providers while allowing concurrent edits and partial-tree loading on edge, browser, and mobile devices.

For `developing-today/code`, however, WNFS is **a design-pattern goldmine rather than a drop-in runtime dependency**:

1. **Maintenance status (verified)**: The upstream `wnfs-wg/rs-wnfs` README explicitly states that _"This repository isn't actively developed at the moment, but we do have some maintainers"_ (`@matheus23`), despite the `0.3.0` crates.io release (Oct 21, 2025) and repo updates through Nov 2026.
2. **Spec-vs-implementation drift**: Independent Nov 2026 clean-room implementations such as [`network-awai/awai-fs`](https://github.com/network-awai/awai-fs/blob/main/README.md) document that `wnfs-wg/spec` still describes older node `0.2.0` layouts, ratchet carry/counter encodings, and nonce sizes compared to `wnfs 0.3.0`'s private node `1.0.0` (which uses 24-byte XChaCha20-Poly1305 nonces; tracked in `wnfs-wg/spec#81`).
3. **Cryptographic & sync trade-offs vs. our stack**: WNFS's **Private Forest HAMT** and **Skip Ratchet** (temporal vs. snapshot read capabilities) are clean primitives for metadata-hiding immutable storage, but its **RSA NameAccumulator** introduces post-quantum exposure and Wasm compute overhead compared to BLAKE3/Ed25519/ML-KEM stacks, and its **Skip Ratchet** does **not** provide distributed group revocation (unlike `Keyhive` BeeKEM) or 3D range-based sync (unlike `Willow25`).

## 2. Core Architecture

WNFS separates a filesystem into two immutable, content-addressed IPLD subsystems backed by an abstract asynchronous `BlockStore` trait with **zero ambient OS syscalls** (time and `Rng` are explicitly injected for Wasm and deterministic testing):

### 2.1 Public WNFS vs. Private WNFS ("Dark Forest")

- **Public WNFS**: Standard IPLD DAG-CBOR directory/file trees with extensible metadata and explicit `previous` causal links. Every mutation returns a new immutable root CID, enabling cheap snapshots and rollback.
- **Private WNFS (`PrivateForest`)**: Instead of linking parent directories directly to child CIDs in cleartext (which leaks tree depth, sibling counts, and directory churn), every encrypted private node is stored as a ciphertext blob inside a single flat **Degree-16 Hash Array Mapped Trie (HAMT)** (`wnfs-hamt`), often called a "dark forest" ([`spec/private-wnfs.md`](https://github.com/wnfs-wg/spec/blob/main/spec/private-wnfs.md)):
  - **Nibble-indexed lookup**: Each path nibble selects a child index via `popcount(bitmask & ((1 << nibble) - 1))`.
  - **Join-semilattice CRDT merge**: Merging two `PrivateForest` HAMTs computes the bitwise OR of node bitmasks, retains the union of children, and merges colliding bucket CID lists via sorted set union (splitting buckets when they exceed threshold). Untrusted relays or Cloudflare Workers can validate and merge concurrent forest writes **without possessing decryption keys**.

### 2.2 RSA `NameAccumulator` (`wnfs-nameaccumulator` `0.3.0`)

- Earlier WNFS drafts used salted deterministic Bloom filters (`Namefilter` / `deterministic-bloom`) to map encrypted paths into HAMT slots. Because Bloom filters saturate and leak approximate depth, `wnfs 0.3.0` migrated to **RSA cryptographic accumulators** (`wnfs-nameaccumulator` `0.3.0`):
  - Path segments and revision segments are mapped via `hashToPrime("wnfs/1.0/revision segment derivation from ratchet", ...)` and accumulated into a fixed-size RSA group element.
  - This enables **offspring proving**—proving that a node belongs under a shared directory subtree without revealing ancestor names or sibling nodes.
  - **Trade-off**: RSA-2048 accumulation is heavier in Wasm/mobile than symmetric hashing and is not post-quantum safe against Shor's algorithm.

### 2.3 Skip Ratchet (`rs-skip-ratchet` `0.3.0`) and Temporal vs. Snapshot Capabilities

- Each private node carries a hierarchical **Skip Ratchet** (`large`, `medium`, `small` digits) that advances forward across revisions ([`wnfs-wg/spec`](https://github.com/wnfs-wg/spec), [`lib.rs/crates/skip_ratchet`](https://lib.rs/crates/skip_ratchet)):
  - **Temporal key**: Decrypts the node header (which contains the ratchet state and encrypted `previous` backlink CIDs), granting read access to the current version **and all future revisions** of that node.
  - **Snapshot key**: Derived one-way from the temporal key to decrypt only the file/directory content at a single point in time. A snapshot-only capability cannot recover the header, ratchet, or future edits.
  - **Ciphers**: `wnfs 0.3.0` pairs **AES-256-KWP** (key wrapping) with **XChaCha20-Poly1305** (24-byte nonces) and encrypts `previous` backlinks as a sorted CBOR CID list so unauthorized storage hosts cannot even trace version chains.
  - **Revocation boundary**: WNFS is **not** a distributed group revocation protocol. Revoking a temporal reader requires sealing a fresh forest with fresh keys; the old capability simply cannot decrypt the new forest.

### 2.4 Sync Transport: `rs-car-mirror` ("RSync for DAGs")

- [`wnfs-wg/rs-car-mirror`](https://github.com/wnfs-wg) implements `car-mirror-spec` and `car-mirror-http-spec`, transferring missing IPLD blocks in CARv1 streams without resending blocks the receiver already holds.
- Compared to `Willow25` 3D range-based set reconciliation (3D-RBSR) or `Iroh` `bao-tree` 16 KiB outboard verified streaming, CAR Mirror operates at whole-block IPLD granularity rather than verifiable sub-file byte slices.

## 3. Comparison vs. Our Core Stack (`Iroh`, `Willow`, `Keyhive`, `Fireproof`)

| Dimension                       | WNFS `0.3.0` (`rs-wnfs`)                                  | Iroh Blobs (`0.105`) + `bao-tree`          | Willow25 + Meadowcap                                             | Automerge Keyhive (`0.6`)                          | Fireproof                               |
| ------------------------------- | --------------------------------------------------------- | ------------------------------------------ | ---------------------------------------------------------------- | -------------------------------------------------- | --------------------------------------- |
| **Primary abstraction**         | Encrypted versioned POSIX-like FS over IPLD               | Verified BLAKE3 content-addressed blobs    | 3D namespace/subspace/path KV + payloads                         | Causal-encryption CRDT docs & groups               | Encrypted Prolly-tree + Merkle clock DB |
| **Metadata hiding**             | High (Private Forest HAMT + encrypted backlinks)          | None natively (hash-addressed blobs)       | Partial (capability-scoped sync; cleartext paths unless wrapped) | High for payloads; causal graph metadata minimized | High (encrypted CAR blocks)             |
| **Read capability granularity** | Temporal (forward) vs. Snapshot (point-in-time)           | Hash possession / app-level ACL            | Meadowcap 3D area + time-range delegation                        | BeeKEM group membership + PCS revocation           | Shared symmetric/clock key              |
| **Active revocation / PCS**     | No (re-key into new forest)                               | App-layer                                  | Capability expiry / epoch rotation                               | Yes (BeeKEM / Keyline PCS)                         | Re-key / rotate                         |
| **Sync protocol**               | `rs-car-mirror` (IPLD DAG diff over CARv1)                | `bao-tree` 16 KiB verified streaming       | 3D-RBSR + `WTP` verifiable slices                                | Subduction / Sedimentree                           | CARv1 + Cloudflare sync                 |
| **Post-quantum posture**        | Weak on `NameAccumulator` (RSA-2048); symmetric AEAD safe | Strong (BLAKE3 + X25519MLKEM768 transport) | Strong (symmetric/Ed25519/BAB hashes)                            | Active PQC roadmap                                 | Symmetric encryption                    |
| **Upstream health (late 2026)** | Maintenance-only; spec drift (`spec#81`)                  | Actively developed (`1.x`)                 | Final spec + active test vectors                                 | Active (`0.6` / repo `3.0`)                        | Active                                  |

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm (`wnfs-wasm` `0.3.0`)**: Designed from day one for `wasm32-unknown-unknown` with explicit `BlockStore`, `Date`, and `Rng` injection (`wasm-bindgen`, `ipld-core ^0.4`, `getrandom`). However, RSA big-integer math in `wnfs-nameaccumulator` adds measurable CPU latency and Wasm code size compared to pure BLAKE3/XChaCha20 pipelines.
- **Android / `id` mobile**: Because `rs-wnfs` avoids ambient OS calls, wrapping it behind UniFFI for Android is straightforward, but the CARv1 block-per-file persistence pattern suffers fsync amplification on mobile flash unless batched (as `awai-fs` demonstrated with its 64 MiB `batch-store` reducing 2 fsyncs/block to 2 fsyncs/batch).
- **Cloudflare R2 / Workers**: A WNFS `PrivateForest` maps cleanly onto R2 (immutable ciphertext blocks keyed by CID) + a Durable Object holding the current HAMT root CID and running blind join-semilattice merges without ever holding user keys.

## 5. Concrete Relevance & Recommendations for `developing-today/code`

1. **Do NOT adopt `rs-wnfs` as a core runtime dependency in `id`**: Maintenance-only upstream status, `wnfs-wg/spec#81` spec-vs-code drift, and RSA-2048 `NameAccumulator` post-quantum debt make `Iroh` + `Willow25` + `Keyhive` a stronger primary foundation.
2. **Borrow three high-value patterns for `id` and `Super`**:
   - **Temporal vs. Snapshot read-capability split**: Offering a one-way derived "snapshot key" (read this exact revision without learning the ratchet or future versions) alongside a "temporal key" is directly useful for `id` document sharing and audit exports.
   - **Blind join-semilattice HAMT merging on untrusted relays**: Letting a Cloudflare Durable Object or `Fleet` relay merge concurrent encrypted tree roots via additive bitmask-OR + sorted CID sets without holding decryption keys complements `Iroh` relays and `Keyhive`.
   - **Zero-ambient-IO trait design**: Passing `BlockStore`, clock, and `Rng` explicitly into core crypto/storage crates keeps `id` libraries cleanly portable across Linux, Android UniFFI, and `wasm32-unknown-unknown`.

## 6. Related Catalog Articles

- [Willow Protocol and Meadowcap Final (2026): 3D-RBSR, LCMUX, Drop Format, and Willow25](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)
- [`iroh-blobs` (`0.105`): Store-from-Client and Crash-Consistency (`redb`) 2026 Refresh](./iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh.md)
- [Keyhive (`0.6`): Keyline Causal Encryption, Canonical Codec, App-Public Pattern, and BeeKEM Benchmarks](./keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md)
- [Fireproof: Local-First Encrypted Prolly Tree, Merkle Clock, CAR DB, and Cloudflare Sync vs. Automerge, Evolu, and Iroh](./fireproof-local-first-encrypted-prolly-tree-merkle-clock-car-db-and-cloudflare-sync-vs-automerge-evolu-and-iroh-2026.md)
- [IPFS Kubo (`0.39`–`0.43.1`): Optimistic Provide, IPIP-0499 Service Worker Gateways, and Post-Shipyard Stewardship](./ipfs-kubo-039-to-0431-2025-2026-optimistic-provide-ipip-0499-service-worker-gateways-and-post-shipyard-stewardship-2026.md)
- [`bao-tree` 16 KiB Outboard Bitfields and Willow25 Range Reconciliation](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)
- [Meadowcap Capabilities vs. Keyhive and UCAN for `id`](./meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md)

## 7. Primary Sources

- `wnfs-wg` GitHub Organization — [github.com/wnfs-wg](https://github.com/wnfs-wg)
- `wnfs-wg/rs-wnfs` (`0.3.0`) — [github.com/wnfs-wg/rs-wnfs](https://github.com/wnfs-wg/rs-wnfs) and [crates.io/crates/wnfs](https://crates.io/crates/wnfs)
- `wnfs-wasm` (`0.3.0`) — [docs.rs/crate/wnfs-wasm/latest](https://docs.rs/crate/wnfs-wasm/latest)
- `wnfs-wg/spec` (`private-wnfs.md` & suite overview) — [github.com/wnfs-wg/spec](https://github.com/wnfs-wg/spec) and [spec/spec/private-wnfs.md](https://github.com/wnfs-wg/spec/blob/main/spec/private-wnfs.md)
- `skip_ratchet` (`0.3.0`) — [lib.rs/crates/skip_ratchet](https://lib.rs/crates/skip_ratchet)
- `network-awai/awai-fs` (Nov 2026 clean-room WNFS `0.3.0` interop notes & `wnfs-wg/spec#81` drift report) — [github.com/network-awai/awai-fs/blob/main/README.md](https://github.com/network-awai/awai-fs/blob/main/README.md)
