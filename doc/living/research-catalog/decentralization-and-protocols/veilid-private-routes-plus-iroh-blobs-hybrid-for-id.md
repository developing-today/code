# Starter Draft: Veilid Private Routes + `iroh-blobs` Hybrid for `id`

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)
  - [iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)

## Goal

Evaluate whether `id` should support an optional privacy-preserving transport mode modeled on OpenArchive's `save-dweb-backend`—using `veilid-core` (`0.6.x`) for onion-routed `RouteId` rendezvous and DHT group metadata while multiplexing `iroh-blobs` chunks over `AppCall` tunnels.

## Open Questions for `r2`

1. Does `veilid-core 0.6.x` still impose `hickory-resolver` or `tokio` version pins that conflict with `developing-today/code`'s Cargo workspace and `iroh 1.0`?
2. What is the real-world throughput and latency overhead of tunneling `32 KiB` `AppCall` frames vs. direct Iroh QUIC + self-hosted relays?
3. How should `id` handle `RouteId` rotation on the Veilid DHT across Android background/doze transitions?
