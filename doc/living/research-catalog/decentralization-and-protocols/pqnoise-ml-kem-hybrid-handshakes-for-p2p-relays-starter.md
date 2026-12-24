# PQNoise & Hybrid `X25519 + ML-KEM-768` Handshakes for P2P Relays & Embedded `Fleet` Nodes

- **Status**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Noise Protocol Framework, `snow` (`v0.10.3`) & `PQNoise` / `ML-KEM`](./noise-protocol-snow-rust-and-pqnoise-ml-kem-2026.md)

## Scope & Research Questions

1. Benchmark `snow v0.10.3` with a hybrid `X25519 + ML-KEM-768` (`Noise_XXhfs` / `Noise_IKhfs`) crypto resolver across Linux x86_64, `wasm32`, Android ARM64, and ESP32 (`no_std`).
2. Compare handshake latency and framing overhead (handling >1.2 KB `ML-KEM-768` messages over UDP/WebSocket) against TLS 1.3 `X25519MLKEM768` and `psk0` pre-shared-key defense on constrained MCUs.
3. Evaluate using Noise HFS as an end-to-end peer-encryption layer inside untrusted Cloudflare Durable Object / WebSocket relays for `id`.

## Initial Takeaways & Gaps

- **Takeaway**: Transcript-hashed Noise HFS (`X25519 + ML-KEM-768`) eliminates downgrade attacks and X.509 PKI overhead for E2EE relay channels, while `psk0` provides zero-byte-overhead PQ hardening for tiny ESP32 nodes.
- **Gap**: Needs `r2` `snow` + `ml-kem` crate prototype and `wasm32`/ESP32 footprint measurement.
