# Research Library Status — Lane 2 Batch `b060`

- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b060`
- **Bundle**: `research-library-lane2-b060-v1`
- **Base Commit**: `207dbf737a3a874eba1cff85cebdaf0424cdc997`
- **Completed At**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Batch Items

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `draft-ietf-quic-multipath-rfc-10069-and-rust-quic-implementations-2026` | HTTP/3 & Multipath QUIC | `decentralization-and-protocols` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `quic-multipath-rfc-10069-and-noq-path-policy-for-id-and-fleet-starter`, `noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026`, `noq-quic-multipath-qlog-diagnostics-for-id-and-fleet-starter` | `Refs #20785` | IETF published Multipath QUIC as **RFC 10069** (Nov 7, 2026; `initial_max_path_id 0x3e`, `PATH_ABANDON 0x3e75`, per-path PN spaces, 12-byte AEAD nonce floor) + `draft-huitema-quic-qlog-multipath` (Dec 1, 2026); `noq` powers `iroh >= 0.96` with `picoquic` interop while `quinn 0.11` stays single-path | Benchmark `noq` Wi-Fi ↔ cellular + relay `PATH_STATUS_BACKUP` handoff |
| `p2panda-discovery-confidential-topics-and-p2panda-blobs-2026` | Confidential Discovery & Local-First Blobs | `decentralization-and-protocols` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `p2panda-discovery-psi-and-blobs-vs-iroh-for-id-starter`, `p2panda-08-hackable-sync-api-session-authoriser-and-blobs-2026`, `iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh` | `Refs #20785` | `p2panda-discovery 0.7.1` pairs Willow-inspired salted BLAKE3 PSI (`PsiHashDiscoveryProtocol`) with IPv8-style ambient `RandomWalker` over E2EE links (no DHT/DNS); `p2panda-blobs v0.8.3` offers ~449 SLoC BLAKE3/Bao streaming; keep topic IDs high-entropy & mDNS off by default | Test standalone `p2panda-discovery` over `id` `iroh` endpoints; watch `v1.0.0` stabilization |
| `iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh` | Content-Addressed Blobs & Durability | `decentralization-and-protocols` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `iroh-blobs-0105-crash-consistency-and-custom-store-for-id-starter`, `iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026`, `nats-215-jetstream-object-store-vs-iroh-blobs-0105-verified-streaming-2026` | `Refs #20785` | `iroh-blobs 0.105.0` (Nov 13, 2026) upgrades to `irpc 1.0`, adds `Store::from_client` (`#259`), `CrashConsistency::ProcessCrash` vs. `PowerLoss` (`#351–#354`), `proto::rules`, streaming tag listings (`#344`), and GC TOCTOU fixes (`0.104.1` `#240`/`#248`); pin `iroh >= 1.4.2` to override `1.4.1` | Fault-inject `PowerLoss` vs. `ProcessCrash` on ext4/APFS/F2FS; prototype R2 `Store::from_client` |
| `quic-multipath-rfc-10069-and-noq-path-policy-for-id-and-fleet-starter` | Multipath QUIC Policy | `decentralization-and-protocols` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `draft-ietf-quic-multipath-rfc-10069-and-rust-quic-implementations-2026`, `noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026` | `Refs #20785` | Starter spec for `PATH_STATUS_BACKUP`, `PATH_ABANDON`, and multipath `qlog` in `id`/`Fleet` | Pending mobile handoff lab run |
| `p2panda-discovery-psi-and-blobs-vs-iroh-for-id-starter` | Confidential Discovery | `decentralization-and-protocols` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `p2panda-discovery-confidential-topics-and-p2panda-blobs-2026`, `iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh` | `Refs #20785` | Starter spec for high-entropy PSI topic IDs, allow-lists, and disabled-by-default mDNS | Pending `p2panda-discovery` prototype |
| `iroh-blobs-0105-crash-consistency-and-custom-store-for-id-starter` | Blob Store Upgrade | `decentralization-and-protocols` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh`, `nats-215-jetstream-object-store-vs-iroh-blobs-0105-verified-streaming-2026` | `Refs #20785` | Starter spec for `iroh-blobs 0.105.0` durability tiering, `Store::from_client`, and `iroh >= 1.4.2` | Pending workspace `Cargo.toml` bump |

## Newly Queued Next-Batch Candidates (Lane 2)

1. `bab-rs-william3-vs-blake3-bao-tree-verified-streaming-2026` — Comparing Willow's `bab_rs` / WILLIAM3 hash tree against `iroh-blobs`'s BLAKE3/Bao-tree streaming.
2. `iroh-gossip-and-p2panda-net-supervisor-actor-fault-isolation-2026` — Comparing `iroh-gossip` and `p2panda-net`'s Erlang-style `Supervisor` trees for resilient mobile P2P daemons.
3. `automerge-subduction-and-loro-12-incremental-sync-over-iroh-2026` — Benchmarking Automerge Subduction and Loro 1.2 incremental CRDT sync over `iroh 1.4.2+` QUIC streams.
4. `nats-215-jetstream-leafnodes-and-mqtt-over-quic-edge-bridge-2026` — Evaluating NATS 2.15 JetStream leaf-node clustering and edge resilience for `Fleet` and homelab nodes.
