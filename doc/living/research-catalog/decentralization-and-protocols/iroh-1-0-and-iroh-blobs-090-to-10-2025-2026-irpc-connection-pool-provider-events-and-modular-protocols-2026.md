---
slug: iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026
title: "Iroh 1.0 & iroh-blobs 0.90–1.0 (Jul 2025 – Nov 2026): Modular Protocol Split, irpc Namespaced Store, ConnectionPool & Hash-Gated Provider Events"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - iroh-1-0-blobs-connection-pool-and-hash-acl-for-id.md
  - p2panda-modular-rust-p2p-stack-2026-iroh-endpoint-logsync-confidential-discovery-and-group-encryption-2026.md
---

# `Iroh 1.0` & `iroh-blobs` `0.90`–`1.0` (Jul 2025 – Nov 2026): Modular Protocol Split, `irpc` Namespaced Store, `ConnectionPool` & Hash-Gated Provider Events

## Summary

Culminating in **`iroh 1.0`** (with `n0-computer/iroh-blobs` landing `[breaking] Update to iroh 1.0 (#239)` in **November 2026**), `n0` extracted `iroh-blobs`, `iroh-gossip`, and `iroh-docs` into standalone protocol repositories, deprecated the monolithic `iroh` CLI/client, and completely rewrote `iroh-blobs` (`0.90` -> `0.95` -> `1.0`) around **`irpc`-backed namespaced sub-APIs**, a bounded **`ConnectionPool`** (`get_or_connect` + `ConnectionRef`), zero-copy `Bytes` request/response streams (enabling transparent on-the-wire compression in `sendme`), and **`irpc` provider events** (`EventMask` hash-allowlist gating).

## Architecture & Evolution

- **Modular `iroh 1.0` Architecture**:
  - `iroh` core is now a lean QUIC P2P transport (`Endpoint` + hole-punching + relays), while `iroh-blobs` (`BLAKE3`/Bao verified streaming), `iroh-gossip`, and `iroh-docs` live in independent crates/repos.
  - **`iroh-blobs` `0.90`+ Rewrite**: Replaced dual in-process/RPC APIs with clean newtype sub-APIs (`tags`, `remote`, `downloads`, `blobs`, `store`) over `irpc`.
- **`ConnectionPool` & Provider Event Gating (`0.93`–`0.95` -> `1.0`)**:
  - `ConnectionPool::get_or_connect` caps open peer connections via configurable `idle_timeout`, `connect_timeout`, `max_connections`, and `on_connected` hooks—callers hold a `ConnectionRef` so active connections are never prematurely evicted.
  - **Hash-Gated Serving**: Provider events implemented as an `irpc` protocol (`EventMask`) let applications approve or reject each incoming `Get` request per `BLAKE3` `Hash`—enabling clean authorization gates (`limit_by_hash`) before serving blobs.
  - Zero-copy `Bytes` stream/sink traits with `stop`/`reset`/`stopped` primitives allow wrapping `iroh-blobs` with transparent compression without pre-compressing files in the blob store.

## Design Trade-Offs & Failure Modes

- **Breaking Upgrade Path (`0.35.x` -> `0.9x` -> `1.0`)**: Both storage internals and APIs were rewritten—do not build new `id`/`Fleet` code against legacy `0.35.x`; target `iroh 1.0` + `iroh-blobs` `1.0`-compatible releases directly.
- **QUIC Multipath API Evolution**: `n0` notes that code awaiting a single "direct connection" will evolve as QUIC multipath lands—avoid hard-coding single-path assumptions.

## Cross-Platform, Wasm & Android Implications

- Pure Rust (`quinn`/QUIC) runs natively on Linux, macOS, Windows, iOS, and Android (`16 KB` ELF compliant via `NDK r28+`), with lightweight in-memory `iroh-blobs` usable without persistent disk storage.

## Concrete Relevance to `developing-today/code`

- **Authorized Blob Sync for `id`**: Design **[an `iroh 1.0` `ConnectionPool` + `EventMask` hash-ACL blob server for `id`](iroh-1-0-blobs-connection-pool-and-hash-acl-for-id.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Extraction of `iroh-blobs`/`iroh-gossip`/`iroh-docs` from `iroh`, deprecation of monolithic CLI/client, `iroh-blobs 0.90` storage/API rewrite over `irpc`, `0.95` `ConnectionPool` (`Options`, `ConnectionRef`), zero-copy `Bytes` stream/sink traits, `0.93+` `irpc` provider `EventMask` (`limit_by_hash`), and `n0-computer/iroh-blobs` `[breaking] Update to iroh 1.0 (#239)` (Nov 13, 2026) are verified directly from `iroh.computer` and `github.com/n0-computer/iroh-blobs`.

## Primary Citations

- [GitHub — `n0-computer/iroh-blobs` `CHANGELOG.md` (`Update to iroh 1.0 (#239)`, Nov 13, 2026)](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)
- [Iroh Blog — `iroh-blobs 0.95`: `ConnectionPool`, Zero-Copy Streams & Provider Events (Oct 13, 2025)](https://www.iroh.computer/blog/iroh-blobs-0-95-new-features)
- [Iroh Blog — `iroh-blobs v0.90` Rewrite & `irpc` Upgrade Guide (Jul 4, 2025)](https://www.iroh.computer/blog/iroh-blobs-0-90-changes)
- [Iroh — `1.0` Roadmap (Modular Protocol Split, Updated Feb 9, 2026)](https://www.iroh.computer/roadmap)
