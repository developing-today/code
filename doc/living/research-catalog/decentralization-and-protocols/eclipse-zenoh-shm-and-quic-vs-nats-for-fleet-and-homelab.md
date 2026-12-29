---
slug: eclipse-zenoh-shm-and-quic-vs-nats-for-fleet-and-homelab
title: "Evaluating Eclipse Zenoh SHM & Zenoh-Pico vs. NATS for Fleet & Homelab Telemetry"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-26"
related_items:
  - eclipse-zenoh-15-to-17-2025-2026-rust-pub-sub-queryables-zero-copy-shm-mixed-reliability-quic-and-zenoh-pico-2026.md
  - nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md
  - nats-212-atomic-batch-and-per-message-ttl-for-fleet-and-super.md
  - async-nats-045-to-053-orbit-rs-cargo-feature-unification-and-2027-nats-release-policy-for-fleet-and-super-2026.md
---

# Evaluating `Eclipse Zenoh` `SHM` & `Zenoh-Pico` vs. `NATS` for `Fleet` & Homelab Telemetry

## Executive Summary

**`Eclipse Zenoh`** (`1.5.0`+, July 2025 – 2026) and **`NATS` + `JetStream`** (`2.12`–`2.15`, 2025–2026) solve overlapping but distinct layers of a homelab and `Fleet` messaging architecture. `Zenoh` excels at **ultra-low-latency local IPC via zero-copy shared memory (`SHM`)**, **unreliable/mixed-reliability QUIC datagrams (`rel=0`)**, **weighted mesh routing**, and **constrained-microcontroller telemetry via `Zenoh-Pico`** (ESP32, STM32, Arduino, Zephyr with `Z_FEATURE_MULTICAST_DECLARATIONS` integer key compression and subscriber-aware write filtering). **`NATS JetStream`** excels as a **durable, operationally turnkey control plane**, shipping Raft-replicated streams, **atomic batch publish (`2.12`, EOB commit in `2.14`)**, **per-message TTL (`Nats-TTL`)**, **scheduled downsampling (`2.14`)**, KV buckets, and isolated leaf nodes. For `Fleet` and homelab infrastructure (Threadripper cluster + ESP32 power/sensor nodes), the cleanest architecture is **complementary rather than either/or**: use **`NATS JetStream`** as the durable cluster control plane and job/event bus, and deploy **`Zenoh` `SHM` + `Zenoh-Pico`** selectively where zero-copy intra-host media/sensor throughput or ESP32-native peer-to-peer/multicast bridging justifies a second transport—hardened behind strict network boundaries given C parser CVE risks in `zenoh-pico`.

## Architecture, History & Evolution

1. **Eclipse Zenoh (`1.5.0` "Hong", July 28, 2025 → `1.7.x`, 2026)**:
   - Unifies pub/sub, geo-distributed storage, and RPC-style queryables in Rust across peer, router, client, and microcontroller (`Zenoh-Pico` in C) topologies.
   - **`SHM` Overhaul (`1.5.0`)**: Simplified the Rust/C/C++ `SHM` API, fixed arena metadata-segment exhaustion stalls (dynamic expansion), made `SHM` buffers own their underlying segment handle for lifetime safety, added in-place relayout/resize, and introduced alignment builders (`for_type()`, `for_val()`).
   - **QUIC Datagrams & Weighted Routing (`1.5.0`)**: Enabled unreliable QUIC datagrams via `rel=0` on QUIC locators with configurable `initial_mtu` and `mtu_discovery_interval_secs`, plus weighted routing graphs so routers pick minimal-cost paths dynamically.
   - **`Zenoh-Pico` Enhancements (`1.5.0`+)**: Added `Z_FEATURE_MULTICAST_DECLARATIONS` (mapping key expressions to compact integers on the wire and suppressing publisher traffic until at least one matching subscriber is active), STM32 ThreadX serial support, and official ESP32/Arduino/Zephyr guides.
