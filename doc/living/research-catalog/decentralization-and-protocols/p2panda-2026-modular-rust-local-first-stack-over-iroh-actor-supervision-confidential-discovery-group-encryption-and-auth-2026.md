---
slug: p2panda-2026-modular-rust-local-first-stack-over-iroh-actor-supervision-confidential-discovery-group-encryption-and-auth-2026
title: "p2panda (2026): Modular Rust Local-First Stack over Iroh (p2panda-net Erlang-Style Supervision Trees, p2panda-discovery, p2panda-encryption, p2panda-auth & UniFFI Bindings)"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - p2panda-encryption-and-auth-integration-over-iroh-for-id.md
  - willow-25-meadowcap-final-drop-format-lcmux-and-willow-rs-go-interop-2025-2026.md
---

# `p2panda` (2026): Modular Rust Local-First Stack over `Iroh` (`p2panda-net` Erlang-Style Supervision Trees, `p2panda-discovery`, `p2panda-encryption`, `p2panda-auth` & `UniFFI` Bindings)

## Summary

**`p2panda`** (`github.com/p2panda/p2panda`, dual MIT/Apache-2.0, EU Horizon 2020 NGI-funded) has matured into a 10-crate, data-type-agnostic Rust local-first P2P toolkit built directly atop **`Iroh`** (`QUIC`, self-certified TLS 1.3, QAD/STUN, TURN relays, `BLAKE3`, `Ed25519`, `CBOR`, `SQLite`)—contributing two rare, high-value building blocks missing from bare `Iroh`: **`p2panda-encryption`** (decentralized group encryption with post-compromise security and optional forward secrecy) and **`p2panda-auth`** (decentralized per-member group permissions).

## Architecture & Modular Crate Map

- **Networking & Resilience (`p2panda-net`, `p2panda-discovery`)**:
  - Uses `iroh::Endpoint` for direct + relayed connectivity; performs initial eventual-consistent `LogSync` and seamlessly transitions to live gossip push for ephemeral presence/cursors.
  - Implements internal modules as **Erlang-inspired Actor Supervision Trees** (`supervisor` feature) that automatically monitor and restart failed tasks.
  - Privacy-by-default: **mDNS is disabled by default** to avoid LAN leakage, and **Confidential Discovery** only reveals node/application data to peers already knowing the shared topic.
- **Data, Blobs & Group Security**:
  - `p2panda-core` (extensible operation types from Internet down to LoRa, BLE, and packet radio), `p2panda-sync`, `p2panda-blobs`, `p2panda-store` (SQLite/memory/FS), `p2panda-stream`, `p2panda-spaces` (multi-device groups), `p2panda-encryption`, and `p2panda-auth`.
  - Experimental cross-language FFI via **`p2panda-ffi`** (`UniFFI` for Node.js, Python, Go) and **`p2panda-gobject`**.

## Design Trade-Offs & Failure Modes

- **Alpha / Pre-`1.0` API Churn**: Upstream explicitly warns that core data types and APIs are **not yet stable for production use** until `v1.0.0`.
- **Network Identifier Visibility**: `p2panda-net` docs note that network partition identifiers are **not yet secret** (tracked upstream in `#965`), and relay/bootstrap servers can still observe connection metadata.

## Concrete Relevance to `developing-today/code`

- **`id` Encrypted Multi-Device Groups**: Prototype **[`p2panda-encryption` + `p2panda-auth` alongside `id`'s `Iroh` transport](p2panda-encryption-and-auth-integration-over-iroh-for-id.md)** so `id` gains post-compromise group encryption without reinventing MLS/DCGKA.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: All 10 `p2panda-*` crates, dual MIT/Apache-2.0 license, `iroh` + `BLAKE3`/`Ed25519`/`CBOR`/`SQLite` stack, Erlang-style Actor Supervision Trees, `LogSync` -> gossip transition, mDNS disabled by default, network-ID non-secrecy (`#965`), `UniFFI`/`GObject` experimental bindings, EU NGI grants, and explicit Alpha / pre-`v1.0` status are verified directly from `github.com/p2panda/p2panda`, `docs.rs/p2panda-net`, and `openhaven.net` (Oct 29, 2026).

## Primary Citations

- [GitHub — `p2panda/p2panda` (10-Crate Modular Local-First Rust Toolkit & Alpha Notice)](https://github.com/p2panda/p2panda)
- [Docs.rs — `p2panda-net` (`Iroh` Endpoint, Actor Supervision Trees, `LogSync`, Privacy Notes)](https://docs.rs/p2panda-net)
- [OpenHaven — `p2panda` Protocol Investigation (Oct 29, 2026)](https://openhaven.net/protocols/p2panda)
