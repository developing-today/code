# Research Library Status Tracker — Lane 2 Batch `b057`

- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b057`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Completed & Refreshed in `lane2-b057`

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `capnweb-workers-rpc-interop-session-recovery-and-stub-ownership-2026` | Object-Capability RPC, Promise Pipelining & Edge Web Transports | `decentralization-and-protocols` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `capnweb-workers-rpc-stub-ownership-and-session-recovery-for-id-starter`, `capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026`, `capnweb-vs-irpc-and-grpc-web-for-id-and-cloudflare-workers-starter` | `Refs #20785` | Cap'n Web aliases Workers' `RpcTarget` for automatic Durable Object & Service Binding proxying (`compatibility_date >= 2026-01-20` or `rpc_params_dup_stubs`), chains calls via `newHttpBatchRpcSession`, and requires explicit WebSocket `session-recovery` + boundary validation | Rust/Wasm native Cap'n Web client maturity; hibernation stub lifetime edge cases |
| `automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026` | Local-First CRDTs, Columnar Storage, E2EE Sync & Wasm Packaging | `decentralization-and-protocols` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `automerge-hexane-redb-vs-loro-120-shallow-redaction-for-id-starter`, `automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026`, `loro-crdt-and-diamond-types-late-2026-refresh` | `Refs #20785` | Automerge adds Hexane v1 (2–9x faster), `redb` sync storage, `iroh v1.0` Subduction, Document Anonymizer & BeeKEM/Keyhive; Loro `1.20.0` adds 70–90% smaller redacting shallow snapshots & `ensureMergeable*` undo safety, with a production Wasm `sourceMappingURL` strip caveat | Subduction Cloudflare Durable Objects GA status; Loro native Keyhive/MLS integration |
| `iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026` | P2P Discovery, Distributed Hash Tables, Privacy & Post-Quantum Threat Modeling | `decentralization-and-protocols` | `r2` | `2026-12-24` | `2027-06-24` | `iroh-pkarr-opt-in-discovery-and-lan-ip-filtering-for-id-starter`, `iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026`, `iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id` | `Refs #20785` | `iroh-pkarr-node-discovery` publishes `BEP44` Ed25519-signed DNS TXT records (`zbase32`) over Mainline DHT and `iroh-content-discovery` announces `SHA-1(blake3_hash)`, but Mainline is unencrypted/blockable, leaks LAN IPs & sharer IPs, and Ed25519 is non-PQ | Self-hosted `iroh-dns-server` deployment benchmarks; PQ Pkarr key-format proposals |

## Starter Drafts Added in `lane2-b057`

- `capnweb-workers-rpc-stub-ownership-and-session-recovery-for-id-starter` (`r1`, refresh `2027-03-24`)
- `automerge-hexane-redb-vs-loro-120-shallow-redaction-for-id-starter` (`r1`, refresh `2027-03-24`)
- `iroh-pkarr-opt-in-discovery-and-lan-ip-filtering-for-id-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane2-b058+`

- `masque-connect-udp-rfc-9298-and-http3-proxying-2026` (MASQUE `CONNECT-UDP` `RFC 9298` & `CONNECT-IP` `RFC 9484` proxying for P2P/Iroh relay traversal over HTTP/3)
- `keyhive-beekem-concurrent-treekem-vs-openmls-2026` (BeeKEM concurrent TreeKEM CGKA paper vs. RFC 9420 MLS for offline-first local-first groups)
- `nats-jetstream-215-object-store-vs-iroh-blobs-2026` (NATS 2.15 JetStream Object Store / KV replication vs. `iroh-blobs` for `fleet` edge sync)
- `blake3-simd-avx512-neon-and-bao-streaming-verification-2026` (BLAKE3 1.x SIMD throughput, `bao-tree` 16 KiB outboard overhead & Wasm SIMD128 verification)
