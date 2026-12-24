# Research Library Status Tracker — Lane 2 Batch `b055`

- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b055`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Completed & Refreshed in `lane2-b055`

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `nats-212-eol-2153-websocket-cves-and-jetstream-hardening-2026` | Messaging, Pub/Sub & Edge Synchronization | `decentralization-and-protocols` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `nats-websocket-hardening-and-jetstream-adr-adoption-for-fleet-starter`, `nats-server-214-to-215-2026-refresh-fast-batch-publish-server-scheduling-leafnode-reload-safe-stream-moves-and-pq-mldsa-2026` | `Refs #20785` | NATS `2.12` reached EOL (`v2.12.15`, Aug 12, 2026) while upstream hit `2.15.3`; `CVE-2026-27571` & `CVE-2026-27889` exposed pre-auth WebSocket OOM/panic risks and `CVE-2025-30215` hit cross-account `$JS.` management; JetStream API Level 2 added `ADR-51` scheduling, `ADR-50` atomic batches, `ADR-49` counters & 100k `max_buffered_msgs` | Automated Nix/container EOL guardrails; WebSocket edge proxy reference config |
| `p2panda-modular-rust-crates-spaces-encryption-and-non-internet-sync-2026` | Local-First Protocols, Modular P2P & Group Encryption | `decentralization-and-protocols` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `p2panda-spaces-uniffi-and-offline-transport-evaluation-for-id-starter`, `p2panda-v06-to-v08-and-v1-rc-2025-2026-modular-rust-crates-core-net-stream-encryption-and-archiving-aquadoggo-2026` | `Refs #20785` | 10-crate dual MIT/Apache-2.0 Rust stack (still Alpha) pairing `p2panda-core` (CBOR/Ed25519/BLAKE3 for internet, LoRa, packet radio, BLE) with `p2panda-net` (iroh), `p2panda-spaces`/`p2panda-encryption` (PCS + optional FS), `p2panda-auth`, and experimental UniFFI bindings | `v1.0.0` API freeze timeline; formal security audit of `p2panda-encryption` |
| `bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026` | Content-Addressed Storage, BLAKE3 Verified Streaming & Range Reconciliation | `decentralization-and-protocols` | `r2` | `2026-12-24` | `2027-06-24` | `bao-tree-bitfield-persistence-and-willow25-sync-benchmark-for-id-starter`, `blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026`, `negentropy-1d-vs-willow-3d-rbsr-sync-starter` | `Refs #20785` | `iroh-blobs` stores 16 KiB `bao-tree` outboards separately from raw `.data` and persists a `.bitfield` file so multi-GB partial blobs resume without multi-minute startup rehashing; Willow'25 formalized 3D range reconciliation while Earthstar 11 stayed beta without turnkey P2P discovery | Crash-consistency test harness for 3-file blob stores; Willow'25 Rust-over-Iroh interop |

## Starter Drafts Added in `lane2-b055`

- `nats-websocket-hardening-and-jetstream-adr-adoption-for-fleet-starter` (`r1`, refresh `2027-03-24`)
- `p2panda-spaces-uniffi-and-offline-transport-evaluation-for-id-starter` (`r1`, refresh `2027-03-24`)
- `bao-tree-bitfield-persistence-and-willow25-sync-benchmark-for-id-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane2-b056+`

- `partial-mls-ratchet-tree-options-openmls-vs-mls-rs-2026` (IETF Partial MLS / out-of-band ratchet trees, `openmls` vs. AWS `mls-rs` mobile & Wasm trade-offs)
- `veilid-06-onion-routing-and-iroh-hybrid-privacy-transport-2026` (Veilid `0.6` private routes vs. Iroh direct QUIC Multipath trade-offs for privacy-sensitive sync)
- `capn-web-capn-proto-rust-rpc-vs-iroh-rpc-2026` (Cap'n Web / Cap'n Proto capability RPC & promise pipelining vs. `irpc` / `iroh-rpc` over QUIC)
- `delta-chat-webxdc-realtime-sync-over-iroh-2026` (WebXDC sandboxed local-first mini-apps and Iroh-backed realtime P2P channels)
