# Research Library Status Tracker — Lane 2 Batch `b056`

- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b056`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Completed & Refreshed in `lane2-b056`

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `openmls-09-async-storage-subgroup-branching-reinit-and-pq-caveats-2026` | End-to-End Group Encryption, MLS (RFC 9420) & Post-Quantum Crypto | `decentralization-and-protocols` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `openmls-async-storage-and-subgroup-branching-for-id-starter`, `openmls-07-to-09-and-rfc9420-2025-2026-treekem-libcrux-pq-interop-breaks-and-storage-migration-2026`, `openmls-09-vs-keyhive-and-vodozemac-for-id-group-encryption-2026` | `Refs #20785` | OpenMLS `0.9.0` (Aug 2026) dropped non-self-describing storage & hardened `AppDataUpdate`; `main` added `async` storage (`#1923`, **not cancel-safe**), `RFC 9420` subgroup branching (`§11.3`), ReInit (`§11.2`), and `VerifyAt` clocks; all 10 PQ suites remain on provisional non-IANA code points | Final IANA PQ MLS code points; `openmls 0.10` release cut with async storage |
| `veilid-057-veilidchat-beta-and-openarchive-veilid-iroh-blobs-hybrid-2026` | Privacy-Preserving P2P Overlays, Onion Routing & Hybrid Sync | `decentralization-and-protocols` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `veilid-iroh-hybrid-readiness-and-maintenance-checklist-for-id-starter`, `veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026`, `veilid-private-routes-plus-iroh-blobs-hybrid-for-id` | `Refs #20785` | `veilid-core 0.5.7` (Jul 2026, MPL-2.0, ~138K SLoC) & VeilidChat Public Beta (Sep 28, 2026); OpenArchive's `veilid-iroh-blobs` proves Veilid+Iroh hybridization works but highlights 7-crate `[patch.crates-io]` fork drift, Android JNI init fixes, and bootstrap readiness races | Upstream `veilid-core 0.6` release & upstreamed Iroh transport plugin without fork patches |
| `webxdc-realtime-iroh-channels-and-broadcast-privacy-semantics-2026` | Sandboxed Local-First Mini-Apps, Iroh P2P & Privacy Semantics | `decentralization-and-protocols` | `r2` | `2026-12-24` | `2027-06-24` | `webxdc-dual-channel-iroh-pattern-for-id-and-roc-arcade-starter`, `delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026`, `webxdc-zip-sandbox-over-iroh-vs-roc-arcade-cartridge-distribution-for-id-2026` | `Refs #20785` | WebXDC pairs durable `sendUpdate()` with lazy, ephemeral, forward-secret `joinRealtimeChannel()` over Iroh; Dec 14, 2026 maintainer clarification confirmed broadcast-channel WebXDC apps connect subscribers P2P even when the owner is offline, requiring explicit privacy flags | Standardized WebXDC broadcast-privacy consent UX; relay-only mode for anonymous rooms |

## Starter Drafts Added in `lane2-b056`

- `openmls-async-storage-and-subgroup-branching-for-id-starter` (`r1`, refresh `2027-03-24`)
- `veilid-iroh-hybrid-readiness-and-maintenance-checklist-for-id-starter` (`r1`, refresh `2027-03-24`)
- `webxdc-dual-channel-iroh-pattern-for-id-and-roc-arcade-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane2-b057+`

- `capnweb-session-recovery-and-promise-pipelining-workers-2026` (Cloudflare Cap'n Web schema-less JSON ocap RPC, WebSocket session recovery & Workers integration)
- `loro-1x-crdt-fugue-tree-and-automerge-3-benchmark-2026` (Loro vs. Automerge 3.x memory footprint, rich-text/tree CRDT ops & Wasm size)
- `iroh-dns-pkarr-and-mainline-dht-discovery-hardening-2026` (Pkarr signed DNS packets, `dns.iroh.link`, and self-hosted discovery resilience)
- `masque-connect-udp-rfc9298-and-http3-proxying-for-fleet-2026` (MASQUE `CONNECT-UDP` / `CONNECT-IP` over HTTP/3 for enterprise firewall traversal)
