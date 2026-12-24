# Research Library Status — Lane 2 Batch 050 (`decentralization-and-protocols`)

- **Lane**: `research-library-lane2` (`decentralization-and-protocols`)
- **Batch**: `lane2-b050`
- **Bundle**: `research-library-lane2-b050-v1`
- **Base SHA**: `1bb48281700babe9e3960cf28146b5ac600e5cfe`
- **Completed At**: `2026-12-23`
- **Next Refresh Target**: `2027-06-23`
- **Tracking**: `Refs #20785`

## Completed Items in This Batch

| Slug | Type | Status | Last Researched | Next Refresh | Related | Key Takeaways | Gaps / Follow-Ups |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `rfc-10069-multiple-paths-for-quic` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [`RFC 10069`](./decentralization-and-protocols/rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md), [Starter](./decentralization-and-protocols/starter-rfc-10069-multipath-quic-path-status-and-iroh-wifi-cellular-handoff-for-id-2026.md), [`quinn-rs`](./decentralization-and-protocols/quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md) | Standards Track `RFC 10069` (`draft-ietf-quic-multipath-21`, 2026) standardizes monotonic `Path ID`s, per-path 1-RTT PN spaces, 96-bit PPN AEAD nonces, `PATH_ACK`, `PATH_ABANDON`, and `PATH_STATUS_AVAILABLE`/`BACKUP`. | Track `quinn` and `iroh` upstream PRs implementing `RFC 10069` wire frames. |
| `p2panda-v06-to-v08-and-v1-rc` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [`p2panda` `0.8.x`](./decentralization-and-protocols/p2panda-v06-to-v08-and-v1-rc-2025-2026-modular-rust-crates-core-net-stream-encryption-and-archiving-aquadoggo-2026.md), [Starter](./decentralization-and-protocols/starter-p2panda-08-encryption-and-modular-sync-vs-iroh-willow-for-id-2026.md), [Group E2EE](./decentralization-and-protocols/matrix-sdk-crypto-vodozemac-vs-openmls-and-p2panda-encryption-for-id-2026.md) | Archived legacy `aquadoggo`/`tauri-example` (Dec 25, 2025); pivoted to modular `0.8.x` crates (`p2panda-core`, `p2panda-store`, `p2panda-stream 0.8.1`, `p2panda-net`, `p2panda-encryption v0.8.3` PCS/FS) toward `v1.0.0-rc`. | Benchmark `p2panda-encryption v0.8.3` key-rotation overhead on 50-peer offline groups. |
| `y-octo-040-vs-yrs-028` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [`y-octo` vs. `yrs`](./decentralization-and-protocols/y-octo-040-affine-rust-yjs-crdt-2025-2026-vs-yrs-028-y-crdt-795-wasm-interop-and-lean-formalization-2026.md), [Starter](./decentralization-and-protocols/starter-y-octo-040-vs-yrs-028-interop-matrix-and-fallback-eval-for-id-and-super-2026.md), [`yrs 0.28`](./decentralization-and-protocols/yrs-025-to-028-2025-2026-rust-yjs-crdt-ywasm-c-ffi-deep-nesting-dos-and-reporter-node-rewrite-2026.md) | AFFiNE's `y-octo 0.4.0` + `y-octo-wasm` passes 238/238 cross-engine Yjs interop tests alongside `yrs 0.28.2`, has a Lean formalization (3,100 decls on GigaLean), and serves as a differential-test oracle and fallback during `y-crdt#795`. | Test `y-octo 0.4.0` against deeply nested adversarial Yjs updates. |

## Newly Queued Items for Next Lane 2 Batch (`lane2-b051`)
- **HTTP/3 `MASQUE` Proxying (`RFC 9298` Connect-UDP, `RFC 9484` Connect-IP) & Cloudflare Zero Trust / `id` Relay Traversal (`2026`)** — compare MASQUE UDP/IP proxying vs. Iroh DERP/QUIC relays across restrictive enterprise NATs.
- **Automerge `3.5`–`4.x` & `samod` / `automerge-repo` (`2026`) Refresh** — check latest Rust/Wasm sync server, storage compaction, and Cloudflare Durable Objects adapters.
- **AT Protocol (`atproto`) `2026` Sync v1.1, Tap / Firehose & Self-Hosted PDS Federation** — evaluate signed MST repo sync and portable DID identity lessons for `id` and `super`.
