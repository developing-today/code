---
slug: iroh-1-0-relay-migration-and-gossip-0102-for-id
title: "Auditing Iroh 1.0 Upgrade & 0.35x Public Relay Sunset (Dec 31, 2026) for id"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-01"
related_items:
  - iroh-1-0-and-iroh-gossip-0102-direct-quics-hyparview-plumtree-2026.md
  - ../protocols-standards/p2p-nat-traversal-hole-punching-derp-iroh-relays.md
---

# Auditing `Iroh 1.0` Upgrade & `0.35x` Public Relay Sunset (Dec 31, 2026) for `id`

## Executive Summary

A live audit of `pkgs/id/Cargo.toml` at `developing-today/code` commit `41a965303950` confirms **two distinct operational findings** five days before the **December 31, 2026** shutdown of n0's `0.35x` public relays:

1. **Relay Sunset Status — SAFE**: `pkgs/id/Cargo.toml` is **already upgraded to `iroh = "1"`** (alongside `iroh-base = "1"`, `iroh-tickets = "1"`, `iroh-mdns-address-lookup = "0.6"`, and `iroh-blobs = "0.103"`). `id` will **not** break when n0 shuts down `0.35x` public relays on December 31, 2026.
2. **Gossip Partition-Recovery Gap — BLOCKED BY `iroh-docs = "0.101"`**: `pkgs/id/Cargo.toml` remains pinned at **`iroh-gossip = { version = "0.101", features = ["net"] }`** strictly because **`iroh-docs = "0.101"`** declares `iroh-gossip ^0.101.0`. As a result, `id` currently misses `iroh-gossip 0.102.0`'s critical `#192` zero-neighbor partition recovery fix, the `60s -> 1s` initial peer shuffle acceleration, and `#207` broadcast tree churn fixes.

