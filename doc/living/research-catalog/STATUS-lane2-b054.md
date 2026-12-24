# Research Library Status Tracker — Lane 2 Batch `b054`

- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b054`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Completed & Refreshed in `lane2-b054`

| Slug                                                                      | Category                                      | Lane                             | Status           | Last Researched | Next Refresh | Related Items                                                                                                                                                                                    | Issue / Tracking | Key Takeaways                                                                                                                                                                                                                            | Gaps                                                                                         |
| ------------------------------------------------------------------------- | --------------------------------------------- | -------------------------------- | ---------------- | --------------- | ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| `webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026` | Real-Time Transport, HTTP/3 & Media Protocols | `decentralization-and-protocols` | `r2`             | `2026-12-24`    | `2027-06-24` | `moqt-and-webtransport-fallback-architecture-for-id-streaming-starter`, `wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026` | `Refs #20785`    | Safari 26.4 (Mar 2026) made WebTransport Baseline; IETF reached `webtrans-http3-17` & `moq-transport-22`/`23` (Meta Instagram Live MoQ ingest Oct 2026); WHIP `RFC 9725` remains the 2026 production standard; UDP/443 fallback required | Native browser MoQ API timeline; standardized MoQ DRM/telemetry                              |
| `ink-and-switch-beekem-keyhive-and-livelymerge-local-first-2026`          | Local-First CRDTs, Decentralized AuthZ & E2EE | `decentralization-and-protocols` | `r2`             | `2026-12-24`    | `2027-06-24` | `keyhive-06-relay-access-and-automerge-repo-3-for-id-sync-starter`, `backstitch-automerge-godot-collab-and-subduction-bijou64-2026`                                                              | `Refs #20785`    | Keyhive `0.6` landed Keyline, causal encryption, BeeKEM hardening & removed World Public DoS vector; `automerge-repo 3.0-alpha` rebuilt on Subduction; `Pushwork` proved Relay-only ciphertext sync; `Livelymerge` hit 64× speedup       | Keyhive formal third-party security audit; metadata privacy on relays                        |
| `noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026`           | P2P Networking, QUIC & Content-Addressed Sync | `decentralization-and-protocols` | `r2` (refreshed) | `2026-12-24`    | `2027-06-24` | `noq-quic-multipath-qlog-diagnostics-for-id-and-fleet-starter`, `iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026`                    | `Refs #20785`    | `noq` (Mar 2026) moves QUIC Multipath, NAT Traversal, QAD (replacing STUN), and multipath QLog natively into QUIC; `iroh-blobs` decoupled as standalone BLAKE3 verified-streaming crate over ALPN `Router`                               | IETF QUIC Multipath & NAT Traversal final RFC convergence; `iroh-blobs` 1.0 GA stabilization |

## Starter Drafts Added in `lane2-b054`

- `moqt-and-webtransport-fallback-architecture-for-id-streaming-starter` (`r1`, refresh `2027-03-24`)
- `keyhive-06-relay-access-and-automerge-repo-3-for-id-sync-starter` (`r1`, refresh `2027-03-24`)
- `noq-quic-multipath-qlog-diagnostics-for-id-and-fleet-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane2-b055+`

- `partial-mls-ratchet-tree-options-openmls-vs-mls-rs-2026` (IETF Partial MLS / out-of-band ratchet trees, `openmls` vs. AWS `mls-rs` mobile & Wasm trade-offs)
- `nats-212-jetstream-raft-and-leaf-nodes-for-fleet-2026` (NATS 2.12+ JetStream, leaf-node edge sync, and NKey/JWT decentralized auth refresh)
- `willow-meadowcap-and-earthstar-2026-spec-status` (Willow protocol, Meadowcap capability chains, and Wasm/Rust implementation maturity refresh)
- `blake3-bao-verified-streaming-and-iroh-blobs-range-proofs-2026` (Bao tree layout, chunk group sizing, and Cloudflare R2 / P2P hybrid range-proof caching)
