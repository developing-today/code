# Research Library Status — Lane 2 Batch 049 (`decentralization-and-protocols`)

- **Lane**: `research-library-lane2` (`decentralization-and-protocols`)
- **Batch**: `lane2-b049`
- **Bundle**: `research-library-lane2-b049-v1`
- **Base SHA**: `2f7813b1472da5772ce99794033078caf6c29fa2`
- **Completed At**: `2026-12-23`
- **Next Refresh Target**: `2027-06-23`
- **Tracking**: `Refs #20785`

## Completed Items in This Batch

| Slug | Type | Status | Last Researched | Next Refresh | Related | Key Takeaways | Gaps / Follow-Ups |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `yrs-025-to-028-rust-yjs-crdt` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [`yrs`](./decentralization-and-protocols/yrs-025-to-028-2025-2026-rust-yjs-crdt-ywasm-c-ffi-deep-nesting-dos-and-reporter-node-rewrite-2026.md), [Starter](./decentralization-and-protocols/starter-yrs-028-encrypted-tail-folding-and-decode-depth-guards-for-id-and-super-2026.md), [CRDT Comparison](./decentralization-and-protocols/automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md) | `yrs 0.28.2` (~719K/mo) offers Rust/Wasm/FFI Yjs parity + encrypted tail folding, but exposes recursive-nesting stack-overflow DoS and `Update::merge_updates` `#798`; `#795` removes `Doc` locks and observers. | Track `#795` release version/date; benchmark `yrs` vs. Loro tombstone growth on 10K-edit docs. |
| `blake3-180-to-189-and-bao-tree` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [BLAKE3 & `bao-tree`](./decentralization-and-protocols/blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md), [Starter](./decentralization-and-protocols/starter-blake3-189-hazmat-and-bao-tree-verified-streaming-for-id-and-nix-cache-2026.md), [Iroh 1.0](./decentralization-and-protocols/iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md) | `1.8.0` `blake3::hazmat` retired Iroh's fork; `1.8.4` added ~20% `wasm32_simd` & `no_std` x86 SIMD; `1.8.7` dropped compromised `arrayref`; `1.8.9` fixed AVX2/AVX-512 overreads. | Benchmark `wasm32_simd` in Cloudflare Workers and 16 KiB `bao-tree` outboards for Nix NARs. |
| `nats-server-214-to-215-refresh` | Refresh (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [NATS 2.14–2.15](./decentralization-and-protocols/nats-server-214-to-215-2026-refresh-fast-batch-publish-server-scheduling-leafnode-reload-safe-stream-moves-and-pq-mldsa-2026.md), [Starter](./decentralization-and-protocols/starter-nats-215-pq-mldsa-nkeys-and-leafnode-hot-reload-for-fleet-and-super-2026.md), [NATS 2.11–2.12](./decentralization-and-protocols/nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md) | `2.13` skipped; `2.14` adds Fast Batch Publish, ADR-51 scheduling/downsampling, Leafnode hot-reload; `2.15` adds safe desired-state stream moves & PQ ML-DSA/X-Wing `#9004`; `N`-only patch policy starts Jan 15, 2027. | Validate ML-DSA dual-key leafnode auth in staging and confirm `tzdata` consistency if using ADR-51 cron. |

## Newly Queued Items for Next Lane 2 Batch (`lane2-b050`)
- **`y-crdt#795` / `yrs 0.29+` & `y-octo` (AFFiNE Rust Yjs) Comparative Audit** — follow up on `y-crdt#795` lockless `Reporter`/`Node` stabilization vs. AFFiNE's `y-octo`.
- **Willow Protocol (`willow-rs` / Meadowcap / Drop-in Sync) `2026` Refresh** — verify latest `willow-rs` / `earthstar` / Meadowcap spec and Rust implementation progress.
- **QUIC Multipath & HTTP/3 WebTransport (`quinn` / `iroh` / RFC 9297–9298 / `MASQUE`) `2026` Deep Dive** — compare multipath QUIC handoff and WebTransport datagram framing for mobile/edge `id` & `fleet` links.
