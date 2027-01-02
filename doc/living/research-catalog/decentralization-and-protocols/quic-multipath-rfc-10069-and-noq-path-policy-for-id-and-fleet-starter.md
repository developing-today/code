# Starter: RFC 10069 Multipath QUIC & `noq` Path Policy for `id` and `Fleet`

- **Slug**: `quic-multipath-rfc-10069-and-noq-path-policy-for-id-and-fleet-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b060`
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Multipath QUIC (`RFC 10069` / `draft-ietf-quic-multipath-21`) & Rust QUIC Implementations (2026)](./draft-ietf-quic-multipath-rfc-10069-and-rust-quic-implementations-2026.md)
  - [`noq` QUIC & `iroh-blobs` 1.0 Modular P2P Transport Refresh (2026)](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)

## Goal

Define the multipath scheduling, `PATH_STATUS_BACKUP`, and `PATH_ABANDON` hygiene policy for `id` and `Fleet` endpoints running `iroh 1.4.2+` / `noq`.

## Proposed Policy & Checks

1. **Backup vs. Active Path Discipline**: Mark relay and metered cellular paths `PATH_STATUS_BACKUP` while keeping direct LAN/Wi-Fi paths `PATH_STATUS_AVAILABLE` to prevent high-RTT relay packets from stalling stream reassembly.
2. **Strict `PATH_ABANDON` Cleanup**: Explicitly abandon failed or churned mobile interface paths so peers reclaim `MAX_PATH_ID` budgets without hitting `PATHS_BLOCKED`.
3. **Multipath `qlog` Capture**: Enable `draft-huitema-quic-qlog-multipath` traces in staging mobile handoff tests (Wi-Fi ↔ 5G ↔ relay fallback).

## Living Roc Host ABI Cross-Reference

Multipath QUIC and `noq`-connected `id` worlds and participant sessions under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `11ac9fc0c498`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
