# Starter Draft: `Reticulum` (`LXMF-rs`) Delay-Tolerant Mesh Transport for `id` and Homelab OOB

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [reticulum-rns-10-and-lxmf-rust-ecosystem-2025-2026-cryptographic-mesh-500-byte-mtu-and-four-rust-engines-2026.md](./reticulum-rns-10-and-lxmf-rust-ecosystem-2025-2026-cryptographic-mesh-500-byte-mtu-and-four-rust-engines-2026.md)
  - [eclipse-zenoh-shm-and-quic-vs-nats-for-fleet-and-homelab.md](./eclipse-zenoh-shm-and-quic-vs-nats-for-fleet-and-homelab.md)

## Goal

Assess integrating a native Rust Reticulum/LXMF engine (`FreeTAKTeam/LXMF-rs` EPL-2.0 vs. `Leviculum` AGPL-3.0 vs. `Beechat Reticulum-rs` MIT) for zero-IP out-of-band homelab telemetry (`ESP32` / Threadripper rack) and ultra-low-bandwidth store-and-forward alerts in `id`.

## Open Questions for `r2`

1. What are the exact license boundaries of `EPL-2.0` (`LXMF-rs`) vs. `AGPL-3.0` (`Leviculum`) if shipped as a standalone daemon (`reticulumd`/`lxmd`) vs. linked Rust crate?
2. Does `rns-embedded-core` fit comfortably on `ESP32` alongside Raft ATX power-control logic?
3. How well does `LXMF` propagation-node sync interop between `LXMF-rs v0.16.1` and Android clients (`Columba` / `Sideband`) over LAN TCP and BLE/LoRa?