Alongside tracking the `iroh-docs` bump to unblock `iroh-gossip 0.102+`, deploying a tiny self-hosted **`iroh-relay`** fallback on `Fleet` (using Iroh 1.0's new `AccessControl` trait and `streams::Bucket` rate limiter) gives `id` sovereign NAT traversal with zero single-vendor relay dependency.

## Live `pkgs/id/Cargo.toml` Dependency Audit (`41a965303950`)

| Crate                      | Pinned Version in `pkgs/id/Cargo.toml` | Status vs `Iroh 1.0` / Dec 31, 2026 Sunset           | Blocking Constraint / Action                                                   |
| :------------------------- | :------------------------------------- | :--------------------------------------------------- | :----------------------------------------------------------------------------- |
| `iroh`                     | `"1"`                                  | Safe — on `1.x` public relay protocol                | None for Dec 31, 2026 sunset                                                   |
| `iroh-base`                | `"1"`                                  | Safe — `1.x` aligned                                 | None                                                                           |
| `iroh-tickets`             | `"1"`                                  | Safe — `1.x` aligned                                 | None                                                                           |
| `iroh-mdns-address-lookup` | `"0.6"`                                | Safe — `1.x` local discovery                         | None                                                                           |
| `iroh-blobs`               | `"0.103"`                              | Safe — `1.x` aligned                                 | None                                                                           |
| `iroh-docs`                | `"0.101"`                              | Pins `iroh-gossip ^0.101.0`                          | Blocks `iroh-gossip 0.102+` upgrade until `iroh-docs` releases `0.102+`        |
| `iroh-gossip`              | `"0.101"` (`features = ["net"]`)       | **Behind `0.102.0`** — missing `#192` & `#207` fixes | Upgrade immediately when `iroh-docs` bumps or decouple gossip from `iroh-docs` |

## Architecture, Protocol Mechanics & 1.0 Changes

### Iroh 1.0 Transport & Relay Security Model

- **Direct QUIC + Encrypted Relay Fallback**: `Iroh 1.0` (released Jun 15, 2026) routes ~95% of traffic over direct hole-punched QUIC connections, falling back to HTTPS/WebSocket relay frames over `iroh-relay` when strict corporate/carrier NATs block UDP.
- **End-to-End Authentication**: Every peer is identified by an Ed25519 `EndpointId` verified directly inside the TLS 1.3 handshake. Relays only forward opaque encrypted packets and cannot MITM or inspect payloads.
- **ALPN Protocol Dispatch & Clean Shutdown**: `iroh::protocol::Router` multiplexes `iroh-blobs`, `iroh-gossip`, `iroh-docs`, and custom `id` ALPNs over a single QUIC endpoint. Since `1.0.0-rc.1` (May 27, 2026), `Endpoint::close` completes in ~1 RTT (fixing prior slow shutdown stalls), remote state races (`#4271`/`#4272`) and path abandonment scope (`#4284`) are fixed, static musl builds (`#4258`) work out of the box, and `Endpoint::builder().path_selector(...)` is available under `unstable-custom-transports`.
- **Relay Lifecycle Schedule**: n0 retired `0.9x`/`1.0.0-rcX` relays on September 30, 2026 and retires `0.35x` public relays on **December 31, 2026**.

### `iroh-gossip 0.102.0` vs `0.101` (HyParView + PlumTree)

- **`iroh-gossip`** pairs **HyParView** (active/passive peer membership overlay) with **PlumTree** (eager push + lazy `IHAVE`/`IWANT` gossip tree).
- **Why `0.101` Hurts `id` in Flaky Networks**: In `0.101`, a peer whose active view drops to zero neighbors (e.g., laptop sleep/wake or cellular handoff on Android) can remain partitioned without re-bootstrapping, and initial peer shuffling waits 60 seconds. `0.102.0` fixes zero-neighbor recovery (`#192`), drops initial shuffle delay from `60s` to `1s`, and eliminates broadcast-tree churn (`#207`).

### Self-Hosting `iroh-relay` on `Fleet`

- **Embeddable & Open-Source**: `iroh-relay` (MIT/Apache-2.0 in `n0-computer/iroh`) runs either as a standalone static musl binary or embedded inside a Rust server.
- **Iroh 1.0 Access Control & Rate Limiting**: `1.0.0-rc.1` replaced legacy `AccessConfig`/`AccessCheck` with the **`AccessControl` trait** (`Arc<dyn DynAccessControl>`, returning `AllowAll` or `Deny { reason }`, plus `ConnectionId` and `OnDisconnectGuard` lifecycle hooks) and exported **`streams::Bucket`** for per-connection rate limiting.
- **Observability**: Native `qlog` emission integrates with `n0-computer/qlog-viewer` for diagnosing NAT hole-punching failures and multipath handoffs.

## Failure Modes, Trade-Offs & Cross-Platform Implications

1. **No Built-In Fleet Key Revocation**: Because `iroh-relay` authenticates `EndpointId`s cryptographically without a central PKI, revoking a compromised `id` device requires enforcing an allowlist/denylist inside a custom `AccessControl` implementation on `Fleet`'s relay and at the `id` application layer.
2. **Transitive Version Lock-In (`iroh-docs` → `iroh-gossip`)**: Leaving `iroh-docs` coupled to the main `id` workspace means security/stability fixes in `iroh-gossip` (`#192`, `#207`) stall whenever `iroh-docs` lags behind. On mobile/Android and browser/Wasm peers where network interfaces flap frequently, `0.101`'s zero-neighbor stall is a user-visible sync hang.
3. **Browser / Wasm Constraints**: Browsers cannot open raw UDP sockets for QUIC hole punching; `wasm32` clients rely exclusively on WebSocket/WebTransport relay fallback, making low-latency regional `iroh-relay` placement (e.g., US Midwest/Central `Fleet` node alongside n0 public relays) directly measurable in UI sync latency.
4. **Static Musl & NixOS Packaging**: With `#4258` resolved in `1.0.0-rc.1+`, packaging a minimal NixOS `systemd` service for `iroh-relay` on `Fleet` requires no glibc/OpenSSL runtime gymnastics and can sit behind TLS termination with minimal RAM/CPU overhead.

## Verified Facts vs Vendor Claims vs Speculation

- **Verified Facts**:
  - Live repo inspection (`git show 41a965303950:pkgs/id/Cargo.toml`) confirms `id` pins `iroh = "1"`, `iroh-base = "1"`, `iroh-tickets = "1"`, `iroh-mdns-address-lookup = "0.6"`, `iroh-blobs = "0.103"`, `iroh-docs = "0.101"`, and `iroh-gossip = { version = "0.101", features = ["net"] }`.
  - `iroh 1.0.0-rc.1` (May 27, 2026) replaced `AccessConfig`/`AccessCheck` with the `AccessControl` trait (`Arc<dyn DynAccessControl>`, `AllowAll`, `Deny { reason }`, `ConnectionId`, `OnDisconnectGuard`), exported `streams::Bucket`, reduced `Endpoint::close` latency to ~1 RTT, fixed `#4271`/`#4272`/`#4284`/`#4258`, and added `Endpoint::builder().path_selector(...)` under `unstable-custom-transports`.
  - `Iroh 1.0` (Jun 15, 2026) set the public relay sunset dates: `0.9x`/`1.0.0-rcX` ended Sep 30, 2026; `0.35x` ends Dec 31, 2026.
  - `iroh-relay` is dual-licensed MIT/Apache-2.0, supports HTTPS/WebSocket fallback when UDP is blocked, enforces E2EE via Ed25519 `EndpointId`, and does not ship built-in fleet key revocation.
- **Vendor Claims**:
  - n0 reports ~95% of `Iroh 1.0` connections achieve direct P2P QUIC without sustained relay forwarding.
- **Speculation & Open Actions**:
  - Exact release timing of `iroh-docs 0.102+` is external to this repo; if `iroh-docs` remains on `0.101` into Q1 2027, `id` should evaluate whether `iroh-docs` is still required or whether direct `iroh-blobs` + `iroh-gossip 0.102` + CRDT sync (e.g., Automerge/Subduction) is cleaner.

## Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`id`**: Immediate confirmation that the Dec 31, 2026 `0.35x` relay cutoff poses zero outage risk, plus a concrete dependency action item (`iroh-docs` / `iroh-gossip 0.102+`) to eliminate post-sleep/cellular gossip partitions.
- **`Fleet`**: Clear blueprint for a NixOS `iroh-relay` module using `AccessControl` + `streams::Bucket` as a sovereign fallback alongside n0's public relays.
- **`Launchpad`, `Super` & `Roc`**: Shared `EndpointId`-authenticated QUIC + WebSocket relay infrastructure lets `Launchpad` dev shells, `Super` edge nodes, and `Roc` multiplayer/arcade hosts traverse hostile NATs with a single transport stack.

## Primary Citations

- [Iroh Blog — `Iroh 1.0` Release & Public Relay Support Schedule (Jun 15, 2026)](https://www.iroh.computer/blog/v1)
- [Iroh Blog — `iroh 1.0.0-rc.1`: `AccessControl` Trait, `streams::Bucket`, `Endpoint::close` & Static Musl Fixes (May 27, 2026)](https://www.iroh.computer/blog/iroh-1-0-0-rc-1)
- [Hacker News Discussion — Self-Hosting `iroh-relay`, `qlog`, and Key Revocation Trade-Offs](https://news.ycombinator.com/item?id=48542480)
- [TentaFlow GitHub — Practical Self-Hosted `iroh-relay` & Direct QUIC Reference](https://github.com/Slyb00ts/TentaFlow)
- [Companion Catalog Article — `Iroh 1.0` & `iroh-gossip 0.102` Deep Dive](./iroh-1-0-and-iroh-gossip-0102-direct-quics-hyparview-plumtree-2026.md)
- [Companion Protocol Article — P2P NAT Traversal, Hole Punching, DERP & Iroh Relays](../protocols-standards/p2p-nat-traversal-hole-punching-derp-iroh-relays.md)
