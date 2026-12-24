---
slug: eclipse-zenoh-shm-and-quic-vs-nats-for-fleet-and-homelab
title: "Evaluating Eclipse Zenoh SHM & Zenoh-Pico vs. NATS for Fleet & Homelab Telemetry"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - eclipse-zenoh-15-to-17-2025-2026-rust-pub-sub-queryables-zero-copy-shm-mixed-reliability-quic-and-zenoh-pico-2026.md
---

# Evaluating `Eclipse Zenoh` `SHM` & `Zenoh-Pico` vs. `NATS` for `Fleet` & Homelab Telemetry

## Starter Summary

Applies [`Eclipse Zenoh 1.5`–`1.7+`'s zero-copy `SHM`, mixed-reliability QUIC, and `Zenoh-Pico` multicast key compression](eclipse-zenoh-15-to-17-2025-2026-rust-pub-sub-queryables-zero-copy-shm-mixed-reliability-quic-and-zenoh-pico-2026.md) to `Fleet` and homelab edge/ESP32 telemetry.

## Key Questions for `r2` Promotion

1. **Local IPC vs. Control Plane**: Benchmark `Zenoh` `SHM` for co-located Threadripper services vs. `NATS JetStream` for durable cluster messaging.
2. **ESP32 / `Zenoh-Pico` Bridge**: Test `Zenoh-Pico` on ESP32 nodes bridged into `Fleet` monitoring.

## Primary Citations

- [Zenoh Blog — `Zenoh 1.5.0`](https://zenoh.io/blog/2025-07-28-zenoh-hong/)
