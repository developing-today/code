---
slug: nats-212-atomic-batch-and-per-message-ttl-for-fleet-and-super
title: "Applying NATS 2.12 Atomic Batch Publishing, Per-Message TTL & Counter CRDTs to Fleet & Super"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - nats-server-211-and-212-jetstream-2025-2026-atomic-batch-publishing-counter-crdts-scheduled-messages-and-per-message-ttl-2026.md
---

# Applying `NATS 2.12` Atomic Batch Publishing, Per-Message TTL & Counter CRDTs to `Fleet` & `Super`

## Starter Summary

Applies [`NATS 2.11`–`2.12` Atomic Batch Publishing (`ADR-50`), Per-Message TTL, and Counter CRDTs (`ADR-49`)](nats-server-211-and-212-jetstream-2025-2026-atomic-batch-publishing-counter-crdts-scheduled-messages-and-per-message-ttl-2026.md) to eliminate separate Redis TTL caches and partial multi-event commits in `Fleet` & `Super`.

## Key Questions for `r2` Promotion

1. **Rust `async-nats` Support**: Verify `NATS-Batch-*` and `Nats-TTL` helper ergonomics in the latest `async-nats` crate.
2. **Rollback Floor**: Pin cluster baseline to `>= v2.11.9` before enabling `2.12` stream flags.

## Primary Citations

- [NATS Official Docs — Upgrade to `NATS 2.12`](https://docs.nats.io/release-notes/upgrade-to-2.12)

## Living Roc Host ABI Cross-Reference

Event-driven `Fleet`, `Super`, and `id` world hosts under `pkgs/id/` (consuming NATS JetStream batches and per-message TTL streams) run over host platforms implementing the living Roc host ABI contracts audited at `6d603c2d3a69`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
