# Research Library Status — Lane 2 (`decentralization-and-protocols`), Batch 048

- **Batch ID**: `research-library-lane2-b048-v1`
- **Date**: `2026-12-23`
- **Base Commit**: `453bc17a2e5a3e052a42de538146f6c9223f689c`
- **Tracking**: `Refs #20785`
- **Scope**: Decentralization, P2P, Local-First, CRDTs, HTTP/3, WebTransport, IPFS, MLS & Messaging Protocols

## Completed in Batch 048

| Artifact                                                                                                                                                                                                                                                                                                  | Tier | Topic                                                                                                                                                 |
| :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--- | :---------------------------------------------------------------------------------------------------------------------------------------------------- |
| [`wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md`](./decentralization-and-protocols/wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)                 | `r2` | `wtransport` `0.6.1`–`0.7.2`: pure-Rust WebTransport over HTTP/3 & `quinn`, `accept_with_headers`, `#297` panic fix, browser-to-Rust streams          |
| [`ipfs-kubo-039-to-0431-2025-2026-optimistic-provide-ipip-0499-service-worker-gateways-and-post-shipyard-stewardship-2026.md`](./decentralization-and-protocols/ipfs-kubo-039-to-0431-2025-2026-optimistic-provide-ipip-0499-service-worker-gateways-and-post-shipyard-stewardship-2026.md)               | `r2` | IPFS Kubo `0.39.0`–`0.43.1`: Optimistic Provide (<1s publish), IPIP-0499 deterministic CIDs, Service Worker Gateways, post-Shipyard stewardship       |
| [`nostr-nip44-nip59-and-marmot-mls-2025-2026-mdk-audit-dual-layer-exporter-secret-encryption-and-decentralized-commit-races-2026.md`](./decentralization-and-protocols/nostr-nip44-nip59-and-marmot-mls-2025-2026-mdk-audit-dual-layer-exporter-secret-encryption-and-decentralized-commit-races-2026.md) | `r2` | Nostr `NIP-44`/`NIP-59` & Marmot Protocol (MDK / RFC 9420 MLS): Least Authority Mar 2026 audit, dual-layer `exporter_secret` encryption, Commit races |
| [`starter-wtransport-browser-to-rust-http3-streams-and-datagrams-for-id-2026.md`](./decentralization-and-protocols/starter-wtransport-browser-to-rust-http3-streams-and-datagrams-for-id-2026.md)                                                                                                         | `r1` | Starter: `wtransport` browser-to-Rust HTTP/3 streams and datagrams for `id`                                                                           |
| [`starter-ipfs-kubo-optimistic-provide-and-service-worker-gateways-vs-iroh-blobs-2026.md`](./decentralization-and-protocols/starter-ipfs-kubo-optimistic-provide-and-service-worker-gateways-vs-iroh-blobs-2026.md)                                                                                       | `r1` | Starter: IPFS Kubo Optimistic Provide & Service Worker Gateways vs. `iroh-blobs`                                                                      |
| [`starter-marmot-mls-and-nip59-gift-wrap-group-encryption-patterns-for-id-2026.md`](./decentralization-and-protocols/starter-marmot-mls-and-nip59-gift-wrap-group-encryption-patterns-for-id-2026.md)                                                                                                     | `r1` | Starter: Marmot MLS & `NIP-59` gift wrap group encryption patterns for `id`                                                                           |

## Audit & Hygiene

- File-disjoint additive batch (7 new files, 0 modifications to existing files).
- Bidirectional `r2` <-> `r1` links and cross-links to Quinn, Cloudflare Quiche, Iroh 1.0/`iroh-blobs`, `rust-libp2p`, Willow, Matrix Vodozemac/OpenMLS, and Veilid verified.
- `git diff --cached --check` clean; `git apply --check` clean against `453bc17a2e5a3e052a42de538146f6c9223f689c`.

## Queued for Next Batch (`lane2-b049`)

1. **`yrs` (`0.2x`, `2025`–`2026`)**: Rust Yjs CRDT port — C/Wasm/Python FFI (`y-octo` / `yrs`), memory footprint, and interop with `yjs` `13.6`, Automerge 3.5, and Loro 1.20.
2. **NATS (`2.11`–`2.12+` / JetStream & Leaf Nodes, `2025`–`2026`)**: Subject-based pub/sub, JetStream KV/Object Store, atomic batch publishing, and edge-to-cloud leaf topologies vs. Iroh/MQTT.
3. **BLAKE3 (`1.8+` / Bao Verified Streaming & `iroh-blobs` Chunk Groups, `2025`–`2026`)**: SIMD/AVX-512/NEON/Wasm SIMD throughput, outboard `.obao` tree sizing, and verified range-request serving over HTTP/3.
