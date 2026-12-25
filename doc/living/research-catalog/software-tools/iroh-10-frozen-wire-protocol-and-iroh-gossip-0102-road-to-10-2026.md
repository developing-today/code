---
slug: iroh-10-frozen-wire-protocol-and-iroh-gossip-0102-road-to-10-2026
title: "Iroh 1.0 (Frozen Wire Protocol & Rust API) + iroh-gossip 0.102.0 (Nov 3, 2026) & iroh-blobs Modular Protocol Split"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - iroh-10-and-iroh-gossip-10-migration-for-id-and-fleet.md
---

# `Iroh 1.0` (Frozen Wire Protocol & Rust API) + `iroh-gossip 0.102.0` (Nov 3, 2026) & `iroh-blobs` Modular Protocol Split

## Summary

By November 2026, **`Iroh 1.0`** shipped—freezing both its **QUIC P2P wire protocol** (dialing 32-byte cryptographic public keys over direct hole-punched paths or stateless HTTPS relays) and **Rust API under SemVer**—while decoupling `iroh-blobs`, `iroh-docs`, and `iroh-gossip` into standalone repositories. On **November 3, 2026**, `n0-computer` followed up with **`iroh-gossip 0.102.0`** (the final release on the legacy wire protocol before the extensible `iroh-gossip 1.0` wire break), fixing long-running peer-map memory leaks, idle connection cleanup, and oversized-broadcast silent drops.

## Architecture & Evolution

- **`Iroh 1.0` Core Stability**:
  - Guarantees v1-to-v1 wire interoperability across endpoints and SemVer Rust API stability.
  - `iroh-blobs`, `iroh-docs`, and `iroh-gossip` now live in independent crates/repos layered on `iroh`'s ALPN-multiplexed QUIC connections (`iroh-blobs` `0.90+` rewrote the filesystem/memory stores while staying `Get`-protocol compatible with `0.35` and adding a per-blob bitfield file for partial availability).
- **`iroh-gossip 0.102.0` Reliability Rollup (Nov 3, 2026)**:
  - Fixed unbounded memory growth from departed peers (`#161`), closed idle connections 10 s after streams end using a backward-compatible stream header flag (`#189`) to avoid triggering a dead-handle bug (`#155`) in `<= 0.101` nodes, fixed silent drops on oversized `broadcast` calls (`#187`), capped full-swarm dial storms to 3 peers with backoff up to 1 min (`#196`), and eliminated tokio shutdown panics (`#183`).
  - Next milestone: **`iroh-gossip 1.0`** canary with a deliberately extensible wire format (breaking upgrade for swarms).

## Design Trade-Offs & Failure Modes

- **Offline Peers Need an Always-On Mesh Node**: Two devices never online simultaneously cannot sync P2P without an always-on homelab/cloud `Iroh` endpoint acting as a peer.
- **UDP-Blocking Enterprise Firewalls**: Strict firewalls force traffic onto TCP `:443` relays, removing the direct-path latency advantage.
- **Key Management = Identity**: Losing a Node ID secret key loses device identity; leaking it is far more severe than a rotatable session token.

## Cross-Platform, Wasm & Android Implications

- Pure Rust core with UniFFI-style Swift/Kotlin mobile wrappers (budget for cross-compilation CI); `iroh-blobs` BLAKE3 Bao streaming works cleanly across desktop, server, and mobile.

## Concrete Relevance to `developing-today/code`

- **`id` & `Fleet` Upgrade Plan**: Plan **[`Iroh 1.0` + `iroh-gossip 1.0` migration for `id` & `Fleet`](iroh-10-and-iroh-gossip-10-migration-for-id-and-fleet.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Iroh 1.0` frozen wire/API release, modular protocol repo split (`blobs`/`docs`/`gossip`), `iroh-gossip 0.102.0` (Nov 3, 2026: `#161`, `#178`, `#183`, `#187`, `#189`, `#196`, `#217`, upcoming `iroh-gossip 1.0` wire break), and `iroh-blobs 0.90` per-blob bitfield store rewrite are verified from `iroh.computer/blog/`, `iroh.computer/roadmap`, and `branch8.com` (Nov 11, 2026).

## Primary Citations

- [Iroh Blog — A New `iroh-gossip` (`0.102.0`) Release and the Road to `1.0` (Nov 3, 2026)](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)
- [Branch8 — `Iroh 1.0` Distributed Systems Protocol Build Guide (Nov 11, 2026)](https://branch8.com/posts/iroh-1-0-distributed-systems-protocol-apac-infrastructure)
- [Iroh — `iroh 1.0` Roadmap (Modular Protocol Split)](https://www.iroh.computer/roadmap)
- [Iroh Blog — `iroh-blobs v0.90` Upgrade Guide](https://www.iroh.computer/blog/iroh-blobs-0-90-changes)