2. **NATS Server & JetStream (`2.12` → `2.14` → `2.15`, 2025–2026)**:
   - **Server `2.12`**: Added **atomic batch publishing** (`Nats-Batch-Commit`) and **per-message TTL** (`Nats-TTL`) with optional delete markers (`SubjectDeleteMarkerTTL`) and CRDT counters; see [`nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md`](nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md).
   - **Server `2.14` (April 30, 2026)**: Added **fast batch publishing** (flow-controlled high-concurrency ingest), **EOB (End of Batch) atomic commit** without persisting a final marker message, and **scheduled message/downsampling** (e.g., reading the latest sensor value every 5 minutes and republishing to a cloud stream).

## Mechanics: Local `SHM` IPC, ESP32 `Zenoh-Pico` & Durable Control Planes

### Co-Located Threadripper IPC (`Zenoh SHM` vs. `NATS` Loopback)

- **`Zenoh SHM` Mechanics**: Publishers allocate payload buffers inside a POSIX/OS shared-memory arena and transmit only lightweight buffer descriptors over the local transport. Co-located subscribers on the same Threadripper host map the segment read-only with **zero payload copies**—critical for multi-megabyte video frames, camera streams, or high-frequency telemetry. Since `1.5.0`, ownership handles prevent premature segment reclamation while dynamic metadata expansion avoids cell-exhaustion stalls.
- **`NATS` Local Path**: Even over localhost TCP or Unix domain sockets, `NATS` copies bytes through kernel socket buffers and the `nats-server` broker process. For small control-plane messages (RPCs, heartbeats, job leases, KV updates), `NATS` throughput is already ample and adds durable JetStream persistence, consumer acknowledgements, and replay that `Zenoh` `SHM` does not provide natively.

### ESP32 / Microcontroller Bridge (`Zenoh-Pico` vs. `NATS`/MQTT)

