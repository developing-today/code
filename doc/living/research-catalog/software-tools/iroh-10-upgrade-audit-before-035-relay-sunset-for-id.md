---
slug: iroh-10-upgrade-audit-before-035-relay-sunset-for-id
title: "Auditing id & developing-today/code for Iroh 1.0 Upgrade Before the Dec 31, 2026 0.35x Relay Sunset"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-15"
related_items:
  - iroh-10-dial-keys-not-ips-websocket-relays-and-iroh-gossip-0102-2026.md
  - iroh-10-to-14-quic-multipath-blobs-security-2026.md
  - iroh-gossip-10-pubsub-mobile-overlay.md
  - blake3-182-and-bao-tree-verified-streaming-chunk-groups-2026.md
---

# Auditing `id` & `developing-today/code` for `Iroh 1.0` Upgrade Before the Dec 31, 2026 `0.35x` Relay Sunset

## Summary

With n0's **`v0.35x` public relay sunset six days away (December 31, 2026)** ([`iroh.computer/blog/v1`](https://www.iroh.computer/blog/v1)), a direct manifest and lockfile audit of `developing-today/code` at `78f3342018e7` confirms that **zero workspace crates remain on `iroh 0.35.x` or `0.9x`**: `pkgs/id`, `pkgs/fleet`, and `pkgs/dht` are already on **`iroh 1.7.0`** (with `noq 1.7.0` and default post-quantum hybrid `X25519MLKEM768` key exchange, shipped Dec 10, 2026). However, the audit surfaces **two actionable gaps**: (1) `pkgs/id` is held back at `iroh-gossip 0.101.0` and `iroh-blobs 0.103.1` solely by `iroh-docs 0.101.0` (while `pkgs/dht` is already on `iroh-gossip 0.103`), leaving `id` peers exposed to `0.101` slow-peer latency stalls and `#155` idle-connection leaks; and (2) production deployments should run self-hosted `iroh-relay 1.7.0+` (`tls-aws-lc-rs`, live `ClientRateLimit`) rather than relying on rate-limited public relays.

## Verified `developing-today/code` Dependency Audit (`2026-12-25`, `base_sha` `78f3342018e7`)

Direct inspection of every `Cargo.toml` and `Cargo.lock` across `pkgs/` confirms the following exact pins:

| Workspace / Crate                                                                                                 | `iroh` Core            | `iroh-relay` / `noq`            | `iroh-blobs` | `iroh-gossip`                     | `iroh-docs` | `0.35x` Sunset Risk                                   |
| ----------------------------------------------------------------------------------------------------------------- | ---------------------- | ------------------------------- | ------------ | --------------------------------- | ----------- | ----------------------------------------------------- |
| `pkgs/id` (`Cargo.lock` + `id-cli`, `id-store`, `id-sync`, `id-web`, `id-worlds`, `id-core`, `id-android-remote`) | `1.7.0` (`iroh = "1"`) | `iroh-relay 1.7.0`, `noq 1.7.0` | `0.103.1`    | `0.101.0` (pinned by `iroh-docs`) | `0.101.0`   | **Cleared** (`1.7.0` uses WebSocket+ECN `1.x` relays) |
| `pkgs/fleet/crates/fleet`                                                                                         | `=1.7.0` (exact pin)   | `1.7.0`                         | —            | —                                 | —           | **Cleared**                                           |
| `pkgs/dht` (`dht-node`)                                                                                           | `1`                    | `1.x`                           | —            | `0.103`                           | —           | **Cleared** (ahead of `pkgs/id` on gossip)            |
| `pkgs/id/preservation/fixtures/offline-recovery-v1`                                                               | `1`                    | `1.x`                           | `0.103`      | `0.101`                           | `0.101`     | **Cleared** (matches `pkgs/id`)                       |

Additional resolved crates in `pkgs/id/Cargo.lock`: `iroh-base 1.7.0`, `iroh-dns 1.7.0`, `iroh-tickets 1.0.0`, `iroh-metrics 1.0.3`, `iroh-mdns-address-lookup 0.6.1`, `iroh-mainline-address-lookup 0.6.1`, `iroh-mainline-endpoint-discovery 0.2.0`, `iroh-io 0.6.2`. Note that `pkgs/id/Cargo.toml` also already includes `tests/relay_ops.rs` (dev-only config parser for the relay kit) and `iroh` `test-utils` for local startup-wait relay tests.

## Architecture & Evolution (`0.35` → `1.0` → `1.7.0`)

Understanding what changed across the `0.35` → `1.7.0` arc explains both why the Dec 31, 2026 sunset is hard and what `1.7.0` gives `developing-today/code` for free:

