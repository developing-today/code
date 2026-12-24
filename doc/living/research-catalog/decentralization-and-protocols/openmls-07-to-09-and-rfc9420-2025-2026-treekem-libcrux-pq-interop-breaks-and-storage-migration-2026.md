# OpenMLS (`v0.7.0`–`v0.9.0`, 2025–Nov 2026) & IETF RFC 9420: TreeKEM Group E2EE, `libcrux` PQ Breaks & Storage Migration

- **Slug**: `openmls-07-to-09-and-rfc9420-2025-2026-treekem-libcrux-pq-interop-breaks-and-storage-migration-2026`
- **Category**: `decentralization-and-protocols`
- **Lane**: Lane 2 — Decentralization & Protocols
- **Status**: `r2` (deep-dive complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [OpenMLS `0.9` vs. Keyhive & `vodozemac` for `id` Group Encryption](./openmls-09-vs-keyhive-and-vodozemac-for-id-group-encryption-2026.md)
  - [Matrix `2.0` & `vodozemac 0.11.2`](./matrix-2-0-simplified-sliding-sync-msc4186-native-oidc-matrix-rust-sdk-0191-and-vodozemac-0112-2026.md)
  - [Jazz CoValues / CoJSON E2EE Local-First CRDT](./jazz-covalues-cojson-e2ee-local-first-crdt-2026.md)

## 1. Executive Summary & 2025–2026 Release Arc

**OpenMLS** is the flagship Rust implementation of **IETF RFC 9420 (Messaging Layer Security — MLS)**, providing asynchronous, $O(\log N)$ TreeKEM group end-to-end encryption with forward secrecy and post-compromise security ([OpenMLS GitHub Releases](https://github.com/openmls/openmls/releases)). Between July 2025 and November 2026, OpenMLS shipped major hardening and ecosystem releases:

- **`v0.7.0` (Jul 20, 2025)**: Upstreamed XMTP improvements, systematic RFC 9420 validation annotations (`valn01xx`, `valn0306`, `valn1207`), and pure-Rust `libcrux` provider updates (`openmls_libcrux_crypto`).
- **`v0.7.2` & `v0.8.0` (Feb 4, 2026) → `v0.8.1` (Feb 13, 2026)**: **Critical security patches** from external security research — fixing `#1944` (wrong credential could be retrieved when validating past-epoch messages) and **`GHSA-8x3w-qj7j-gqhf`** (missing length check when comparing tags) — alongside Wasm bindings (`to_bytes`/`from_bytes` for `KeyPackage`/`RatchetTree`, `#1921`).
- **`v0.9.0` (Aug 3, 2026)**: Raised MSRV to **Rust 1.91**; **dropped non-self-describing storage formats** (e.g., `bincode`) in favor of self-describing codecs with an opt-in `migration-import` helper (`bincode` → CBOR); added initial **targeted messages** (`targeted-messages-draft`); and reworked `AppDataUpdate` processing into `ProcessedMessageContent::UnresolvedAppDataCommit` to eliminate APIs that previously exposed unverified content.

## 2. Architecture & Supporting Crates (`0.9.0` Ecosystem)

OpenMLS separates the RFC 9420 state machine from crypto and persistence via `openmls_traits 0.6.0`:

- **Crypto Providers**: `openmls_rust_crypto 0.6.0` (pure Rust) and `openmls_libcrux_crypto 0.4.0` (formally verified Cryspen `libcrux` primitives + draft PQ ciphersuite flags).
- **Storage Providers**: `openmls_memory_storage 0.6.0`, `openmls_sqlite_storage 0.3.0`, and `openmls_sqlx_storage 0.3.0`, plus `openmls_serialization_helpers 0.1.0`.
- **Delivery Service (DS) Assumption**: RFC 9420 assumes a **strictly ordered sequence of epoch Commits** (typically enforced by a central Delivery Service or consensus layer). In decentralized/P2P settings, concurrent commits fork the epoch tree and require explicit conflict resolution or decentralized ordering (e.g., Keyhive/BeeKEM or BFT/NATS ordering).

## 3. Failure Modes, Security & PQ Wire Interop Warning

1. **Post-Quantum Interop Break (Nov 2026)**: OpenMLS's `CHANGELOG.md` explicitly warns: _"Groups using any ML-KEM or X-Wing ciphersuite cannot interoperate with OpenMLS 0.9"_ ([OpenMLS CHANGELOG](https://github.com/openmls/openmls/blob/main/CHANGELOG.md)). Production deployments must treat draft PQ-MLS ciphersuites as non-stable wire formats until IETF PQ-MLS finalizes.
2. **Non-Self-Describing Storage Fragility**: Dropping `bincode` in `v0.9.0` reflects real-world state-migration pain — MLS group state is long-lived, and schema evolution without self-describing codecs (CBOR/JSON) bricks existing groups.
3. **Past-Epoch Credential & Tag Validation**: `GHSA-8x3w-qj7j-gqhf` and `#1944` underscore why apps must stay current on OpenMLS security releases and avoid custom message-unprotection bypasses.
4. **Local-First Offline Concurrency**: Standard RFC 9420 is awkward for offline-first P2P collaboration without a commit sequencer, whereas Keyhive/BeeKEM adapts TreeKEM specifically for concurrent DAG/CRDT edits.

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm**: `v0.8.0` added `KeyPackage`/`RatchetTree` `to_bytes`/`from_bytes` Wasm bindings (`#1921`), and `openmls_rust_crypto` / `openmls_libcrux_crypto` compile cleanly without OpenSSL C dependencies.
- **Android**: `openmls_sqlite_storage 0.3.0` + pure-Rust crypto simplifies JNI/UniFFI packaging on Android (avoiding native OpenSSL 16 KB page-size build headaches).

## 5. Concrete Relevance to Our Projects (`id`, `Fleet`, `Super`)

- **Where OpenMLS Fits**: Best suited for **Fleet / Super control-plane groups or ordered NATS JetStream rooms** where a single sequencer (JetStream or relay) orders MLS Commits cleanly.
- **Where to Look Elsewhere**: For **offline-first multi-writer `id` documents over Iroh**, prefer Keyhive/BeeKEM or `p2panda-encryption` over raw RFC 9420 to avoid epoch-commit forks.
- **Storage Rule**: Adopt OpenMLS `0.9`'s hard lesson immediately — persist all long-lived crypto/sync state in **self-describing formats (CBOR)**, never `bincode`.

## 6. Primary Citations

- [`openmls/openmls` GitHub Releases (`v0.7.0`–`v0.9.0`)](https://github.com/openmls/openmls/releases)
- [`openmls/openmls` `CHANGELOG.md` (Nov 23, 2026)](https://github.com/openmls/openmls/blob/main/CHANGELOG.md)
