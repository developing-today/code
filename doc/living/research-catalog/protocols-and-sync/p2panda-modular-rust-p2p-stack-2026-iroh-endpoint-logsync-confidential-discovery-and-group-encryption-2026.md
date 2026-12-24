---
slug: p2panda-modular-rust-p2p-stack-2026-iroh-endpoint-logsync-confidential-discovery-and-group-encryption-2026
title: "p2panda Modular Rust P2P Stack (2025–2026): p2panda-net on Iroh, Erlang-Style Supervisor, Confidential Discovery, p2panda-encryption (PCS/FS) & p2panda-auth"
category: protocols-and-sync
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - p2panda-net-encryption-and-auth-composition-over-iroh-for-id.md
  - automerge-3-and-repo-3-alpha-nov-2026-subduction-sedimentree-keyhive-beekem-and-author-masking-2026.md
---

# `p2panda` Modular Rust P2P Stack (2025–2026): `p2panda-net` on `Iroh`, Erlang-Style `Supervisor`, Confidential Discovery, `p2panda-encryption` (PCS/FS) & `p2panda-auth`

## Summary

Refactored into a **modular, data-type-agnostic, Apache-2.0/MIT Rust crate suite** (`p2panda-net`, `p2panda-discovery`, `p2panda-sync`, `p2panda-blobs`, `p2panda-core`, `p2panda-store`, `p2panda-spaces`, `p2panda-encryption`, `p2panda-auth`), **`p2panda`** builds directly atop **`Iroh` Endpoints** (QUIC + self-certified TLS 1.3 + QAD/TURN) and **Erlang-inspired Actor Supervision Trees**—offering **Confidential Topic Discovery**, **LogSync** with prefix-based deletion & fork tolerance, and **decentralized group encryption with post-compromise security (PCS) & optional forward secrecy (FS)** while letting apps bring any CRDT (`Automerge`, `Yjs`) or raw bytes.

## Architecture & Evolution

- **From Monolith (Bamboo) to Composable Crates**:
  - Dropped its legacy Bamboo log format in favor of lighter, extensible append-only logs supporting multi-log writes, pruning, **prefix-based deletion** (single tombstone across multiple logs), and fork tolerance—while making `p2panda-net` and `p2panda-discovery` completely **data-type agnostic**.
- **`p2panda-net` on `Iroh` + Actor `Supervisor`**:
  - Uses **`Iroh` Endpoint** for direct QUIC hole-punched connections, `Gossip` (HyParView/PlumTree) for ephemeral awareness/presence, and `LogSync` (initial catch-up switching seamlessly to live gossip push).
  - Internal Actor Model with an opt-in Erlang-style **`Supervisor`** automatically restarts crashed network/sync modules.
  - **Privacy-by-Default**: **Confidential Discovery & Sync** only exchanges metadata/data with peers who already know the topic; **`mDNS` is disabled by default** to prevent LAN leakage; callers fully control bootstrap/relay servers.
- **Decentralized Group Crypto & Auth**:
  - `p2panda-encryption` + `p2panda-spaces` provide multi-device group encryption (PCS + optional FS), paired with `p2panda-auth` for decentralized per-member permissions—designed to work even over **post-internet broadcast transports** (LoRa, BLE, packet radio, USB sticks).

## Design Trade-Offs & Failure Modes

- **Pre-`v1.0.0` API Stability**: The upstream repository explicitly warns that APIs are under active development and subject to breaking changes until `v1.0.0`.
- **Network Identifier Confidentiality**: `p2panda-net` docs note that network partition identifiers are not yet secret (`#965`)—rely on Confidential Discovery topics + `p2panda-encryption` for payload/topic confidentiality.

## Cross-Platform, Wasm & Android Implications

- Native Rust crates target Linux/macOS/Windows/Android/iOS, with experimental **`p2panda-ffi`** (`UniFFI` for Node.js, Python, Go) and `p2panda-gobject` bindings; `Iroh` transport handles NAT traversal across mobile/desktop peers.

## Concrete Relevance to `developing-today/code`

- **`id` Modular P2P Composition**: Evaluate **[composing `p2panda-encryption` / `p2panda-auth` / `p2panda-net` over `Iroh 1.0` for `id`](p2panda-net-encryption-and-auth-composition-over-iroh-for-id.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Crate architecture (`p2panda-net`, `p2panda-discovery`, `p2panda-sync`, `p2panda-blobs`, `p2panda-core`, `p2panda-store`, `p2panda-spaces`, `p2panda-encryption`, `p2panda-auth`, `p2panda-ffi`), `Iroh` Endpoint + QUIC/TLS 1.3/QAD/TURN, Erlang-style `Supervisor`, Confidential Discovery, `mDNS` off by default, pre-`v1.0.0` stability warning, and Apache-2.0/MIT licensing are verified from `github.com/p2panda/p2panda`, `docs.rs/p2panda-net`, and `p2panda.org/2024/12/06/p2panda-release.html`.

## Primary Citations

- [Docs.rs — `p2panda-net` Crate Documentation (`Iroh` Endpoint, `Supervisor`, Confidential Discovery, `LogSync`)](https://docs.rs/p2panda-net)
- [GitHub — `p2panda/p2panda` (Modular Rust Crate Suite, `p2panda-encryption`, `p2panda-auth`, `UniFFI`)](https://github.com/p2panda/p2panda)
- [p2panda Blog — Modular Architecture & Post-Internet Broadcast Design (`BLAKE3`, `Iroh`, `CRDT`-Agnostic)](https://p2panda.org/2024/12/06/p2panda-release.html)