1. **Relay Wire Protocol Break (`0.91.0` → `1.0`, Jun 15, 2026)**: Dropped the legacy `0.35` relay codec and X.509 TLS certificates in favor of WebSocket-only relay connections, server-issued random challenge authentication (preventing cross-relay credential replay), and per-datagram ECN bytes. Public relays for `0.9x`/`1.0.0-rcX` shut down Sep 30, 2026; public relays for `v0.35x` shut down **Dec 31, 2026** ([`iroh.computer/blog/v1`](https://www.iroh.computer/blog/v1), [`iroh.computer/blog/iroh-0-35-prepping-for-1-0`](https://www.iroh.computer/blog/iroh-0-35-prepping-for-1-0)).
2. **Relay Security & Rate-Limiting Hardening (`1.0.2`–`1.4.2`, Jul–Nov 2026)**:
   - **`iroh 1.0.2` (Jul 7, 2026)**: Fixed a pre-authentication DoS (`#4389`) where malformed frame sizes crashed `iroh-relay` servers, added parser fuzzing, and introduced **live-updatable `ClientRateLimit`** so operators can throttle traffic on a running relay without restarting ([`iroh.computer/blog/iroh-1-0-2`](https://www.iroh.computer/blog/iroh-1-0-2)).
   - **`iroh 1.4.2` (Nov 10, 2026)** and **`1.6.0` (Nov 19, 2026)**: Shipped additional relay/endpoint security fixes and hardening ([`iroh.computer/blog`](https://www.iroh.computer/blog)).
3. **Post-Quantum Key Exchange by Default (`1.7.0`, Dec 10, 2026)**: `iroh 1.7.0` + `noq 1.7.0` switched default TLS key exchange from classical `X25519` to hybrid **`X25519MLKEM768`** via pure-Rust `tls-ring-ml-kem` (RustCrypto `ml-kem`), protecting against store-now-decrypt-later without requiring a C toolchain or breaking Wasm builds, while remaining backwards-compatible with older `1.x` endpoints/relays with zero extra round trips ([`iroh.computer/blog/iroh-1-7-0`](https://www.iroh.computer/blog/iroh-1-7-0)).

## Self-Hosted `iroh-relay` Deployment & Trade-Offs

Because n0's public relays enforce rate limits that may tighten without notice, production `id` and `fleet` traffic should configure at least two self-hosted `iroh-relay` nodes (or authenticated Iroh Services relays):

- **Recommended Server Build**: n0 explicitly recommends building self-hosted `iroh-relay` servers with `aws-lc-rs` for higher throughput (requiring a C toolchain in Nix):
  `cargo build --profile optimized-release --package iroh-relay --features server,tls-aws-lc-rs` ([`iroh.computer/blog/iroh-1-7-0`](https://www.iroh.computer/blog/iroh-1-7-0)).
- **Rolling Zero-Downtime Upgrades**: With two or more relays in the relay map, updating one relay at a time causes zero downtime (a single relay restart takes `< 20 s` to `1 min` and only affects new connection setup / relayed fallback).
- **Homelab vs. Edge Placement**: A Threadripper homelab relay works well for LAN/Tailscale/home-broadband peers, but symmetric-NAT cellular peers benefit from a low-latency public VPS or dual-homed edge node with stable IPv4+IPv6 and TLS termination (Cloudflare orange-cloud HTTP proxying is **not** a drop-in substitute for raw QUIC/STUN UDP hole-punching, though HTTPS WebSocket relay traffic can traverse standard TLS ports; a dedicated VPS or Spectrum/direct IP avoids proxy timeouts).
- **Security Hygiene**: Always run `iroh-relay >= 1.7.0` (picking up `#4389` preauth DoS fix, `1.4.2` security patches, and `X25519MLKEM768`), enable relay authentication so third parties cannot burn egress, and exercise config parsing in `pkgs/id/tests/relay_ops.rs`.

## Failure Modes & Remaining Upgrade Debt

1. **`iroh-docs 0.101.0` Transitive Pin Lock**: As documented in `pkgs/id/Cargo.toml`, `iroh-docs 0.101.0` pins `iroh-blobs ^0.103` and `iroh-gossip ^0.101.0`, blocking `pkgs/id` from upgrading to `iroh-gossip 0.102/0.103` (which fixes `#155` dead handles and `12 s → 20 ms` slow-peer latency; see [`iroh-gossip` Road to `1.0`](iroh-gossip-10-pubsub-mobile-overlay.md)) and the `iroh-blobs 0.104+` canary track.
2. **`fleet` Exact Pin Drift (`=1.7.0`)**: `pkgs/fleet/crates/fleet/Cargo.toml` uses an exact `=1.7.0` pin rather than `"1"`; while safe today, future `1.7.x` security patches will require an explicit bump in `fleet` alongside `id`.
3. **Legacy `quinn 0.11` Coexistence**: `pkgs/id/Cargo.lock` still carries `quinn 0.11.12` alongside `noq 1.7.0` (used by non-iroh HTTP/test paths); keep `iroh` transport code strictly on `noq`/`iroh` types to avoid duplicate TLS/socket stacks.

## Cross-Platform, Wasm & Android Implications

- **Pure-Rust PQC on Wasm & Android**: Because `iroh 1.7.0` enables `X25519MLKEM768` via pure-Rust `tls-ring-ml-kem` (not `aws-lc-rs`), `id` browser Wasm and Android (`id-android-remote`) builds inherit post-quantum key exchange without C-toolchain cross-compile breakage, while Linux server relays can opt into `tls-aws-lc-rs` for speed.
- **First-Party Mobile Bindings**: `Iroh 1.0` introduced first-party Swift, Kotlin, Python, and JavaScript bindings (`iroh.computer/blog`), complementing `pkgs/id/crates/id-android-remote`.

## Concrete Relevance to `developing-today/code`

- **`id`**: Confirmed safe ahead of the Dec 31, 2026 `v0.35x` relay sunset (`iroh 1.7.0`). Next high-leverage milestone is tracking an `iroh-docs` release (or decoupling `id-sync` gossip from `iroh-docs`) to unlock `iroh-gossip >= 0.102` and `iroh-blobs >= 0.104`, plus deploying a two-node authenticated `iroh-relay 1.7.0` kit validated by `tests/relay_ops.rs`.
- **`Fleet`**: Already pinned to `iroh = "=1.7.0"` for relay-aware `id` proxy and session-key stamping; coordinate `1.7.x` patch bumps with `pkgs/id` and share the same authenticated `iroh-relay` map across `fleet` agents.
- **`Roc` & `ROC Arcade` (`#28437`)**: P2P multiplayer netplay and shared arcade rooms inherit `1.7.0` WebSocket+ECN relays and pure-Rust PQC in both native and Wasm builds without touching legacy `0.35x` infrastructure.
- **`Launchpad` & `Super`**: Direct device-to-device workspace sync over `iroh 1.7.0` avoids central egress bottlenecks while keeping relay fallback authenticated and rate-limited under operator control.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `v0.35x` public relays sunset Dec 31, 2026 and `v0.9x`/`1.0.0-rcX` ended Sep 30, 2026 (`iroh.computer/blog/v1`); `iroh 1.0.2` (Jul 7, 2026) fixed preauth DoS `#4389` and added live `ClientRateLimit`; `iroh 1.7.0` (Dec 10, 2026) enabled hybrid `X25519MLKEM768` by default via pure-Rust `tls-ring-ml-kem` and recommends `cargo build --profile optimized-release --package iroh-relay --features server,tls-aws-lc-rs`; directly verified in `developing-today/code` (`78f3342018e7`) that `pkgs/id` resolves `iroh 1.7.0`, `iroh-relay 1.7.0`, `noq 1.7.0`, `iroh-blobs 0.103.1`, `iroh-gossip 0.101.0`, `iroh-docs 0.101.0`, `pkgs/fleet` pins `iroh = "=1.7.0"`, and `pkgs/dht` uses `iroh = "1"` + `iroh-gossip = "0.103"`.
- **Vendor Claims**: n0 reports `< 20 s` to `1 min` single-relay restart impact, zero-downtime rolling updates across multi-relay maps, and faster relay performance under `tls-aws-lc-rs` (`iroh.computer/blog/iroh-1-7-0`).
- **Speculation / Engineering Judgement**: Running a two-node authenticated `iroh-relay 1.7.0` pair (one homelab + one low-latency public VPS with direct IPv4/IPv6) is our recommended topology to avoid public relay rate limits and Cloudflare HTTP-proxy interference with UDP/STUN hole-punching, pending live latency benchmarks.

## Primary Citations

- [Iroh Blog — `Iroh 1.0`: Dial Keys, Not IPs & Relay Sunset Schedule (Jun 15, 2026)](https://www.iroh.computer/blog/v1)
- [Iroh Blog — `iroh 1.7.0`: Post-Quantum Key Exchange by Default & `iroh-relay` Build Flags (Dec 10, 2026)](https://www.iroh.computer/blog/iroh-1-7-0)
- [Iroh Blog — `iroh 1.0.2`: `iroh-relay` Preauth DoS Security Fix (`#4389`) & Live `ClientRateLimit` (Jul 7, 2026)](https://www.iroh.computer/blog/iroh-1-0-2)
- [Iroh Blog — `iroh v0.35`: Prepping for `1.0` & Relay Codec Deprecation (May 13, 2025)](https://www.iroh.computer/blog/iroh-0-35-prepping-for-1-0)
- [GitHub — `n0-computer/iroh` Workspace (`iroh`, `iroh-relay`, `iroh-base`, `iroh-dns-server`)](https://github.com/n0-computer/iroh)
