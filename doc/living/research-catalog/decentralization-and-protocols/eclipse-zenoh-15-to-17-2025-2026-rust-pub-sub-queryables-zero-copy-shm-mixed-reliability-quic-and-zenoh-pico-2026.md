---
slug: eclipse-zenoh-15-to-17-2025-2026-rust-pub-sub-queryables-zero-copy-shm-mixed-reliability-quic-and-zenoh-pico-2026
title: "Eclipse Zenoh (1.5–1.7+, 2025–2026): Rust Zero-Overhead Pub/Sub & Queryables, Zero-Copy SHM, Mixed-Reliability QUIC Datagrams & Zenoh-Pico"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - eclipse-zenoh-shm-and-quic-vs-nats-for-fleet-and-homelab.md
  - rust-libp2p-055-to-057-2025-2026-rust-2024-modular-swarm-autonat-dcutr-gossipsub-wasm-transports-and-iroh-tradeoffs-2026.md
---

# `Eclipse Zenoh` (`1.5`–`1.7+`, 2025–2026): Rust Zero-Overhead Pub/Sub & Queryables, Zero-Copy `SHM`, Mixed-Reliability `QUIC` Datagrams & `Zenoh-Pico`

## Summary

**`Eclipse Zenoh`** (`github.com/eclipse-zenoh/zenoh`, Rust `MSRV 1.75.0`, `36K SLoC`) unifies pub/sub, geo-distributed storage, and RPC-style queryables across arbitrary topologies (peer, router, client, microcontroller). Across **`1.5.0`** (Jul 28, 2025) and **`1.7.0`–`1.7.x`** (Dec 2025 – 2026), Zenoh added **unreliable and mixed-reliability QUIC** (`rel=0`, per-priority QUIC streams), safer **zero-copy shared memory (`SHM`)** across Rust/C/C++, query cancellation (`[ZEN-688]`), `axum`-backed REST plugins (dropping `async_std`), and **`Zenoh-Pico`** multicast integer key declarations (`Z_FEATURE_MULTICAST_DECLARATIONS`).

## Architecture & Key Capabilities

- **Unified Primitives (`Session`, `ZBytes`, `Queryable`, `Liveliness`)**:
  - `1.0+` made `Session` cheaply `Clone`-able and async-first (`put`, `get`, `declare_subscriber`, `declare_queryable`), splitting `Value` into zero-copy non-contiguous `ZBytes` + explicit `Encoding`.
  - Hierarchical glob key expressions plus `Liveliness` tokens and `AdvancedSubscriber` (retransmission-backed reliable pub/sub in `zenoh-ext`).
- **Transport & Zero-Copy Performance (`1.5.0`–`1.7.x`)**:
  - **QUIC Evolution**: Added unreliable QUIC datagrams (`rel=0` with configurable `initial_mtu` / MTU discovery in `1.5.0`), mixed-reliability QUIC (`#2476`), per-priority QUIC streams (`#2189`), and an option to disable UDP segmentation offload (`#2853`).
  - **Shared Memory (`SHM`)**: Redesigned `SHM` buffer alignment and watchdog storage across Rust/C/C++, hardening transport `SHM` to activate only after completed negotiation (`#2883`).
  - **Hardening & Embedded (`Zenoh-Pico`)**: Audited `unsafe fn` blocks (`unsafe_op_in_unsafe_fn`), fixed a QUIC acceptor DoS via unopened bi-streams (`#2805`), replaced `tide` with `axum`, and added STM32 ThreadX + integer-key multicast write-filtering in `Zenoh-Pico`.

## Design Trade-Offs & Failure Modes

- **Ecosystem Breadth vs. `NATS`**: `NATS JetStream` still has stronger durable-stream, atomic-batch, and KV-lease operational maturity for cloud control planes, whereas `Zenoh` wins on **co-located zero-copy `SHM`**, peer-to-peer scouting without a mandatory broker, and microcontroller (`Zenoh-Pico` / ESP32 / STM32) reach.
- **QUIC & Scouting Edge Cases**: `1.7.x` patched a `500ms` scouting delay regression (`#2493`) and loopback gossip scouting bugs (`#2755`), showing that routerless multicast/gossip discovery still needs integration tests in multi-NIC homelab setups.

## Concrete Relevance to `developing-today/code`

- **`Fleet` & Homelab Telemetry**: Evaluate **[`Eclipse Zenoh` zero-copy `SHM` + `Zenoh-Pico` (ESP32) vs. `NATS` for `Fleet` & Threadripper homelab nodes](eclipse-zenoh-shm-and-quic-vs-nats-for-fleet-and-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Zenoh 1.5.0` (Jul 28, 2025: `rel=0` QUIC datagrams, SHM redesign for Rust/C/C++, `Zenoh-TS` binary protocol, `Zenoh-Pico` STM32 ThreadX & `Z_FEATURE_MULTICAST_DECLARATIONS`), `1.7.0`–`1.7.x` (Dec 2025 – 2026: `[ZEN-688]` query cancellation, per-priority & mixed-reliability QUIC, `tide`->`axum` REST migration, `unsafe_op_in_unsafe_fn`, QUIC acceptor DoS fix `#2805`, SHM negotiation fix `#2883`, FreeBSD `#2087`), `ZBytes`/async-first `1.0` API, and `MSRV 1.75.0` / `36K SLoC` are verified directly from `zenoh.io`, `github.com/eclipse-zenoh/zenoh/releases`, and `crates.io/crates/zenoh`.
- **Vendor Claim**: Breaking `10M msg/sec` on 8-byte messages (~2x vs. `1.0.0`) is a vendor MacBook benchmark and should be reproduced on target hardware.

## Primary Citations

- [GitHub — `eclipse-zenoh/zenoh` Releases (`1.7.0`, `1.7.1` & 2026 Commits)](https://github.com/eclipse-zenoh/zenoh/releases)
- [Zenoh Blog — `Zenoh 1.5.0`: Hong (`SHM`, `QUIC` Datagrams, `Zenoh-Pico`, Jul 28, 2025)](https://zenoh.io/blog/2025-07-28-zenoh-hong/)
- [Zenoh Docs — Rust `1.0` Migration (`ZBytes`, Cloneable `Session`, Async-First API)](https://zenoh.io/docs/migration_1.0/rust/)
- [Crates.io — `zenoh` Crate Metadata (`MSRV 1.75.0`, `36K SLoC`)](https://crates.io/crates/zenoh)