- **`Zenoh-Pico` on ESP32**: Runs natively in C on ESP32 (as demonstrated in `eclipse-zenoh/zenoh-demos` `ROS2/zenoh-pico-teleop-gyro`). With `Z_FEATURE_MULTICAST_DECLARATIONS`, an ESP32 sensor or ATX power-controller node declares integer key IDs and **stays silent on the Wi-Fi medium when no subscriber is listening**—cutting both airtime and power draw. A `zenohd` router on a homelab host bridges `Zenoh-Pico` peers into the wider LAN or into `NATS`.
- **`NATS` on ESP32**: `NATS` supports lightweight MQTT ingress (via `nats-server`'s built-in MQTT bridge) or raw TCP text-protocol clients, giving ESP32 nodes direct entry into JetStream streams with `Nats-TTL` and `2.14` scheduled downsampling—at the cost of TCP keepalive overhead and no zero-broker multicast discovery.

## Trade-Offs, Failure Modes & Benchmarks

| Dimension                          | `Eclipse Zenoh` (`1.5`–`1.7+`) + `Zenoh-Pico`                          | `NATS` (`2.12`–`2.15`) + `JetStream`                                                              | Winner for `Fleet` / Homelab                                                  |
| ---------------------------------- | ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| **Intra-Host Bulk IPC**            | Native zero-copy `SHM` (Rust/C/C++), arena auto-expansion              | Socket copy through broker (no native SHM)                                                        | **`Zenoh SHM`** (video, frames, high-rate sensors)                            |
| **Small-Message Throughput**       | Vendor-reported **>10M msg/s** (8-byte messages on MacBook in `1.5.0`) | Millions of msg/s in Core NATS; lower with durable JetStream fsync                                | Tie for Core; **`Zenoh`** on raw unbrokered P2P                               |
| **Unreliable Real-Time Transport** | Native QUIC datagrams (`rel=0`) + configurable MTU discovery           | TCP/WebSocket/Leaf nodes (reliable stream-oriented)                                               | **`Zenoh`** for loss-tolerant telemetry/media                                 |
| **Durability, Replay & Batching**  | Pluggable storage backends; no built-in Raft atomic batch              | Built-in **JetStream** Raft, atomic batch (`2.12`/`2.14` EOB), `Nats-TTL`, scheduled downsampling | **`NATS JetStream`** (control plane, jobs, leases)                            |
| **ESP32 / MCU Footprint**          | Native C `Zenoh-Pico` with integer keys & write filtering              | Built-in MQTT bridge or lightweight TCP client                                                    | **`Zenoh-Pico`** for LAN multicast; **`NATS` MQTT** for simple durable ingest |
| **Security / Memory Safety**       | Core `zenoh` in Rust; **`zenoh-pico` in C** (parser OOB risk)          | Go server + Rust `async-nats` client; watch WebSocket/leaf CVEs                                   | Tie (both require LAN/VLAN isolation & patching)                              |

### Key Operational Failure Modes

1. **`Zenoh-Pico` C Memory-Safety Risk**: Unlike core `zenoh` (Rust), `zenoh-pico` is written in C for MCU portability. Protocol-parser vulnerabilities (such as ZID-length out-of-bounds write advisories) mean `Zenoh-Pico` endpoints must **never** be exposed to untrusted WAN networks—keep them on an isolated homelab IoT/management VLAN behind a Rust `zenohd` router.
2. **`NATS JetStream` Operational Pitfalls**: As documented in NATS official guidance, JetStream has **no built-in dead-letter queue** (operators must subscribe to max-deliveries advisories), `AckWait` must exceed the slowest handler (or send in-progress heartbeats) to prevent redelivery storms, and `Nats-TTL` deletes stored messages unconditionally regardless of whether slow consumers have read them.
3. **`SHM` Cross-Host Fallback**: `Zenoh` `SHM` only accelerates co-located processes sharing the same OS kernel/memory namespace (and requires shared `/dev/shm` mounts inside containers); across physical hosts it transparently falls back to TCP/QUIC serialization.

## Cross-Platform, Wasm & Android Implications

- **Browser / WebAssembly**: `Zenoh-TS` (`1.5.0`+) switched to binary serialization over its remote-API plugin to reduce bandwidth, while `NATS` offers mature WebSocket clients (`nats.ws`). Neither runs native `SHM` or raw UDP multicast inside a browser Wasm sandbox.
- **Android**: Rust `zenoh` and `async-nats` both cross-compile to Android (`aarch64-linux-android`); `Zenoh`'s unreliable QUIC datagram transport (`rel=0`) is attractive for mobile telemetry/video over lossy Wi-Fi/5G, whereas `NATS` leaf nodes or WebSockets simplify reconnect-and-replay control sync.
- **Linux Homelab / Nix**: Both `zenohd` (Rust) and `nats-server` (Go) package cleanly as single static binaries in Nix for Threadripper and ARM64 nodes.

## Verification Status: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts (Primary Sources)**:
  - `Zenoh 1.5.0` (July 28, 2025) shipped `SHM` API simplification, metadata arena auto-expansion, segment-owning lifetime safety, in-place buffer resize, alignment builders (`for_type()`, `for_val()`), weighted link routing, unreliable QUIC datagrams (`rel=0` with `initial_mtu` and `mtu_discovery_interval_secs`), `Zenoh-TS` binary serialization, and `Zenoh-Pico` `Z_FEATURE_MULTICAST_DECLARATIONS` (integer key expressions + subscriber-gated write filtering) ([Zenoh 1.5.0 Release Blog](https://zenoh.io/blog/2025-07-28-zenoh-hong/)).
  - `Zenoh-Pico` officially targets ESP32, STM32, Arduino, and Zephyr, with an upstream ESP32 gyroscope telemetry demo ([`eclipse-zenoh/zenoh-demos`](https://github.com/eclipse-zenoh/zenoh-demos), [UP2DATE4SDV D2.3, June 2026](https://up2date4sdv.eu/uploads/UP2DATE4SDV_D2.3_v1.1_public.pdf)).
  - `NATS Server 2.12` introduced atomic batch publishing (`Nats-Batch-Commit`) and per-message TTL (`Nats-TTL`), and `NATS Server 2.14` (April 30, 2026) added fast batch publishing, EOB atomic commit, and scheduled message downsampling ([NATS Advanced Publishing](https://docs.nats.io/learn/jetstream/advanced-publishing), [JetStream API Headers](https://docs.nats.io/reference/jetstream/api/headers), [NATS 2.14 Release Blog](https://nats.io/blog/nats-server-2.14-release/)).
  - NATS official docs explicitly document JetStream's lack of a built-in dead-letter queue, `AckWait` redelivery-storm risks, and unconditional `Nats-TTL` expiration ([NATS JetStream Pitfalls](https://docs.nats.io/learn/jetstream/where-next)).
- **Vendor Claims (Not Locally Re-Measured)**:
  - Zenoh team reported breaking **10M msg/sec** for 8-byte messages on MacBook laptops in `1.5.0` (nearly double `1.0.0`) ([Zenoh 1.5.0 Release Blog](https://zenoh.io/blog/2025-07-28-zenoh-hong/)).
- **Speculation / Open Local Verification**:
  - Side-by-side p99 latency and CPU usage of `Zenoh 1.5+` `SHM` vs. `NATS 2.14` localhost on the homelab Threadripper cluster has **not** been benchmarked locally yet.
  - End-to-end reliability of an ESP32 `Zenoh-Pico` → `zenohd` → `Fleet` bridge for the homelab 3-ESP32 ATX power-control mesh requires a dedicated hardware bench test.

## Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Fleet` & `Super`**: Keep **`NATS JetStream`** (`2.12`–`2.14+`) as the primary durable control plane for `Fleet` scheduling, leases, atomic batch events, and `Super` service coordination. Add **`Zenoh` `SHM`** strictly for high-bandwidth co-located Threadripper pipelines (e.g., local video/frame transport or high-rate sensor telemetry) where socket copies are measurable bottlenecks, and isolate any **ESP32 `Zenoh-Pico`** nodes on a dedicated management VLAN bridged into `Fleet` monitoring.
- **`id` & `Launchpad`**: `id`'s P2P blob/state sync remains anchored on `Iroh` rather than `Zenoh` or `NATS`, but `Launchpad` dashboards can subscribe to downsampled `NATS 2.14` telemetry streams over WebSockets without hammering browser clients with raw sensor firehoses.
- **`Roc`**: Pure `Roc` telemetry processors or alerting rules can consume normalized pub/sub events regardless of whether the host runtime binds `async-nats` or `zenoh`.

## Primary Citations

1. [Eclipse Zenoh Blog — `Zenoh 1.5.0`: Hong, the Red Dragon's Power (`SHM`, QUIC `rel=0`, `Zenoh-Pico`, Jul 28, 2025)](https://zenoh.io/blog/2025-07-28-zenoh-hong/)
2. [GitHub — `eclipse-zenoh/zenoh-demos` (ESP32 `zenoh-pico` Telemetry Demo)](https://github.com/eclipse-zenoh/zenoh-demos)
3. [UP2DATE4SDV D2.3 — `Zenoh-Pico` Supported Microcontrollers (`ESP32`, `STM32`, `Arduino`, `Zephyr`, Jun 30, 2026)](https://up2date4sdv.eu/uploads/UP2DATE4SDV_D2.3_v1.1_public.pdf)
4. [NATS Documentation — JetStream Advanced Publishing (`2.12` Atomic Batch)](https://docs.nats.io/learn/jetstream/advanced-publishing)
5. [NATS Documentation — JetStream API Headers (`Nats-TTL`, `Nats-Batch-Commit`, Schedules)](https://docs.nats.io/reference/jetstream/api/headers)
6. [NATS Blog — `NATS Server 2.14` Release (Fast Batch, EOB Commit, Scheduled Downsampling, Apr 30, 2026)](https://nats.io/blog/nats-server-2.14-release/)
7. [NATS Documentation — JetStream Pitfalls (`AckWait`, DLQ Advisory, Per-Message TTL)](https://docs.nats.io/learn/jetstream/where-next)
