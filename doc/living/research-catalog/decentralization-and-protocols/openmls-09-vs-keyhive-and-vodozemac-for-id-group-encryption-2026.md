# Starter Synthesis: OpenMLS `0.9` vs. Keyhive & `vodozemac` for `id` Group Encryption

- **Slug**: `openmls-09-vs-keyhive-and-vodozemac-for-id-group-encryption-2026`
- **Category**: `decentralization-and-protocols`
- **Lane**: Lane 2 — Decentralization & Protocols
- **Status**: `r1` (starter synthesis)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [OpenMLS `v0.7.0`–`v0.9.0` & RFC 9420 Deep Dive](./openmls-07-to-09-and-rfc9420-2025-2026-treekem-libcrux-pq-interop-breaks-and-storage-migration-2026.md)
  - [Matrix `2.0` & `vodozemac 0.11.2`](./matrix-2-0-simplified-sliding-sync-msc4186-native-oidc-matrix-rust-sdk-0191-and-vodozemac-0112-2026.md)
  - [Jazz CoValues / CoJSON E2EE Local-First CRDT](./jazz-covalues-cojson-e2ee-local-first-crdt-2026.md)

## Key Takeaways

- **OpenMLS `0.9.0`** (Rust 1.91 MSRV, `openmls_libcrux_crypto`, `openmls_sqlite_storage`, CBOR-only self-describing storage) is production-ready for **sequenced** group E2EE (e.g., NATS JetStream or relay-ordered rooms), provided teams pin classic ciphersuites until PQ-MLS wire formats stabilize (avoiding the post-`0.9` ML-KEM/X-Wing interop break).
- **`vodozemac`** remains simpler for small pairwise/Megolm chats, while **Keyhive/BeeKEM** (and `p2panda-encryption`) better handle offline-first concurrent multi-writer CRDT edits without a central Delivery Service.
- **`id` Engineering Rule**: Store all persistent group crypto state in self-describing CBOR (never `bincode`) so schema migrations never brick user vaults.

## Open Gaps

- Benchmark `openmls_libcrux_crypto 0.4.0` commit/merge latency in `wasm32-unknown-unknown` for 50- and 500-member groups.
