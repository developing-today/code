---
slug: p2panda-modular-rust-crates-iroh-net-encryption-and-auth-2026
title: "p2panda Modular Rust Stack (2026): p2panda-net on Iroh, p2panda-encryption (PCS/FS), p2panda-auth, p2panda-spaces & p2panda-blobs"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - p2panda-encryption-and-auth-crates-for-id-multi-device-groups.md
---

# `p2panda` Modular Rust Stack (2026): `p2panda-net` on `Iroh`, `p2panda-encryption` (PCS/FS), `p2panda-auth`, `p2panda-spaces` & `p2panda-blobs`

## Summary

**`p2panda`** (`github.com/p2panda/p2panda`, dual-licensed **Apache-2.0 / MIT**, actively maintained in late 2026, pre-`v1.0.0`) rebuilt itself from a monolithic Bamboo-based framework into a **data-type-agnostic, modular Rust crate suite** layered on **`Iroh`** (QUIC + TLS 1.3 + QAD/STUN/TURN): allowing apps to mix-and-match `p2panda-net` (Erlang-inspired actor `Supervisor` + Confidential Topic Discovery + `LogSync` + gossip), **`p2panda-encryption`** (group E2EE with post-compromise security and optional forward secrecy), **`p2panda-auth`** (decentralized per-member permissions), **`p2panda-spaces`** (multi-device groups), and **`p2panda-blobs`** with _any_ CRDT (`Automerge`, `Yjs`, `Loro`) or raw bytes.

## Architecture & Evolution

- **Modular Crate Decomposition (`p2panda/p2panda`)**:
  - **`p2panda-core`**: Replaced `Bamboo` with a lighter, fork-tolerant append-only log supporting multi-log writes, automatic pruning, and single-tombstone **prefix-based deletion**—designed to work even over BLE, LoRa, packet radio, or USB sneakernets!
  - **`p2panda-net` & `p2panda-discovery`**: Built directly on **`iroh` Endpoint**, adding Confidential Topic Discovery (reveals data only to peers who already know the topic), ephemeral gossip, `LogSync` -> live-mode handoff, Erlang-style actor supervision trees (`supervisor` feature), and privacy-by-default (`mDNS` disabled by default).
  - **`p2panda-encryption`, `p2panda-auth`, `p2panda-spaces`**: Provides decentralized multi-device group key management with post-compromise security (PCS), optional forward secrecy (FS), and fine-grained per-member permissions—filling the exact E2EE group-auth gap above raw `Iroh`!
  - **FFI & Bindings**: Experimental `p2panda-ffi` (**UniFFI** for Node.js, Python, Go) and `p2panda-gobject` (GLib/GObject).

## Design Trade-Offs & Failure Modes

- **Pre-`v1.0.0` API Stability**: Upstream explicitly warns that core data types and user-facing APIs may still undergo breaking changes until `v1.0.0`.
- **Network Identifier Metadata**: `p2panda-net` notes that network partition identifiers are not yet secret (`#965`), and relay/STUN servers can observe connection metadata unless self-hosted.

## Cross-Platform, Wasm & Android Implications

- Pure Rust crates with `UniFFI` (`p2panda-ffi`) make `p2panda-encryption` and `p2panda-auth` reusable across Linux/macOS/Android/iOS alongside `Iroh`.

## Concrete Relevance to `developing-today/code`

- **Group E2EE Over `Iroh`**: Evaluate **[`p2panda-encryption` + `p2panda-auth` crates for `id` multi-device groups](p2panda-encryption-and-auth-crates-for-id-multi-device-groups.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Dual Apache-2.0/MIT license, modular crate lineup (`p2panda-net`, `p2panda-discovery`, `p2panda-sync`, `p2panda-blobs`, `p2panda-core`, `p2panda-store`, `p2panda-stream`, `p2panda-spaces`, `p2panda-encryption`, `p2panda-auth`, `p2panda-ffi`), `Iroh` transport + Erlang-style `Supervisor`, Bamboo removal in favor of prunable/prefix-deletable logs, `mDNS` disabled by default, and pre-`v1.0.0` stability warning are verified from `github.com/p2panda/p2panda`, `docs.rs/p2panda-net`, and `p2panda.org`.

## Primary Citations

- [GitHub — `p2panda/p2panda` (Modular Rust Crates, `p2panda-encryption`, `p2panda-auth`, `p2panda-ffi`)](https://github.com/p2panda/p2panda)
- [Docs.rs — `p2panda_net` (`Iroh` Endpoint, `LogSync`, Actor `Supervisor`, Privacy Posture)](https://docs.rs/p2panda-net)
- [`p2panda` Blog — Modular Rewrite & Bamboo Removal](https://p2panda.org/2024/12/06/p2panda-release.html)
